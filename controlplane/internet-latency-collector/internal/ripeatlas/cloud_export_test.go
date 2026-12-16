package ripeatlas

import (
	"context"
	"errors"
	"path/filepath"
	"sync"
	"testing"
	"time"

	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/exporter"
	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/metrics"
	"github.com/prometheus/client_golang/prometheus/testutil"
	"github.com/stretchr/testify/require"
)

const (
	cloudExportSampleProbe = 1003385
	cloudExportLossProbe   = 1003386
	cloudExportSampleTS    = 1757462400
	cloudExportLossTS      = 1757462460
)

func answeredResult(probeID int, unixSeconds int64, rttMillis float64) map[string]any {
	return map[string]any{
		"prb_id":    float64(probeID),
		"timestamp": float64(unixSeconds),
		"sent":      float64(3),
		"rcvd":      float64(3),
		"result": []any{
			map[string]any{"rtt": rttMillis},
			map[string]any{"rtt": rttMillis + 0.4},
			map[string]any{"rtt": rttMillis + 0.6},
		},
	}
}

// lostResult is what RIPE returns for a ping that got no reply: the counts disagree and no
// entry carries an rtt.
func lostResult(probeID int, unixSeconds int64) map[string]any {
	return map[string]any{
		"prb_id":    float64(probeID),
		"timestamp": float64(unixSeconds),
		"sent":      float64(3),
		"rcvd":      float64(0),
		"result": []any{
			map[string]any{"x": "*"},
			map[string]any{"x": "*"},
			map[string]any{"x": "*"},
		},
	}
}

func cloudExportCollector(t *testing.T, results []any) (*Collector, *recordingExporter, *MeasurementState) {
	t.Helper()

	e := &recordingExporter{}
	c := &Collector{
		client: &MockClient{
			GetMeasurementResultsIncrementalFunc: func(ctx context.Context, measurementID int, startTimestamp int64) ([]any, error) {
				return results, nil
			},
		},
		log:      logger.With("test", t.Name()),
		exporter: e,
	}

	measurementState := NewMeasurementState(filepath.Join(t.TempDir(), TimestampFileName))
	measurementState.SetMetadata(1, MeasurementMeta{
		TargetLocation: "us-east-1",
		Sources: []SourceProbeMeta{
			{LocationCode: "eu-west-1", ProbeID: cloudExportSampleProbe},
			{LocationCode: "eu-west-2", ProbeID: cloudExportLossProbe},
		},
		CreatedAt: time.Now().Unix(),
	})

	return c, e, measurementState
}

// asCloud turns the test collector into a cloud mode collector that maps each location code to
// its cloud. Records then carry cloud identity, and a result that got no reply is exported at
// zero RTT.
func asCloud(c *Collector, clouds map[string]string) {
	c.cloudMode = true
	c.cloudByLocation = clouds
}

func TestInternetLatency_RIPEAtlas_CloudExport_TotalLossBecomesAZeroRTTRecord(t *testing.T) {
	t.Parallel()

	results := []any{
		answeredResult(cloudExportSampleProbe, cloudExportSampleTS, 70.5),
		lostResult(cloudExportLossProbe, cloudExportLossTS),
	}
	c, e, measurementState := cloudExportCollector(t, results)
	asCloud(c, map[string]string{
		"us-east-1": "aws",
		"eu-west-1": "aws",
		"eu-west-2": "aws",
	})

	count, records, err := c.exportSingleMeasurementResults(t.Context(), Measurement{ID: 1}, measurementState)
	require.NoError(t, err)
	require.Equal(t, 2, count)
	require.Len(t, records, 2)
	require.Equal(t, records, e.written())

	// A cloud record keeps the true direction: the region of the probe sent the ping.
	sample := records[0]
	require.Equal(t, "eu-west-1", sample.SourceExchangeCode)
	require.Equal(t, "us-east-1", sample.TargetExchangeCode)
	require.Equal(t, 70500*time.Microsecond, sample.RTT)
	require.Equal(t, &exporter.CloudInfo{
		SourceCloud:     "aws",
		TargetCloud:     "aws",
		ProbeID:         cloudExportSampleProbe,
		PacketsSent:     3,
		PacketsReceived: 3,
	}, sample.Cloud)

	loss := records[1]
	require.Equal(t, "eu-west-2", loss.SourceExchangeCode)
	require.Equal(t, "us-east-1", loss.TargetExchangeCode)
	require.Equal(t, time.Duration(0), loss.RTT)
	require.True(t, loss.Timestamp.Equal(time.Unix(cloudExportLossTS, 0).UTC()))
	require.Equal(t, &exporter.CloudInfo{
		SourceCloud:     "aws",
		TargetCloud:     "aws",
		ProbeID:         cloudExportLossProbe,
		PacketsSent:     3,
		PacketsReceived: 0,
	}, loss.Cloud)

	cursor, ok := measurementState.GetLastTimestamp(1)
	require.True(t, ok)
	require.Equal(t, int64(cloudExportLossTS), cursor, "a loss row is a sample and advances the cursor")
}

