package migrations_test

import (
	"context"
	"database/sql"
	"io"
	"log/slog"
	"testing"
	"time"

	ch "github.com/ClickHouse/clickhouse-go/v2"
	"github.com/stretchr/testify/require"
	"github.com/testcontainers/testcontainers-go"
	"github.com/testcontainers/testcontainers-go/modules/clickhouse"

	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/db/clickhouse/migrations"
	telemetrymigrations "github.com/malbeclabs/doublezero/telemetry/migrations"
)

const cloudRegionLatencyVersion = int64(20260910000000)

// The collector writes to the database of the telemetry/migrations set, so the two sets must
// apply in either order and again on every start, each with its own version table.
func TestCloudRegionLatencyMigrations_ShareADatabaseWithTelemetry(t *testing.T) {
	t.Parallel()

	host, admin := newClickHouse(t)
	log := slog.New(slog.NewTextHandler(io.Discard, nil))

	runTelemetry := func(database string) error {
		return telemetrymigrations.RunMigrations(host, database, "default", "", false, log)
	}
	runCollector := func(database string) error {
		return migrations.RunMigrations(host, database, "default", "", false, log)
	}

	for _, tt := range []struct {
		database string
		order    []func(string) error
	}{
		{database: "telemetry_first", order: []func(string) error{runTelemetry, runCollector}},
		{database: "collector_first", order: []func(string) error{runCollector, runTelemetry}},
	} {
		mustExec(t, admin, "CREATE DATABASE "+tt.database)

		// The second pass is a restart: both sets must find nothing to apply.
		for pass := range 2 {
			for _, run := range tt.order {
				require.NoError(t, run(tt.database), "%s, pass %d", tt.database, pass+1)
			}
		}

		db := openDB(t, host, tt.database)

		require.Equal(t, []int64{cloudRegionLatencyVersion},
			appliedVersions(t, db, migrations.VersionTable),
			"%s: the collector table must hold only the versions of the collector set", tt.database)
		require.NotContains(t, appliedVersions(t, db, "goose_db_version"), cloudRegionLatencyVersion,
			"%s: the telemetry table must not hold a version of the collector set", tt.database)

		tables := selectAll(t, db, `
			SELECT name
			FROM system.tables
			WHERE database = currentDatabase() AND name IN ('cloud_region_latency', 'flows')
			ORDER BY name
		`, scanString)
		require.Equal(t, []string{"cloud_region_latency", "flows"}, tables, tt.database)
	}
}

