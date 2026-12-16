package exporter_test

import (
	"context"
	"errors"
	"sync"
	"testing"
	"time"

	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/exporter"
	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/metrics"
	"github.com/prometheus/client_golang/prometheus/testutil"
	"github.com/stretchr/testify/require"
)

type fakeClickHouseInserter struct {
	mu      sync.Mutex
	batches [][]exporter.Record
	err     error
	closed  bool
}

func (f *fakeClickHouseInserter) Insert(ctx context.Context, records []exporter.Record) error {
	f.mu.Lock()
	defer f.mu.Unlock()
	if f.err != nil {
		return f.err
	}
	f.batches = append(f.batches, append([]exporter.Record(nil), records...))
	return nil
}

func (f *fakeClickHouseInserter) Close() error {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.closed = true
	return nil
}

func (f *fakeClickHouseInserter) setErr(err error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.err = err
}

func (f *fakeClickHouseInserter) inserted() []exporter.Record {
	f.mu.Lock()
	defer f.mu.Unlock()
	var out []exporter.Record
	for _, batch := range f.batches {
		out = append(out, batch...)
	}
	return out
}

func (f *fakeClickHouseInserter) batchSizes() []int {
	f.mu.Lock()
	defer f.mu.Unlock()
	out := make([]int, 0, len(f.batches))
	for _, batch := range f.batches {
		out = append(out, len(batch))
	}
	return out
}

func (f *fakeClickHouseInserter) wasClosed() bool {
	f.mu.Lock()
	defer f.mu.Unlock()
	return f.closed
}

func cloudRecord(originRegion, targetRegion string, probeID uint32, ts time.Time, rtt time.Duration) exporter.Record {
	return exporter.Record{
		DataProvider:       exporter.DataProviderNameRIPEAtlas,
		SourceExchangeCode: originRegion,
		TargetExchangeCode: targetRegion,
		Timestamp:          ts,
		RTT:                rtt,
		Cloud: &exporter.CloudInfo{
			SourceCloud:     "aws",
			TargetCloud:     "aws",
			ProbeID:         probeID,
			PacketsSent:     3,
			PacketsReceived: 3,
		},
	}
}

func TestInternetLatency_ClickHouseExporter_Validate(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	tests := []struct {
		name              string
		cfg               exporter.ClickHouseExporterConfig
		expectErrContains string
	}{
		{
			name:              "no logger",
			cfg:               exporter.ClickHouseExporterConfig{Inserter: &fakeClickHouseInserter{}},
			expectErrContains: "logger is required",
		},
		{
			name:              "no address",
			cfg:               exporter.ClickHouseExporterConfig{Logger: log, Database: "telemetry"},
			expectErrContains: "address is required",
		},
		{
			name:              "no database",
			cfg:               exporter.ClickHouseExporterConfig{Logger: log, Addr: "localhost:9000"},
			expectErrContains: "database is required",
		},
		{
			name:              "an inserter replaces the connection settings",
			cfg:               exporter.ClickHouseExporterConfig{Logger: log, Inserter: &fakeClickHouseInserter{}},
			expectErrContains: "",
		},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			err := tt.cfg.Validate()
			if tt.expectErrContains != "" {
				require.ErrorContains(t, err, tt.expectErrContains)
			} else {
				require.NoError(t, err)
			}
		})
	}
}

func TestInternetLatency_ClickHouseExporter_WritesEachCallAsOneInsert(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())
	fake := &fakeClickHouseInserter{}

	e, err := exporter.NewClickHouseExporter(exporter.ClickHouseExporterConfig{
		Logger:   log,
		Table:    exporter.DefaultClickHouseTable,
		Inserter: fake,
	})
	require.NoError(t, err)

	ts := time.Unix(1757462400, 0).UTC()

	require.NoError(t, e.WriteRecords(t.Context(), []exporter.Record{
		cloudRecord("us-east-1", "eu-west-1", 1003385, ts, 70*time.Millisecond),
		cloudRecord("us-east-1", "eu-west-1", 1003386, ts, 71*time.Millisecond),
		cloudRecord("us-east-1", "eu-west-1", 1003387, ts, 72*time.Millisecond),
	}))
	require.Equal(t, []int{3}, fake.batchSizes(), "the records must be in ClickHouse when the write returns")

	require.NoError(t, e.WriteRecords(t.Context(), []exporter.Record{
		cloudRecord("us-east-1", "eu-west-1", 1003388, ts, 73*time.Millisecond),
	}))
	require.Equal(t, []int{3, 1}, fake.batchSizes())

	inserted := fake.inserted()
	require.Len(t, inserted, 4)
	for i, probeID := range []uint32{1003385, 1003386, 1003387, 1003388} {
		require.Equal(t, probeID, inserted[i].Cloud.ProbeID, "the records must keep their order")
	}

	require.NoError(t, e.WriteRecords(t.Context(), nil))
	require.Equal(t, []int{3, 1}, fake.batchSizes(), "an empty write must not insert")

	require.NoError(t, e.Close())
	require.True(t, fake.wasClosed())
}

