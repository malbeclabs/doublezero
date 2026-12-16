package main

import (
	"context"
	"log/slog"
	"path/filepath"
	"strings"
	"testing"
	"time"

	ch "github.com/ClickHouse/clickhouse-go/v2"
	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/db/clickhouse/migrations"
	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/exporter"
	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/metrics"
	"github.com/prometheus/client_golang/prometheus"
	"github.com/spf13/cobra"
	"github.com/stretchr/testify/require"
	"github.com/testcontainers/testcontainers-go"
	"github.com/testcontainers/testcontainers-go/modules/clickhouse"
)

var clickhouseEnvKeys = []string{
	"CLICKHOUSE_ADDR",
	"CLICKHOUSE_DB",
	"CLICKHOUSE_USER",
	"CLICKHOUSE_PASS",
	"CLICKHOUSE_TLS_DISABLED",
}

func chDefaults() clickhouseConfig {
	return clickhouseConfig{
		Addr:     "localhost:9440",
		Database: "default",
		Username: "default",
		Password: "",
	}
}

func TestInternetLatency_Main_LoadClickHouseConfig(t *testing.T) {
	tests := []struct {
		name string
		env  map[string]string
		want clickhouseConfig
	}{
		{
			name: "defaults when nothing is set",
			env:  map[string]string{},
			want: chDefaults(),
		},
		{
			name: "env overrides every field",
			env: map[string]string{
				"CLICKHOUSE_ADDR":         "clickhouse.internal:9440",
				"CLICKHOUSE_DB":           "telemetry_mainnet_beta",
				"CLICKHOUSE_USER":         "collector",
				"CLICKHOUSE_PASS":         "secret",
				"CLICKHOUSE_TLS_DISABLED": "true",
			},
			want: clickhouseConfig{
				Addr:        "clickhouse.internal:9440",
				Database:    "telemetry_mainnet_beta",
				Username:    "collector",
				Password:    "secret",
				TLSDisabled: true,
			},
		},
		{
			name: "an empty env value falls back to the default",
			env: map[string]string{
				"CLICKHOUSE_ADDR": "",
				"CLICKHOUSE_DB":   "",
			},
			want: chDefaults(),
		},
		{
			name: "the TLS toggle is true only for the literal string true",
			env: map[string]string{
				"CLICKHOUSE_TLS_DISABLED": "1",
			},
			want: chDefaults(),
		},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			for _, key := range clickhouseEnvKeys {
				t.Setenv(key, "")
			}
			for key, value := range tt.env {
				t.Setenv(key, value)
			}
			require.Equal(t, tt.want, loadClickHouseConfig())
		})
	}
}

func TestInternetLatency_Main_Getenv(t *testing.T) {
	t.Setenv("DZ_ILC_TEST_UNSET", "")
	require.Equal(t, "fallback", getenv("DZ_ILC_TEST_UNSET", "fallback"),
		"an empty value must fall back, not be returned as empty")

	t.Setenv("DZ_ILC_TEST_SET", "value")
	require.Equal(t, "value", getenv("DZ_ILC_TEST_SET", "fallback"))
}

func TestInternetLatency_Main_CloudFlagIsTheOnlySwitch(t *testing.T) {
	require.NotNil(t, runCmd.Flags().Lookup("cloud-node-file"),
		"--cloud-node-file must be registered on the run command")
	require.Equal(t, "", runCmd.Flags().Lookup("cloud-node-file").DefValue,
		"cloud mode must be off by default")

	for _, name := range []string{"cloud", "output", "cloud-state-file", "cloud-ripeatlas-tag", "cloud-description-prefix"} {
		require.Nil(t, runCmd.Flags().Lookup(name),
			"flag --%s must not exist: cloud mode is selected by --cloud-node-file alone", name)
	}
}

// The verbs that list, create and stop measurements must act on the same set. list-probes has no
// cloud form because it does proximity discovery, which cloud mode never performs.
func TestInternetLatency_Main_MeasurementVerbsShareTheCloudNodeFile(t *testing.T) {
	for _, cmd := range []*cobra.Command{ripeatlasListMeasurementsCmd, ripeatlasCreateMeasurementsCmd, ripeatlasClearMeasurementsCmd} {
		require.NotNil(t, cmd.Flags().Lookup("cloud-node-file"),
			"--cloud-node-file must be registered on atlas %s", cmd.Use)
	}

	require.Nil(t, ripeatlasListProbesCmd.Flags().Lookup("cloud-node-file"))
}

func TestInternetLatency_Main_NewRipeAtlasCollector(t *testing.T) {
	t.Parallel()

	log := slog.New(slog.DiscardHandler)

	t.Run("a missing node file is an error, not a silent exchange collector", func(t *testing.T) {
		t.Parallel()
		_, err := newRipeAtlasCollector(log, nil, filepath.Join(t.TempDir(), "absent.json"))
		require.Error(t, err)
	})

	t.Run("both modes build a collector", func(t *testing.T) {
		t.Parallel()
		cloud, err := newRipeAtlasCollector(log, nil, testNodeFile)
		require.NoError(t, err)
		require.NotNil(t, cloud)

		exchange, err := newRipeAtlasCollector(log, nil, "")
		require.NoError(t, err)
		require.NotNil(t, exchange)
	})
}