// TestCloudRegionLatency covers the table created by 20260910000000_cloud_region_latency.sql.
func TestCloudRegionLatency(t *testing.T) {
	t.Parallel()

	host, _ := newClickHouse(t)
	require.NoError(t, migrations.RunMigrations(host, "default", "default", "", false, slog.New(slog.NewTextHandler(io.Discard, nil))))
	db := openDB(t, host, "default")

	eventTS := time.Now().UTC().Truncate(time.Second)

	t.Run("samples from different probes survive a merge", func(t *testing.T) {
		mustExec(t, db, `
			INSERT INTO cloud_region_latency
				(event_ts, ingested_at, origin_cloud, origin_region, target_cloud, target_region, data_provider, probe_id, rtt_us, packets_sent, packets_received) VALUES
				(?, ?, 'aws', 'eu-west-1', 'aws', 'ap-south-1', 'ripeatlas', 1003385, 120500, 3, 3),
				(?, ?, 'aws', 'eu-west-1', 'aws', 'ap-south-1', 'ripeatlas', 1003386, 121900, 3, 3)
		`, eventTS, eventTS, eventTS, eventTS)

		mustExec(t, db, `OPTIMIZE TABLE cloud_region_latency FINAL`)

		probeIDs := selectAll(t, db, `
			SELECT probe_id
			FROM cloud_region_latency
			WHERE origin_region = 'eu-west-1' AND target_region = 'ap-south-1'
			ORDER BY probe_id
		`, func(r *sql.Rows) (uint32, error) {
			var v uint32
			err := r.Scan(&v)
			return v, err
		})

		require.Equal(t, []uint32{1003385, 1003386}, probeIDs,
			"samples that differ only by probe must both survive the merge")
	})

	// The collector fetches the results again after a failed insert. A sample that an earlier
	// attempt already wrote is then written twice, and the merge must keep one row.
	t.Run("a re-exported sample collapses to one row", func(t *testing.T) {
		mustExec(t, db, `
			INSERT INTO cloud_region_latency
				(event_ts, ingested_at, origin_cloud, origin_region, target_cloud, target_region, data_provider, probe_id, rtt_us, packets_sent, packets_received) VALUES
				(?, ?, 'aws', 'us-west-2', 'aws', 'ap-northeast-1', 'ripeatlas', 1003390, 98000, 3, 3)
		`, eventTS, eventTS)
		mustExec(t, db, `
			INSERT INTO cloud_region_latency
				(event_ts, ingested_at, origin_cloud, origin_region, target_cloud, target_region, data_provider, probe_id, rtt_us, packets_sent, packets_received) VALUES
				(?, ?, 'aws', 'us-west-2', 'aws', 'ap-northeast-1', 'ripeatlas', 1003390, 98000, 3, 3)
		`, eventTS, eventTS.Add(time.Minute))

		mustExec(t, db, `OPTIMIZE TABLE cloud_region_latency FINAL`)

		counts := selectAll(t, db, `
			SELECT count()
			FROM cloud_region_latency
			WHERE origin_region = 'us-west-2' AND target_region = 'ap-northeast-1'
		`, func(r *sql.Rows) (uint64, error) {
			var v uint64
			err := r.Scan(&v)
			return v, err
		})

		require.Equal(t, []uint64{1}, counts, "the same probe's same sample must collapse")
	})

	t.Run("a total loss row is readable", func(t *testing.T) {
		mustExec(t, db, `
			INSERT INTO cloud_region_latency
				(event_ts, ingested_at, origin_cloud, origin_region, target_cloud, target_region, data_provider, probe_id, rtt_us, packets_sent, packets_received) VALUES
				(?, ?, 'aws', 'sa-east-1', 'aws', 'eu-north-1', 'ripeatlas', 1003391, 0, 3, 0)
		`, eventTS, eventTS)

		type row struct {
			RttUs           uint32
			PacketsSent     uint8
			PacketsReceived uint8
		}
		rows := selectAll(t, db, `
			SELECT rtt_us, packets_sent, packets_received
			FROM cloud_region_latency
			WHERE origin_region = 'sa-east-1' AND target_region = 'eu-north-1'
		`, func(r *sql.Rows) (row, error) {
			var v row
			err := r.Scan(&v.RttUs, &v.PacketsSent, &v.PacketsReceived)
			return v, err
		})

		require.Len(t, rows, 1)
		require.Equal(t, uint32(0), rows[0].RttUs)
		require.Equal(t, uint8(3), rows[0].PacketsSent)
		require.Equal(t, uint8(0), rows[0].PacketsReceived)
	})
}

func newClickHouse(t *testing.T) (string, *sql.DB) {
	t.Helper()
	ctx := context.Background()

	container, err := clickhouse.Run(ctx,
		"clickhouse/clickhouse-server:23.3.8.21-alpine",
		clickhouse.WithUsername("default"),
		clickhouse.WithPassword(""),
		clickhouse.WithDatabase("default"),
	)
	require.NoError(t, err)
	testcontainers.CleanupContainer(t, container)

	host, err := container.ConnectionHost(ctx)
	require.NoError(t, err)

	return host, openDB(t, host, "default")
}

func openDB(t *testing.T, host, database string) *sql.DB {
	t.Helper()
	db := ch.OpenDB(&ch.Options{
		Addr: []string{host},
		Auth: ch.Auth{Database: database, Username: "default", Password: ""},
	})
	t.Cleanup(func() { _ = db.Close() })
	return db
}

func appliedVersions(t *testing.T, db *sql.DB, table string) []int64 {
	t.Helper()
	return selectAll(t, db, "SELECT version_id FROM "+table+" WHERE version_id > 0 AND is_applied ORDER BY version_id",
		func(r *sql.Rows) (int64, error) {
			var v int64
			err := r.Scan(&v)
			return v, err
		})
}

func scanString(r *sql.Rows) (string, error) {
	var v string
	err := r.Scan(&v)
	return v, err
}

func mustExec(t *testing.T, db *sql.DB, query string, args ...any) {
	t.Helper()
	_, err := db.ExecContext(context.Background(), query, args...)
	require.NoError(t, err, "exec failed: %s", query)
}

func selectAll[T any](t *testing.T, db *sql.DB, query string, scan func(*sql.Rows) (T, error), args ...any) []T {
	t.Helper()
	rows, err := db.QueryContext(context.Background(), query, args...)
	require.NoError(t, err, "query failed: %s", query)
	defer rows.Close()

	var out []T
	for rows.Next() {
		v, err := scan(rows)
		require.NoError(t, err)
		out = append(out, v)
	}
	require.NoError(t, rows.Err())
	return out
}
