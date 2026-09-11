package ripeatlas

import (
	"context"
	"path/filepath"
	"slices"
	"sync"
	"testing"
	"time"

	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/collector"
	"github.com/stretchr/testify/require"
)

// cloudTestLocationMatches returns the two cloud regions as location matches carrying their
// pinned probes.
func cloudTestLocationMatches() []LocationProbeMatch {
	return []LocationProbeMatch{
		{
			LocationMatch: collector.LocationMatch{LocationCode: "eu-west-1", Latitude: 53.3498, Longitude: -6.2603},
			NearbyProbes: []Probe{
				{ID: 1000441, Address: "10.0.0.1", Latitude: 53.3498, Longitude: -6.2603},
			},
			ProbeCount: 1,
		},
		{
			LocationMatch: collector.LocationMatch{LocationCode: "us-east-1", Latitude: 39.0438, Longitude: -77.4874},
			NearbyProbes: []Probe{
				{ID: 1000731, Address: "10.0.0.2", Latitude: 39.0438, Longitude: -77.4874},
			},
			ProbeCount: 1,
		},
	}
}

// measurementLedger stands in for RIPE Atlas. It lists every measurement that the collector
// created and did not stop, with the description the collector gave it, so a second cycle sees
// the measurements of the first one.
type measurementLedger struct {
	mu      sync.Mutex
	created []MeasurementRequest
	ongoing []Measurement
	stopped []int
}

func (l *measurementLedger) client() *MockClient {
	return &MockClient{
		GetAllMeasurementsFunc: func(ctx context.Context, tag string) ([]Measurement, error) {
			l.mu.Lock()
			defer l.mu.Unlock()
			return append([]Measurement(nil), l.ongoing...), nil
		},
		CreateMeasurementFunc: func(ctx context.Context, request MeasurementRequest) (*MeasurementResponse, error) {
			l.mu.Lock()
			defer l.mu.Unlock()
			l.created = append(l.created, request)
			measurement := Measurement{
				ID:          7000 + len(l.created),
				Description: request.Definitions[0].Description,
				Target:      request.Definitions[0].Target,
				Type:        "ping",
			}
			measurement.Status.Name = "Ongoing"
			l.ongoing = append(l.ongoing, measurement)
			return &MeasurementResponse{Measurements: []int{measurement.ID}}, nil
		},
		StopMeasurementFunc: func(ctx context.Context, measurementID int) error {
			l.mu.Lock()
			defer l.mu.Unlock()
			l.stopped = append(l.stopped, measurementID)
			l.ongoing = slices.DeleteFunc(l.ongoing, func(m Measurement) bool { return m.ID == measurementID })
			return nil
		},
		GetMeasurementResultsIncrementalFunc: func(ctx context.Context, measurementID int, startTimestamp int64) ([]any, error) {
			return []any{}, nil
		},
	}
}

func (l *measurementLedger) createdTargets() []string {
	l.mu.Lock()
	defer l.mu.Unlock()
	targets := make([]string, 0, len(l.created))
	for _, request := range l.created {
		targets = append(targets, request.Definitions[0].Target)
	}
	return targets
}

func (l *measurementLedger) stoppedIDs() []int {
	l.mu.Lock()
	defer l.mu.Unlock()
	return append([]int(nil), l.stopped...)
}

// Exchange mode is keyed by the target probe. It pings the address of that probe and stores no
// target address.
func TestInternetLatency_RIPEAtlas_TargetAddress_ExchangeUsesTargetProbeAddress(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	ledger := &measurementLedger{}
	stateDir := t.TempDir()
	c := NewCollector(log, nil, "testnet", func(ctx context.Context) []collector.LocationMatch {
		return []collector.LocationMatch{}
	})
	c.client = ledger.client()
	c.measurementState = NewMeasurementState(filepath.Join(stateDir, TimestampFileName))

	wanted := c.generateWantedMeasurements(exchangeTestLocations(), 1, c.measurementState)
	require.Len(t, wanted, 2)
	for _, spec := range wanted {
		require.Empty(t, spec.TargetAddress, "exchange mode sets no target address")
	}

	err := c.configureMeasurements(t.Context(), exchangeTestLocations(), false, 1, stateDir, 10*time.Minute)
	require.NoError(t, err)

	require.ElementsMatch(t, []string{"3.3.3.1", "2.2.2.1"}, ledger.createdTargets(),
		"exchange mode pings the target probe address")
	require.Len(t, c.measurementState.GetAllMetadata(), 2)
	for _, meta := range c.measurementState.GetAllMetadata() {
		require.Empty(t, meta.TargetAddress, "exchange mode stores no target address")
	}
}