// The table stores origin as the region that sent the ping and target as the region that was
// pinged. Two cloud names show that the clouds follow the same direction as the region codes.
func TestInternetLatency_RIPEAtlas_CloudExport_KeepsTheTrueDirection(t *testing.T) {
	t.Parallel()

	results := []any{
		answeredResult(cloudExportSampleProbe, cloudExportSampleTS, 70.5),
		lostResult(cloudExportLossProbe, cloudExportLossTS),
	}
	c, _, measurementState := cloudExportCollector(t, results)
	asCloud(c, map[string]string{
		"us-east-1": "target-cloud",
		"eu-west-1": "probe-cloud",
		"eu-west-2": "probe-cloud",
	})

	_, records, err := c.exportSingleMeasurementResults(t.Context(), Measurement{ID: 1}, measurementState)
	require.NoError(t, err)
	require.Len(t, records, 2)

	for _, record := range records {
		require.Contains(t, []string{"eu-west-1", "eu-west-2"}, record.SourceExchangeCode,
			"the source is the region of the probe that sent the ping")
		require.Equal(t, "us-east-1", record.TargetExchangeCode, "the target is the region that was pinged")
		require.Equal(t, "probe-cloud", record.Cloud.SourceCloud)
		require.Equal(t, "target-cloud", record.Cloud.TargetCloud)
	}

	// The exchange path keeps its swap: the same results outside cloud mode store the pinged
	// location as the source.
	exchange, _, exchangeState := cloudExportCollector(t, results)
	_, exchangeRecords, err := exchange.exportSingleMeasurementResults(t.Context(), Measurement{ID: 1}, exchangeState)
	require.NoError(t, err)
	require.Len(t, exchangeRecords, 1)
	require.Equal(t, "us-east-1", exchangeRecords[0].SourceExchangeCode)
	require.Equal(t, "eu-west-1", exchangeRecords[0].TargetExchangeCode)
}

// switchableInserter stands in for the ClickHouse connection and fails while err is set.
type switchableInserter struct {
	mu   sync.Mutex
	err  error
	rows []exporter.Record
}

func (i *switchableInserter) Insert(_ context.Context, records []exporter.Record) error {
	i.mu.Lock()
	defer i.mu.Unlock()
	if i.err != nil {
		return i.err
	}
	i.rows = append(i.rows, records...)
	return nil
}

func (i *switchableInserter) Close() error { return nil }

func (i *switchableInserter) setErr(err error) {
	i.mu.Lock()
	defer i.mu.Unlock()
	i.err = err
}

func (i *switchableInserter) written() []exporter.Record {
	i.mu.Lock()
	defer i.mu.Unlock()
	return append([]exporter.Record(nil), i.rows...)
}

// A failed ClickHouse insert must leave the cursor and every export mark where they were, so the
// next cycle reads the same results from RIPE Atlas again and writes them.
func TestInternetLatency_RIPEAtlas_CloudExport_FailedInsertKeepsTheCursor(t *testing.T) {
	t.Parallel()

	results := []any{
		answeredResult(cloudExportSampleProbe, cloudExportSampleTS, 70.5),
		lostResult(cloudExportLossProbe, cloudExportLossTS),
	}
	c, _, measurementState := cloudExportCollector(t, results)
	asCloud(c, map[string]string{
		"us-east-1": "aws",
		"eu-west-1": "aws",
		"eu-west-2": "aws",
	})

	inserter := &switchableInserter{err: errors.New("clickhouse is down")}
	chExporter, err := exporter.NewClickHouseExporter(exporter.ClickHouseExporterConfig{
		Logger:   c.log,
		Inserter: inserter,
	})
	require.NoError(t, err)
	c.exporter = chExporter

	exportMarks := func() map[int]int64 {
		meta, ok := measurementState.GetMetadata(1)
		require.True(t, ok)
		marks := make(map[int]int64, len(meta.Sources))
		for _, source := range meta.Sources {
			marks[source.ProbeID] = source.LastExportedAt
		}
		return marks
	}

	_, _, err = c.exportSingleMeasurementResults(t.Context(), Measurement{ID: 1}, measurementState)
	require.ErrorContains(t, err, "clickhouse is down")
	require.Empty(t, inserter.written())
	_, ok := measurementState.GetLastTimestamp(1)
	require.False(t, ok, "a failed insert must not move the cursor")
	require.Equal(t, map[int]int64{cloudExportSampleProbe: 0, cloudExportLossProbe: 0}, exportMarks(),
		"a failed insert must not move an export mark")

	inserter.setErr(nil)
	count, _, err := c.exportSingleMeasurementResults(t.Context(), Measurement{ID: 1}, measurementState)
	require.NoError(t, err)
	require.Equal(t, 2, count, "the next cycle must write the results that the failed insert lost")
	require.Len(t, inserter.written(), 2)

	cursor, ok := measurementState.GetLastTimestamp(1)
	require.True(t, ok)
	require.Equal(t, int64(cloudExportLossTS), cursor)
	require.Equal(t, map[int]int64{
		cloudExportSampleProbe: cloudExportSampleTS,
		cloudExportLossProbe:   cloudExportLossTS,
	}, exportMarks())

	count, _, err = c.exportSingleMeasurementResults(t.Context(), Measurement{ID: 1}, measurementState)
	require.NoError(t, err)
	require.Zero(t, count, "results that a successful insert wrote must not be written again")
	require.Len(t, inserter.written(), 2)
}