// A record that fails validation stops the write before the insert. The write must still count as
// a failed write, or a batch that fails every cycle shows no errors.
func TestInternetLatency_ClickHouseExporter_RejectsRecordWithoutCloudInfo(t *testing.T) {
	// Not parallel: this test reads package-level Prometheus counters as deltas.
	log := logger.With("test", t.Name())
	fake := &fakeClickHouseInserter{}

	e, err := exporter.NewClickHouseExporter(exporter.ClickHouseExporterConfig{
		Logger:   log,
		Table:    exporter.DefaultClickHouseTable,
		Inserter: fake,
	})
	require.NoError(t, err)

	errorsBefore := testutil.ToFloat64(metrics.ExporterClickHouseInsertErrorsTotal)

	err = e.WriteRecords(t.Context(), []exporter.Record{
		cloudRecord("us-east-1", "eu-west-1", 1003385, time.Unix(1757462400, 0).UTC(), 70*time.Millisecond),
		{
			DataProvider:       exporter.DataProviderNameRIPEAtlas,
			SourceExchangeCode: "us-east-1",
			TargetExchangeCode: "eu-west-1",
			Timestamp:          time.Unix(1757462400, 0).UTC(),
			RTT:                70 * time.Millisecond,
		},
	})

	require.ErrorContains(t, err, "no cloud info")
	require.Empty(t, fake.inserted(), "one invalid record must stop the whole write")
	require.Equal(t, float64(1), testutil.ToFloat64(metrics.ExporterClickHouseInsertErrorsTotal)-errorsBefore,
		"a write that validation stops must count as a failed write")
}

// The caller keeps its read position when a write fails and reads the same results again. So the
// exporter must return the insert error and must not keep the records to send them on its own.
func TestInternetLatency_ClickHouseExporter_FailedInsertReturnsTheErrorAndKeepsNothing(t *testing.T) {
	// Not parallel: this test reads package-level Prometheus counters as deltas.
	log := logger.With("test", t.Name())

	fake := &fakeClickHouseInserter{}
	fake.setErr(errors.New("clickhouse is down"))

	e, err := exporter.NewClickHouseExporter(exporter.ClickHouseExporterConfig{
		Logger:   log,
		Table:    exporter.DefaultClickHouseTable,
		Inserter: fake,
	})
	require.NoError(t, err)

	errorsBefore := testutil.ToFloat64(metrics.ExporterClickHouseInsertErrorsTotal)
	writtenBefore := testutil.ToFloat64(metrics.ExporterClickHouseRecordsWrittenTotal)

	ts := time.Unix(1757462400, 0).UTC()
	failed := []exporter.Record{
		cloudRecord("us-east-1", "eu-west-1", 1003385, ts, 70*time.Millisecond),
		cloudRecord("us-east-1", "eu-west-1", 1003386, ts, 71*time.Millisecond),
	}

	err = e.WriteRecords(t.Context(), failed)
	require.ErrorContains(t, err, "clickhouse is down")
	require.ErrorContains(t, err, "failed to insert 2 records into cloud_region_latency")
	require.Equal(t, float64(1), testutil.ToFloat64(metrics.ExporterClickHouseInsertErrorsTotal)-errorsBefore)
	require.Zero(t, testutil.ToFloat64(metrics.ExporterClickHouseRecordsWrittenTotal)-writtenBefore)

	fake.setErr(nil)
	later := cloudRecord("us-east-1", "eu-west-1", 1003387, ts.Add(10*time.Minute), 72*time.Millisecond)
	require.NoError(t, e.WriteRecords(t.Context(), []exporter.Record{later}))
	require.Equal(t, []exporter.Record{later}, fake.inserted(), "the exporter must not send the failed records again by itself")

	require.NoError(t, e.WriteRecords(t.Context(), failed), "the caller sends the failed records again")
	require.Len(t, fake.inserted(), 3)
	require.Equal(t, float64(3), testutil.ToFloat64(metrics.ExporterClickHouseRecordsWrittenTotal)-writtenBefore)

	require.NoError(t, e.Close())
}

func TestInternetLatency_ClickHouseExporter_FailsToConstructWhenClickHouseIsUnreachable(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	_, err := exporter.NewClickHouseExporter(exporter.ClickHouseExporterConfig{
		Logger:      log,
		Addr:        "127.0.0.1:1",
		Database:    "telemetry",
		Username:    "default",
		TLSDisabled: true,
		Table:       exporter.DefaultClickHouseTable,
	})
	require.ErrorContains(t, err, "clickhouse ping")
}