func TestInternetLatency_RIPEAtlas_TargetAddress_CloudUsesNodeFilePingTarget(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	var createdMeasurements []MeasurementRequest
	var mu sync.Mutex

	mockClient := &MockClient{
		GetAllMeasurementsFunc: func(ctx context.Context, env string) ([]Measurement, error) {
			return []Measurement{}, nil
		},
		CreateMeasurementFunc: func(ctx context.Context, request MeasurementRequest) (*MeasurementResponse, error) {
			mu.Lock()
			createdMeasurements = append(createdMeasurements, request)
			measurementID := 3000 + len(createdMeasurements)
			mu.Unlock()
			return &MeasurementResponse{Measurements: []int{measurementID}}, nil
		},
	}

	stateDir := t.TempDir()
	c := newCloudTestCollector(t, log, mockClient, "mainnet-beta", cloudTestNodes())

	measurementState := NewMeasurementState(filepath.Join(stateDir, TimestampFileName))
	wanted := c.generateWantedMeasurements(cloudTestLocationMatches(), 1, measurementState)

	require.Len(t, wanted, 1, "two regions give one measurement")
	require.Equal(t, "eu-west-1", wanted[0].TargetLocationCode)
	require.Equal(t, "3.248.0.0", wanted[0].TargetAddress, "cloud mode pings the node file ping_target")
	require.NotEqual(t, wanted[0].TargetProbe.Address, wanted[0].TargetAddress,
		"the far-end probe address must not be the ping target")

	err := c.configureMeasurements(t.Context(), cloudTestLocationMatches(), false, 1, stateDir, 10*time.Minute)
	require.NoError(t, err)

	mu.Lock()
	defer mu.Unlock()

	require.Len(t, createdMeasurements, 1)
	require.Equal(t, "3.248.0.0", createdMeasurements[0].Definitions[0].Target,
		"the created measurement must ping the fixed region address")
}

func TestInternetLatency_RIPEAtlas_TargetAddress_CloudSkipsLocationWithoutPingTarget(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	nodes := cloudTestNodes()
	nodes[0].PingTarget = ""

	c := newCloudTestCollector(t, log, &MockClient{}, "mainnet-beta", nodes)

	measurementState := NewMeasurementState(filepath.Join(t.TempDir(), TimestampFileName))
	wanted := c.generateWantedMeasurements(cloudTestLocationMatches(), 1, measurementState)

	require.Empty(t, wanted, "a target region with no ping target yields no measurement")
}

// Cloud mode pings the ping target of the node file. A new ping target for a region recreates the
// measurement of that region against the new address.
func TestInternetLatency_RIPEAtlas_TargetAddress_ChangeRecreatesMeasurement(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	ledger := &measurementLedger{}
	stateDir := t.TempDir()
	c := newCloudTestCollector(t, log, ledger.client(), "testnet", cloudTestNodes())
	c.measurementState = NewMeasurementState(filepath.Join(stateDir, TimestampFileName))

	err := c.configureMeasurements(t.Context(), cloudTestLocationMatches(), false, 1, stateDir, 10*time.Minute)
	require.NoError(t, err)
	require.Equal(t, []string{"3.248.0.0"}, ledger.createdTargets())
	require.Empty(t, ledger.stoppedIDs())

	node := c.cloudNodes["eu-west-1"]
	node.PingTarget = "3.248.0.1"
	c.cloudNodes["eu-west-1"] = node

	err = c.configureMeasurements(t.Context(), cloudTestLocationMatches(), false, 1, stateDir, 10*time.Minute)
	require.NoError(t, err)

	require.Equal(t, []int{7001}, ledger.stoppedIDs(), "a changed target address must recreate the measurement")
	require.Equal(t, []string{"3.248.0.0", "3.248.0.1"}, ledger.createdTargets())

	meta, ok := c.measurementState.GetMetadata(7002)
	require.True(t, ok)
	require.Equal(t, "3.248.0.1", meta.TargetAddress)
}