// Validate accepts a RIPE-only config, so a slip in the exchange branch would stop the
// WheresItUp feed with nothing failing.
func TestInternetLatency_Main_NewCollectorConfig(t *testing.T) {
	t.Parallel()

	tests := []struct {
		name           string
		nodeFile       string
		wantCloudMode  bool
		wantWheresitup bool
	}{
		{
			name:          "a node file selects cloud mode and drops wheresitup",
			nodeFile:      testNodeFile,
			wantCloudMode: true,
		},
		{
			name:           "no node file keeps both feeds",
			nodeFile:       "",
			wantWheresitup: true,
		},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()

			cfg, err := newCollectorConfig(slog.New(slog.DiscardHandler), nil, tt.nodeFile)
			require.NoError(t, err)
			require.NoError(t, cfg.Validate())

			require.NotNil(t, cfg.RipeAtlas, "the RIPE Atlas feed runs in both modes")
			require.Equal(t, tt.wantCloudMode, cfg.CloudMode)
			if tt.wantWheresitup {
				require.NotNil(t, cfg.Wheresitup)
			} else {
				require.Nil(t, cfg.Wheresitup)
			}
		})
	}
}

// Cloud mode runs no WheresItUp collector. Its metrics must not be exported, or the credit balance
// reads zero and the alert on it fires.
func TestInternetLatency_Main_CloudModeExportsNoWheresitupMetrics(t *testing.T) {
	// Not parallel: this test changes the default Prometheus registry.
	register := func() {
		for _, collector := range metrics.WheresitupMetrics {
			if err := prometheus.Register(collector); err != nil {
				var registered prometheus.AlreadyRegisteredError
				require.ErrorAs(t, err, &registered)
			}
		}
	}
	register()
	t.Cleanup(register)

	wheresitupFamilies := func() []string {
		families, err := prometheus.DefaultGatherer.Gather()
		require.NoError(t, err)
		var names []string
		for _, family := range families {
			if strings.HasPrefix(family.GetName(), "doublezero_internet_latency_collector_wheresitup_") {
				names = append(names, family.GetName())
			}
		}
		return names
	}

	log := slog.New(slog.DiscardHandler)

	_, err := newCollectorConfig(log, nil, "")
	require.NoError(t, err)
	require.Contains(t, wheresitupFamilies(), "doublezero_internet_latency_collector_wheresitup_credit_balance",
		"exchange mode exports the WheresItUp metrics")

	_, err = newCollectorConfig(log, nil, testNodeFile)
	require.NoError(t, err)
	require.Empty(t, wheresitupFamilies(), "cloud mode must not export the WheresItUp metrics")
}

// Cloud mode applies the migration set of the collector before it opens the exporter, so a
// ClickHouse that cannot be reached stops the start at the migration step.
func TestInternetLatency_Main_NewCloudExporterRunsTheMigrationsFirst(t *testing.T) {
	for _, key := range clickhouseEnvKeys {
		t.Setenv(key, "")
	}
	t.Setenv("CLICKHOUSE_ADDR", "127.0.0.1:1")
	t.Setenv("CLICKHOUSE_TLS_DISABLED", "true")

	_, err := newCloudExporter(slog.New(slog.DiscardHandler))
	require.ErrorContains(t, err, "failed to run clickhouse migrations")
}

// No other service applies the migration set of the collector. Cloud mode must create the table
// in an empty database, and must start again when the table already exists.
func TestInternetLatency_Main_NewCloudExporterCreatesTheTable(t *testing.T) {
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

	for _, key := range clickhouseEnvKeys {
		t.Setenv(key, "")
	}
	t.Setenv("CLICKHOUSE_ADDR", host)
	t.Setenv("CLICKHOUSE_DB", "default")
	t.Setenv("CLICKHOUSE_TLS_DISABLED", "true")
	// flow-enricher reads CLICKHOUSE_TABLE for a table of its own. The collector must not follow
	// it: this database has no flows table, so a write there fails.
	t.Setenv("CLICKHOUSE_TABLE", "flows")

	log := slog.New(slog.DiscardHandler)
	record := exporter.Record{
		DataProvider:       exporter.DataProviderNameRIPEAtlas,
		SourceExchangeCode: "us-east-1",
		TargetExchangeCode: "eu-west-1",
		Timestamp:          time.Now().UTC().Truncate(time.Second),
		RTT:                70 * time.Millisecond,
		Cloud: &exporter.CloudInfo{
			SourceCloud:     "aws",
			TargetCloud:     "aws",
			ProbeID:         1003385,
			PacketsSent:     3,
			PacketsReceived: 3,
		},
	}

	// The second start is a restart against the table that the first start created.
	for start := range 2 {
		exp, err := newCloudExporter(log)
		require.NoError(t, err, "start %d", start+1)
		require.NoError(t, exp.WriteRecords(ctx, []exporter.Record{record}), "start %d", start+1)
		require.NoError(t, exp.Close())
	}

	db := ch.OpenDB(&ch.Options{
		Addr: []string{host},
		Auth: ch.Auth{Database: "default", Username: "default", Password: ""},
	})
	defer db.Close()

	var applied uint64
	require.NoError(t, db.QueryRowContext(ctx,
		"SELECT count() FROM "+migrations.VersionTable+" WHERE version_id > 0 AND is_applied").Scan(&applied))
	require.Equal(t, uint64(1), applied, "the restart must not apply the migration again")

	var rows uint64
	require.NoError(t, db.QueryRowContext(ctx, "SELECT count() FROM cloud_region_latency").Scan(&rows))
	require.NotZero(t, rows, "the records must be in the table that the migration created")
}