func TestInternetLatency_RIPEAtlas_CloudExport_ExchangePathDropsTotalLoss(t *testing.T) {
	t.Parallel()

	results := []any{
		answeredResult(cloudExportSampleProbe, cloudExportSampleTS, 70.5),
		lostResult(cloudExportLossProbe, cloudExportLossTS),
	}
	c, e, measurementState := cloudExportCollector(t, results)

	count, records, err := c.exportSingleMeasurementResults(t.Context(), Measurement{ID: 1}, measurementState)
	require.NoError(t, err)
	require.Equal(t, 1, count)
	require.Len(t, records, 1)
	require.Equal(t, "eu-west-1", records[0].TargetExchangeCode)
	require.Nil(t, records[0].Cloud)
	require.Equal(t, records, e.written())

	cursor, ok := measurementState.GetLastTimestamp(1)
	require.True(t, ok)
	require.Equal(t, int64(cloudExportSampleTS), cursor, "the lost result must not advance the cursor")
}

func TestInternetLatency_RIPEAtlas_CloudExport_SkipsSampleFromLocationWithoutCloud(t *testing.T) {
	t.Parallel()

	results := []any{
		answeredResult(cloudExportSampleProbe, cloudExportSampleTS, 70.5),
		answeredResult(cloudExportLossProbe, cloudExportLossTS, 71.5),
	}
	c, e, measurementState := cloudExportCollector(t, results)
	// eu-west-2 is deliberately absent.
	asCloud(c, map[string]string{
		"us-east-1": "aws",
		"eu-west-1": "aws",
	})

	count, records, err := c.exportSingleMeasurementResults(t.Context(), Measurement{ID: 1}, measurementState)
	require.NoError(t, err)
	require.Equal(t, 1, count)
	require.Len(t, records, 1)
	require.Equal(t, "eu-west-1", records[0].SourceExchangeCode)
	require.NotNil(t, records[0].Cloud)
	require.Equal(t, records, e.written())

	cursor, ok := measurementState.GetLastTimestamp(1)
	require.True(t, ok)
	require.Equal(t, int64(cloudExportLossTS), cursor, "a skipped sample still advances the cursor")
}

func TestInternetLatency_RIPEAtlas_CloudExport_ResultsThatAreNotLoss(t *testing.T) {
	t.Parallel()

	tests := []struct {
		name   string
		result any
	}{
		{
			name:   "a probe the measurement does not list",
			result: lostResult(999999, cloudExportLossTS),
		},
		{
			name: "a result carrying no packets",
			result: map[string]any{
				"prb_id":    float64(cloudExportLossProbe),
				"timestamp": float64(cloudExportLossTS),
			},
		},
		{
			name: "a result carrying no timestamp",
			result: map[string]any{
				"prb_id": float64(cloudExportLossProbe),
				"sent":   float64(3),
				"rcvd":   float64(0),
				"result": []any{map[string]any{"x": "*"}},
			},
		},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()

			c, e, measurementState := cloudExportCollector(t, []any{tt.result})
			asCloud(c, map[string]string{
				"us-east-1": "aws",
				"eu-west-1": "aws",
				"eu-west-2": "aws",
			})

			count, records, err := c.exportSingleMeasurementResults(t.Context(), Measurement{ID: 1}, measurementState)
			require.NoError(t, err)
			require.Equal(t, 0, count)
			require.Empty(t, records)
			require.Empty(t, e.written())

			_, ok := measurementState.GetLastTimestamp(1)
			require.False(t, ok)
		})
	}
}