// RIPE can report a new address for the same target probe. Exchange mode is keyed by the target
// probe ID, so the measurement stays. The new measurement it would make pings the same probe.
func TestInternetLatency_RIPEAtlas_TargetAddress_ExchangeIgnoresANewProbeAddress(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	ledger := &measurementLedger{}
	stateDir := t.TempDir()
	c := NewCollector(log, nil, "testnet", func(ctx context.Context) []collector.LocationMatch {
		return []collector.LocationMatch{}
	})
	c.client = ledger.client()
	c.measurementState = NewMeasurementState(filepath.Join(stateDir, TimestampFileName))

	err := c.configureMeasurements(t.Context(), exchangeTestLocations(), false, 1, stateDir, 10*time.Minute)
	require.NoError(t, err)
	require.Len(t, ledger.createdTargets(), 2)

	// Probe 300 is the target of ams. It now reports a new address.
	locations := exchangeTestLocations()
	require.Equal(t, 300, locations[2].NearbyProbes[0].ID)
	locations[2].NearbyProbes[0].Address = "3.3.3.7"

	err = c.configureMeasurements(t.Context(), locations, false, 1, stateDir, 10*time.Minute)
	require.NoError(t, err)

	require.Empty(t, ledger.stoppedIDs(), "a new address on the same target probe must not recreate the measurement")
	require.Len(t, ledger.createdTargets(), 2)
}

func TestInternetLatency_RIPEAtlas_TargetAddress_ProbeChangeStillRecreatesMeasurement(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	var createdMeasurements []MeasurementRequest
	var stoppedMeasurements []int
	var mu sync.Mutex

	existing := []Measurement{
		{
			ID:          1001,
			Description: "DoubleZero [testnet] to ams probe 301",
			Target:      "3.3.3.2",
			Status: struct {
				Name string `json:"name"`
				ID   int    `json:"id"`
			}{Name: "Ongoing"},
			Type: "ping",
		},
	}

	mockClient := &MockClient{
		GetAllMeasurementsFunc: func(ctx context.Context, tag string) ([]Measurement, error) {
			return existing, nil
		},
		CreateMeasurementFunc: func(ctx context.Context, request MeasurementRequest) (*MeasurementResponse, error) {
			mu.Lock()
			createdMeasurements = append(createdMeasurements, request)
			measurementID := 5000 + len(createdMeasurements)
			mu.Unlock()
			return &MeasurementResponse{Measurements: []int{measurementID}}, nil
		},
		StopMeasurementFunc: func(ctx context.Context, measurementID int) error {
			mu.Lock()
			stoppedMeasurements = append(stoppedMeasurements, measurementID)
			mu.Unlock()
			return nil
		},
		GetMeasurementResultsIncrementalFunc: func(ctx context.Context, measurementID int, startTimestamp int64) ([]any, error) {
			return []any{}, nil
		},
	}

	stateDir := t.TempDir()
	c := &Collector{client: mockClient, log: log, env: "testnet", getLocationsFunc: func(ctx context.Context) []collector.LocationMatch {
		return []collector.LocationMatch{}
	}}

	// Exchange mode stores no target address, so only the target probe can differ: 301 is
	// stored, 300 is the nearest responsive probe for ams.
	c.measurementState = NewMeasurementState(filepath.Join(stateDir, TimestampFileName))
	c.measurementState.SetMetadata(1001, MeasurementMeta{
		TargetLocation: "ams",
		TargetProbeID:  301,
		Sources: []SourceProbeMeta{
			{LocationCode: "lon", ProbeID: 200, LastResponseAt: time.Now().Unix()},
			{LocationCode: "nyc", ProbeID: 100, LastResponseAt: time.Now().Unix()},
		},
		CreatedAt:    time.Now().Unix() - 60,
		LastExportAt: time.Now().Unix(),
	})

	err := c.configureMeasurements(t.Context(), exchangeTestLocations(), false, 1, stateDir, 10*time.Minute)
	require.NoError(t, err)

	mu.Lock()
	defer mu.Unlock()

	require.Contains(t, stoppedMeasurements, 1001, "a changed target probe must recreate the measurement")

	var amsCreated []string
	for _, m := range createdMeasurements {
		if m.Definitions[0].Target == "3.3.3.1" {
			amsCreated = append(amsCreated, m.Definitions[0].Description)
		}
	}
	require.Equal(t, []string{"DoubleZero [testnet] to ams probe 300"}, amsCreated,
		"ams is recreated exactly once, against its current probe")
}

