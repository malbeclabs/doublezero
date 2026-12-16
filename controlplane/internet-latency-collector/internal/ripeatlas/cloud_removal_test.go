package ripeatlas

import (
	"context"
	"errors"
	"path/filepath"
	"testing"
	"time"

	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/collector"
	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/exporter"
	"github.com/stretchr/testify/require"
)

// The ClickHouse exporter keeps no buffer. In cloud mode a measurement that is due for removal
// must keep running and keep its metadata until its last results are written. Its replacement
// must wait too, so the target never has two measurements.
func TestInternetLatency_RIPEAtlas_CloudRemoval_WaitsForTheLastExport(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	ledger := &measurementLedger{}
	client := ledger.client()
	resultAt := time.Now().Add(-time.Minute).Unix()
	client.GetMeasurementResultsIncrementalFunc = func(ctx context.Context, measurementID int, startTimestamp int64) ([]any, error) {
		return []any{answeredResult(1000731, resultAt, 70.5)}, nil
	}

	inserter := &switchableInserter{}
	chExporter, err := exporter.NewClickHouseExporter(exporter.ClickHouseExporterConfig{
		Logger:   log,
		Inserter: inserter,
	})
	require.NoError(t, err)

	stateDir := t.TempDir()
	c := newCloudTestCollector(t, log, client, "testnet", cloudTestNodes())
	c.exporter = chExporter
	c.measurementState = NewMeasurementState(filepath.Join(stateDir, CloudTimestampFileName))

	configure := func() {
		t.Helper()
		require.NoError(t, c.configureMeasurements(t.Context(), cloudTestLocationMatches(), false, 1, stateDir, 10*time.Minute))
	}

	configure()
	require.Equal(t, []string{"3.248.0.0"}, ledger.createdTargets())

	// A new ping target makes the measurement due for recreation.
	node := c.cloudNodes["eu-west-1"]
	node.PingTarget = "3.248.0.1"
	c.cloudNodes["eu-west-1"] = node

	inserter.setErr(errors.New("clickhouse is down"))
	configure()

	require.Empty(t, ledger.stoppedIDs(), "a measurement whose results are not written must keep running")
	_, hasMeta := c.measurementState.GetMetadata(7001)
	require.True(t, hasMeta, "a measurement whose results are not written must keep its metadata")
	require.Equal(t, []string{"3.248.0.0"}, ledger.createdTargets(), "the replacement must wait for the removal")
	require.Empty(t, inserter.written())

	inserter.setErr(nil)
	configure()

	require.Len(t, inserter.written(), 1, "the next cycle writes the results before the removal")
	require.Equal(t, []int{7001}, ledger.stoppedIDs())
	_, hasMeta = c.measurementState.GetMetadata(7001)
	require.False(t, hasMeta)
	require.Equal(t, []string{"3.248.0.0", "3.248.0.1"}, ledger.createdTargets())
}

// Exchange mode writes to a buffered exporter, so a failed export before removal does not hold the
// removal back.
func TestInternetLatency_RIPEAtlas_CloudRemoval_ExchangeRemovesWhenTheExportFails(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	ledger := &measurementLedger{}
	client := ledger.client()
	resultAt := time.Now().Add(-time.Minute).Unix()
	client.GetMeasurementResultsIncrementalFunc = func(ctx context.Context, measurementID int, startTimestamp int64) ([]any, error) {
		return []any{map[string]any{
			"prb_id":    float64(200),
			"timestamp": float64(resultAt),
			"result":    []any{map[string]any{"rtt": float64(26.0)}},
		}}, nil
	}

	stateDir := t.TempDir()
	c := NewCollector(log, failingExporter{}, "testnet", func(ctx context.Context) []collector.LocationMatch {
		return []collector.LocationMatch{}
	})
	c.client = client
	c.measurementState = NewMeasurementState(filepath.Join(stateDir, TimestampFileName))

	require.NoError(t, c.configureMeasurements(t.Context(), exchangeTestLocations(), false, 1, stateDir, 10*time.Minute))
	require.ElementsMatch(t, []string{"3.3.3.1", "2.2.2.1"}, ledger.createdTargets())

	// Probe 300 leaves ams, so its measurement moves to probe 301.
	locations := exchangeTestLocations()
	locations[2].NearbyProbes = locations[2].NearbyProbes[1:]
	require.NoError(t, c.configureMeasurements(t.Context(), locations, false, 1, stateDir, 10*time.Minute))

	require.Len(t, ledger.stoppedIDs(), 1, "exchange mode removes the measurement although its export failed")
	_, hasMeta := c.measurementState.GetMetadata(ledger.stoppedIDs()[0])
	require.False(t, hasMeta)
	require.Contains(t, ledger.createdTargets(), "3.3.3.2")
}