// A skipped result moves the export on, so it must leave a count with its reason.
func TestInternetLatency_RIPEAtlas_CloudExport_CountsDroppedResults(t *testing.T) {
	// Not parallel: this test reads a package-level Prometheus counter as deltas.
	tests := []struct {
		name   string
		result any
		reason string
	}{
		{
			name:   "a sample from a region without a cloud",
			result: answeredResult(cloudExportLossProbe, cloudExportSampleTS, 71.5),
			reason: cloudDropIdentity,
		},
		{
			name:   "a loss from a probe the measurement does not list",
			result: lostResult(999999, cloudExportLossTS),
			reason: cloudDropUnknownProbe,
		},
		{
			name: "a result carrying no packets",
			result: map[string]any{
				"prb_id":    float64(cloudExportSampleProbe),
				"timestamp": float64(cloudExportLossTS),
			},
			reason: cloudDropNoCounts,
		},
		{
			name: "a result counting a reply that carries no rtt",
			result: map[string]any{
				"prb_id":    float64(cloudExportSampleProbe),
				"timestamp": float64(cloudExportLossTS),
				"sent":      float64(3),
				"rcvd":      float64(1),
				"result":    []any{map[string]any{"x": "*"}},
			},
			reason: cloudDropReplyWithoutRTT,
		},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			c, e, measurementState := cloudExportCollector(t, []any{tt.result})
			// eu-west-2 is deliberately absent.
			asCloud(c, map[string]string{
				"us-east-1": "aws",
				"eu-west-1": "aws",
			})

			before := testutil.ToFloat64(metrics.RipeatlasCloudRecordsDroppedTotal.WithLabelValues(tt.reason))

			count, _, err := c.exportSingleMeasurementResults(t.Context(), Measurement{ID: 1}, measurementState)
			require.NoError(t, err)
			require.Zero(t, count)
			require.Empty(t, e.written())
			require.Equal(t, float64(1), testutil.ToFloat64(metrics.RipeatlasCloudRecordsDroppedTotal.WithLabelValues(tt.reason))-before)
		})
	}

	require.Equal(t, "", lossResultProblem(3, 0, time.Unix(cloudExportLossTS, 0)), "a total loss is exported")
	require.Equal(t, cloudDropNoTimestamp, lossResultProblem(3, 0, time.Time{}))
}

// A reply and a lost result from the same unlisted probe are one case, so both count under
// unknown_probe and neither under identity.
func TestInternetLatency_RIPEAtlas_CloudExport_ReplyFromUnlistedProbeCountsUnknownProbe(t *testing.T) {
	// Not parallel: this test reads package-level Prometheus counters as deltas.
	c, e, measurementState := cloudExportCollector(t, []any{answeredResult(999999, cloudExportSampleTS, 71.5)})
	asCloud(c, map[string]string{
		"us-east-1": "aws",
		"eu-west-1": "aws",
		"eu-west-2": "aws",
	})

	unknownBefore := testutil.ToFloat64(metrics.RipeatlasCloudRecordsDroppedTotal.WithLabelValues(cloudDropUnknownProbe))
	identityBefore := testutil.ToFloat64(metrics.RipeatlasCloudRecordsDroppedTotal.WithLabelValues(cloudDropIdentity))

	count, _, err := c.exportSingleMeasurementResults(t.Context(), Measurement{ID: 1}, measurementState)
	require.NoError(t, err)
	require.Zero(t, count)
	require.Empty(t, e.written())

	require.Equal(t, float64(1), testutil.ToFloat64(metrics.RipeatlasCloudRecordsDroppedTotal.WithLabelValues(cloudDropUnknownProbe))-unknownBefore)
	require.Equal(t, float64(0), testutil.ToFloat64(metrics.RipeatlasCloudRecordsDroppedTotal.WithLabelValues(cloudDropIdentity))-identityBefore)
}

func TestInternetLatency_RIPEAtlas_CloudExport_ParsePacketCounts(t *testing.T) {
	t.Parallel()

	tests := []struct {
		name         string
		result       any
		wantSent     int
		wantReceived int
	}{
		{
			name:         "reported counts are used",
			result:       map[string]any{"sent": float64(3), "rcvd": float64(1)},
			wantSent:     3,
			wantReceived: 1,
		},
		{
			name: "absent counts are taken from the ping entries",
			result: map[string]any{"result": []any{
				map[string]any{"rtt": float64(12.0)},
				map[string]any{"x": "*"},
			}},
			wantSent:     2,
			wantReceived: 1,
		},
		{
			name:         "a result that is not an object has no packets",
			result:       "nonsense",
			wantSent:     0,
			wantReceived: 0,
		},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()

			sent, received := parsePacketCountsFromResult(tt.result)
			require.Equal(t, tt.wantSent, sent)
			require.Equal(t, tt.wantReceived, received)
		})
	}
}

func TestInternetLatency_RIPEAtlas_CloudExport_ClampPacketCount(t *testing.T) {
	t.Parallel()

	require.Equal(t, uint8(0), clampPacketCount(-1))
	require.Equal(t, uint8(3), clampPacketCount(3))
	require.Equal(t, uint8(255), clampPacketCount(255))
	require.Equal(t, uint8(255), clampPacketCount(256))
}