// setStoredTargetAddress rewrites the target address held in the metadata of every stored
// measurement, as a state file from an earlier run would hold it.
func setStoredTargetAddress(t *testing.T, c *Collector, address string) {
	t.Helper()

	all := c.measurementState.GetAllMetadata()
	require.NotEmpty(t, all)
	for id, meta := range all {
		meta.TargetAddress = address
		c.measurementState.SetMetadata(id, meta)
	}
}

// In cloud mode a stored address that differs from the node file address recreates the
// measurement, whether the stored one is an old address or empty.
func TestInternetLatency_RIPEAtlas_TargetAddress_CloudRecreatesOnStoredAddressMismatch(t *testing.T) {
	t.Parallel()

	tests := []struct {
		name   string
		stored string
	}{
		{name: "an old address", stored: "3.248.0.99"},
		{name: "an empty address", stored: ""},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()

			log := logger.With("test", t.Name())

			ledger := &measurementLedger{}
			stateDir := t.TempDir()
			c := newCloudTestCollector(t, log, ledger.client(), "testnet", cloudTestNodes())
			c.measurementState = NewMeasurementState(filepath.Join(stateDir, TimestampFileName))

			err := c.configureMeasurements(t.Context(), cloudTestLocationMatches(), false, 1, stateDir, 10*time.Minute)
			require.NoError(t, err)
			require.Equal(t, []string{"3.248.0.0"}, ledger.createdTargets())
			require.Empty(t, ledger.stoppedIDs())

			setStoredTargetAddress(t, c, tt.stored)

			err = c.configureMeasurements(t.Context(), cloudTestLocationMatches(), false, 1, stateDir, 10*time.Minute)
			require.NoError(t, err)

			require.Equal(t, []int{7001}, ledger.stoppedIDs(), "a stored address that differs from the node file must stop the measurement")
			require.Equal(t, []string{"3.248.0.0", "3.248.0.0"}, ledger.createdTargets(), "and create it again")
		})
	}
}

// Exchange mode has no target address check. A stored address that differs from the wanted one,
// which is empty in this mode, leaves the measurement alone.
func TestInternetLatency_RIPEAtlas_TargetAddress_ExchangeLeavesAMeasurementWithAStoredAddress(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	ledger := &measurementLedger{}
	stateDir := t.TempDir()
	c := NewCollector(log, nil, "testnet", func(ctx context.Context) []collector.LocationMatch {
		return []collector.LocationMatch{}
	})
	c.client = ledger.client()
	c.measurementState = NewMeasurementState(filepath.Join(stateDir, TimestampFileName))

	err := c.configureMeasurements(t.Context(), exchangeTestLocations(), false, 1, stateDir, 10*time.Minute)
	require.NoError(t, err)
	require.Len(t, ledger.createdTargets(), 2)

	setStoredTargetAddress(t, c, "9.9.9.9")

	err = c.configureMeasurements(t.Context(), exchangeTestLocations(), false, 1, stateDir, 10*time.Minute)
	require.NoError(t, err)

	require.Empty(t, ledger.stoppedIDs(), "exchange mode must not stop a measurement over its target address")
	require.Len(t, ledger.createdTargets(), 2, "and must not create one")
}
