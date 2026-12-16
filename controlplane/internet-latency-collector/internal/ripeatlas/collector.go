package ripeatlas

import (
	"context"
	"fmt"
	"log/slog"
	"os"
	"path/filepath"
	"sort"
	"sync"
	"time"

	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/collector"
	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/exporter"
	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/metrics"
)

const (
	TimestampFileName = "ripe_atlas_timestamps.json"

	// staleMeasurementWarnAfter is how long a measurement may go without producing a new
	// sample before we treat it as stalled rather than merely idle. It is several times
	// the default sampling interval so ordinary polling jitter stays quiet.
	staleMeasurementWarnAfter = 30 * time.Minute

	// sourceSampleGracePeriod is how long after its measurement was created a source
	// probe may produce no successful sample before we report it. RIPE dispatch is not
	// immediate: an accepted enlistment has been observed producing its first result
	// 80-100 minutes after creation, and all of one probe's enlistments start within
	// seconds of each other, so a shorter window reports probes that are merely warming
	// up. Deliberately separate from probeTimeout, which drives probe rotation, so that
	// tuning this reporting window cannot perturb the marking path.
	sourceSampleGracePeriod = 2 * time.Hour

	// neverStartedRotationGrace is how long after its measurement started a cloud source
	// probe may deliver nothing before it is marked unresponsive and replaced.
	neverStartedRotationGrace = 2 * time.Hour

	// maxSourcesWithoutSamplesLogged caps the per-cycle sample of sources named in the
	// log. The full count is on the metric; a widespread outage should not emit hundreds
	// of identifiers every hour.
	maxSourcesWithoutSamplesLogged = 20

	// ResultLookback is how far behind the measurement cursor each export re-reads.
	// Probes upload with a lag of seconds to many minutes, so an export just after a ping
	// interval moves the cursor past a slower probe's result, which is then never fetched.
	// One hour matches the Step 4b threshold, which such a probe otherwise trips.
	ResultLookback = time.Hour
)

// CallDelay is defined in client.go to avoid duplication

type clientInterface interface {
	GetProbesInRadius(ctx context.Context, latitude, longitude float64, radiusKm int, anchorsOnly bool) ([]Probe, error)
	GetProbesForLocations(ctx context.Context, locations []LocationProbeMatch) ([]LocationProbeMatch, error)
	GetConnectedProbeIDs(ctx context.Context, probeIDs []int) (map[int]bool, error)
	CreateMeasurement(ctx context.Context, request MeasurementRequest) (*MeasurementResponse, error)
	GetAllMeasurements(ctx context.Context, tag string) ([]Measurement, error)
	GetMeasurementResultsIncremental(ctx context.Context, measurementID int, startTimestamp int64) ([]any, error)
	StopMeasurement(ctx context.Context, measurementID int) error
	GetCreditBalance(ctx context.Context) (float64, error)
}

type LocationProbeMatch struct {
	collector.LocationMatch
	NearbyProbes []Probe
	ProbeCount   int

	// FallbackTargetProbes holds the wider non-anchor fetch made when every known probe
	// for the location is marked unresponsive as a target. Only target selection reads
	// it. Merging these into NearbyProbes instead would feed source selection too, so a
	// target-only mark could still swap the metro's source probe and tear down every
	// measurement it feeds, which is the cascade the role split exists to stop.
	FallbackTargetProbes []Probe
}

type ProbeDistance struct {
	Probe    Probe
	Distance float64
}

type MeasurementInfo struct {
	ID          int
	SourceProbe int // The ID of the measurement's "source" probe (the probe associated with location_a)
	TargetProbe int // The ID of the measurement's "target" probe (the probe associated with location_z)
	LocationA   string
	LocationZ   string
	Description string
	Target      string
	Status      string
}

type Collector struct {
	client           clientInterface
	log              *slog.Logger
	exporter         exporter.Exporter
	getLocationsFunc func(ctx context.Context) []collector.LocationMatch
	env              string
	probeToLocation  map[int]string    // Maps probe IDs to location codes
	cloudByLocation  map[string]string // Maps location codes to cloud names; empty outside cloud mode
	mu               sync.RWMutex      // Protects probeToLocation, cloudByLocation, measurementState and measurementStateLoaded
	measurementState *MeasurementState // Shared state; initialized in Run()
	cloudMode        bool              // Measures cloud regions from cloudNodes instead of exchanges
	cloudNodes       map[string]CloudNode

	// Reconciliation deletes every measurement it has no metadata for, so management is
	// refused until the state file has been read successfully (#4131, #4169).
	measurementStateLoaded bool
}

type MeasurementSpec struct {
	TargetLocation     string
	TargetLocationCode string
	TargetProbe        Probe
	TargetAddress      string // Set only in cloud mode. Exchange mode pings the address of TargetProbe.
	SourceSpecs        []SourceSpec
}

type SourceSpec struct {
	LocationCode string
	Probe        Probe
}

func NewCollector(logger *slog.Logger, exporter exporter.Exporter, env string, getLocationsFunc func(ctx context.Context) []collector.LocationMatch) *Collector {
	return &Collector{
		client:           NewClient(logger),
		log:              logger,
		exporter:         exporter,
		getLocationsFunc: getLocationsFunc,
		env:              env,
		probeToLocation:  make(map[int]string),
	}
}

func (c *Collector) InitializeCreditBalance(ctx context.Context) error {
	balance, err := c.client.GetCreditBalance(ctx)
	if err != nil {
		return fmt.Errorf("failed to get RIPE Atlas credit balance: %w", err)
	}

	metrics.RipeatlasCreditBalance.Set(balance)
	c.log.Info("Initialized RIPE Atlas credit balance metric", slog.Float64("balance", balance))

	return nil
}

func (c *Collector) InitializeMeasurementMetrics(stateDir string) error {
	timestampFile := filepath.Join(stateDir, c.timestampFileName())
	measurementState := NewMeasurementState(timestampFile)

	if err := measurementState.Load(); err != nil {
		if !os.IsNotExist(err) {
			return fmt.Errorf("failed to load measurement state: %w", err)
		}
		// File doesn't exist yet, no measurements to track
		metrics.RipeatlasTotalMeasurements.Set(0)
		metrics.RipeatlasProbesPerMeasurement.Set(0)
		metrics.RipeatlasExpectedDailyCredits.Set(0)
		metrics.RipeatlasExpectedDailyResults.Set(0)
		c.log.Info("No measurement state file found, initializing metrics to zero")
		return nil
	}

	// Count total measurements and determine probes per location
	totalMeasurements := 0
	probesPerLocation := 0
	for _, meta := range measurementState.GetAllMetadata() {
		if len(meta.Sources) > 0 {
			totalMeasurements++
			// All measurements should have the same number of sources (n-1 where n is number of exchanges)
			if probesPerLocation == 0 {
				probesPerLocation = len(meta.Sources)
			}
		}
	}

	metrics.RipeatlasTotalMeasurements.Set(float64(totalMeasurements))
	metrics.RipeatlasProbesPerMeasurement.Set(float64(probesPerLocation))
	c.log.Info("Initialized RIPE Atlas measurement metrics",
		slog.Int("total_measurements", totalMeasurements),
		slog.Int("probes_per_location", probesPerLocation))

	return nil
}

func calculateAndSortProbeDistances(probes []Probe, lat, lng float64) []ProbeDistance {
	// Convert to CoordinatesGetter slice
	var sources []collector.CoordinatesGetter
	for _, probe := range probes {
		sources = append(sources, probe)
	}

	// Use generic function
	sourceDistances := collector.CalculateAndSortSourceDistances(sources, lat, lng)

	// Convert back to ProbeDistance
	var probeDistances []ProbeDistance
	for _, sd := range sourceDistances {
		probeDistances = append(probeDistances, ProbeDistance{
			Probe:    sd.Source.(Probe),
			Distance: sd.Distance,
		})
	}

	return probeDistances
}

func getNearestProbesSorted(probes []Probe, latitude, longitude float64, maxCount int) []Probe {
	// Use the shared generic function directly
	return collector.GetNearestSourcesSorted(probes, latitude, longitude, maxCount)
}

// filterValidProbes drops probes the collector cannot measure with: no routable
// IPv4 address, or RIPE's system-ipv4-doesnt-work tag.
func filterValidProbes(log *slog.Logger, probes []Probe) []Probe {
	var validProbes []Probe
	for _, probe := range probes {
		if probe.hasTag(tagIPv4DoesntWork) {
			log.Info("Excluding RIPE probe that cannot perform IPv4 measurements",
				slog.Int("probe_id", probe.ID),
				slog.String("tag", tagIPv4DoesntWork))
			continue
		}
		if probe.Address != "" && collector.IsInternetRoutable(probe.Address) {
			validProbes = append(validProbes, probe)
		}
	}
	return validProbes
}

// filterSelectableTargets ignores the unresponsive-target marks by design; rankTargets
// handles those by ordering instead.
func filterSelectableTargets(probes []Probe) []Probe {
	var selectable []Probe
	for _, probe := range probes {
		if probe.Address != "" {
			selectable = append(selectable, probe)
		}
	}
	return selectable
}

// rankTargets ranks marked probes last rather than excluding them, so a location whose
// every candidate is marked keeps a target instead of losing its measurement (#4182).
func rankTargets(probes []Probe, latitude, longitude float64, measurementState *MeasurementState) []Probe {
	var unmarked, marked []Probe
	for _, probe := range probes {
		if measurementState.IsTargetUnresponsive(probe.ID) {
			marked = append(marked, probe)
		} else {
			unmarked = append(unmarked, probe)
		}
	}
	return append(
		getNearestProbesSorted(unmarked, latitude, longitude, len(unmarked)),
		getNearestProbesSorted(marked, latitude, longitude, len(marked))...,
	)
}

func filterResponsiveProbes(probes []Probe, measurementState *MeasurementState) []Probe {
	var responsiveProbes []Probe
	for _, probe := range probes {
		if !measurementState.IsProbeUnresponsive(probe.ID) && probe.Address != "" {
			responsiveProbes = append(responsiveProbes, probe)
		}
	}
	return responsiveProbes
}

func (c *Collector) parseLatencyFromResult(result any) (time.Duration, time.Time, int) {
	resultMap, ok := result.(map[string]any)
	if !ok {
		return 0 * time.Millisecond, time.Time{}, 0
	}

	probeID := 0
	if prb, ok := resultMap["prb_id"].(float64); ok {
		probeID = int(prb)
	}

	timestamp := time.Time{}
	if ts, ok := resultMap["timestamp"].(float64); ok {
		timestamp = time.Unix(int64(ts), 0).UTC()
	}

	if resultArray, ok := resultMap["result"].([]any); ok {
		for _, pingResult := range resultArray {
			if pingMap, ok := pingResult.(map[string]any); ok {
				if rtt, ok := pingMap["rtt"].(float64); ok && rtt > 0 {
					return time.Duration(rtt*1000) * time.Microsecond, timestamp, probeID
				}
			}
		}
	}

	return 0, timestamp, probeID
}

func (c *Collector) ClearAllMeasurements(ctx context.Context) error {
	c.log.Info("Retrieving all measurements")

	measurements, err := c.client.GetAllMeasurements(ctx, c.measurementTag())
	if err != nil {
		return collector.NewAPIError("get_measurements", "failed to get measurements", err)
	}

	if len(measurements) == 0 {
		c.log.Info("No measurements found to clear")
		return nil
	}

	c.log.Info("Found measurements to clear", slog.Int("count", len(measurements)))

	successCount := 0
	errorCount := 0

	for _, measurement := range measurements {
		// Skip already stopped measurements
		if measurement.Status.Name == "Stopped" {
			c.log.Debug("Skipping measurement - already stopped", slog.Int("measurement_id", measurement.ID))
			continue
		}

		// Only clear this mode's measurements to avoid affecting other measurements
		if !c.ownsDescription(measurement.Description) {
			c.log.Debug("Skipping measurement - not a DoubleZero measurement",
				slog.Int("measurement_id", measurement.ID),
				slog.String("description", measurement.Description))
			continue
		}

		c.log.Info("Stopping measurement",
			slog.Int("measurement_id", measurement.ID),
			slog.String("description", measurement.Description))

		if err := c.client.StopMeasurement(context.Background(), measurement.ID); err != nil {
			c.log.Warn("Error stopping measurement",
				slog.Int("measurement_id", measurement.ID),
				slog.String("error", err.Error()))
			errorCount++
		} else {
			c.log.Info("Successfully stopped measurement",
				slog.Int("measurement_id", measurement.ID))
			successCount++
		}

		// Add a small delay to avoid rate limiting
		time.Sleep(CallDelay)
	}

	c.log.Info("Clear measurements completed",
		slog.Int("successful", successCount),
		slog.Int("errors", errorCount))

	if errorCount > 0 {
		return collector.NewAPIError("process_measurements", "failed to process measurements", nil).
			WithContext("error_count", errorCount)
	}

	return nil
}

func (c *Collector) ListMeasurements(ctx context.Context) error {
	measurements, err := c.client.GetAllMeasurements(ctx, c.measurementTag())
	if err != nil {
		return collector.NewAPIError("get_measurements", "failed to get measurements", err)
	}

	fmt.Println("ID,Description,Target,Status,Type")

	for _, measurement := range measurements {
		description := exporter.EscapeCSVField(measurement.Description)

		fmt.Printf("%d,%s,%s,%s,%s\n",
			measurement.ID,
			description,
			measurement.Target,
			measurement.Status.Name,
			measurement.Type)
	}

	return nil
}

// ListAtlasProbes displays a list of nearby RIPE Atlas probes for the given locations
func (c *Collector) ListAtlasProbes(ctx context.Context, locations []collector.LocationMatch) error {
	if len(locations) == 0 {
		c.log.Warn("No locations found")
		return collector.ErrNoDevicesFound
	}

	// Convert LocationMatch to LocationProbeMatch
	var locationProbeMatches []LocationProbeMatch
	for _, loc := range locations {
		locationProbeMatches = append(locationProbeMatches, LocationProbeMatch{
			LocationMatch: loc,
			NearbyProbes:  []Probe{},
			ProbeCount:    0,
		})
	}
	fmt.Printf("Found %d locations\n", len(locations))

	locationMatches, err := c.client.GetProbesForLocations(ctx, locationProbeMatches)
	if err != nil {
		return collector.NewAPIError("get_probes_for_locations", "failed to get probes for locations", err).
			WithContext("location_count", len(locations))
	}

	fmt.Println("\n=== RIPE Atlas Probe Discovery Results ===")
	for _, match := range locationMatches {
		fmt.Printf("\nLocation: %s\n", match.LocationCode)
		fmt.Printf("Coordinates: %.6f, %.6f\n", match.Latitude, match.Longitude)

		if match.ProbeCount == 0 {
			fmt.Println("Nearby Probes (0):")
			fmt.Println("  No probes found")
			continue
		}

		probeDistances := calculateAndSortProbeDistances(match.NearbyProbes, match.Latitude, match.Longitude)

		maxProbes := 15
		if len(probeDistances) < maxProbes {
			maxProbes = len(probeDistances)
		}

		fmt.Printf("Nearby Probes (showing closest %d of %d):\n", maxProbes, len(probeDistances))

		for i := 0; i < maxProbes; i++ {
			probe := probeDistances[i].Probe
			distance := probeDistances[i].Distance

			fmt.Printf("  %d. %s [ID: %d] - ASN: %d - %.2f km away\n",
				i+1, probe.Address, probe.ID, probe.ASN, distance)

			if probe.AddressV6 != "" {
				fmt.Printf("      IPv6: %s\n", probe.AddressV6)
			}

			fmt.Printf("      Status: %s, Type: %s\n",
				probe.Status.Name, probe.Type)
		}
	}

	return nil
}

func (c *Collector) ExportMeasurementResults(ctx context.Context, stateDir string) error {
	measurementState, err := c.ensureMeasurementStateLoaded(stateDir)
	if err != nil {
		c.log.Error("Refusing to export: measurement state could not be loaded",
			slog.String("error", err.Error()))
		return fmt.Errorf("failed to load measurement state: %w", err)
	}

	measurements, err := c.client.GetAllMeasurements(ctx, c.measurementTag())
	if err != nil {
		return collector.NewAPIError("get_measurements", "failed to get measurements", err)
	}

	if len(measurements) == 0 {
		c.log.Info("No measurements found to export")
		return nil
	}

	// Filter for active DoubleZero measurements
	var activeMeasurements []Measurement
	for _, measurement := range measurements {
		if c.ownsDescription(measurement.Description) && measurement.Status.Name != "Stopped" {
			activeMeasurements = append(activeMeasurements, measurement)
		}
	}

	if len(activeMeasurements) == 0 {
		c.log.Info("No active DoubleZero measurements found to export")
		return nil
	}

	c.log.Info("Found active DoubleZero measurements to export", slog.Int("count", len(activeMeasurements)))

	// Calculate expected samples based on unique exchange pairs (upper triangular matrix)
	// Build a set of all exchanges that have probes
	exchangesWithProbes := make(map[string]bool)
	for _, measurement := range activeMeasurements {
		if meta, hasMeta := measurementState.GetMetadata(measurement.ID); hasMeta {
			// Target exchange has a probe
			exchangesWithProbes[meta.TargetLocation] = true
			// Source exchanges have probes
			for _, source := range meta.Sources {
				exchangesWithProbes[source.LocationCode] = true
			}
		}
	}

	// Convert to sorted slice for consistent ordering
	var exchanges []string
	for exchange := range exchangesWithProbes {
		exchanges = append(exchanges, exchange)
	}
	sort.Strings(exchanges)

	// Count unique pairs (upper triangular matrix) and track per circuit
	expectedSamples := 0
	circuitExpectedSamples := make(map[string]int)
	for i := 0; i < len(exchanges); i++ {
		for j := i + 1; j < len(exchanges); j++ {
			// Both exchanges have probes, so this pair should have a measurement
			expectedSamples++
			// Verify exchanges are sorted as expected
			if exchanges[i] > exchanges[j] {
				c.log.Warn("Exchanges not in expected sorted order",
					slog.String("exchange_i", exchanges[i]),
					slog.String("exchange_j", exchanges[j]))
			}
			circuit := fmt.Sprintf("%s → %s", exchanges[i], exchanges[j])
			circuitExpectedSamples[circuit] = 1
		}
	}

	// Track expected samples metric per circuit
	for circuit, count := range circuitExpectedSamples {
		metrics.LatencySamplesPerCollectionIntervalExpected.WithLabelValues("ripeatlas", circuit).Add(float64(count))
	}

	if expectedSamples > 0 {
		c.log.Info("RIPE Atlas - Added expected samples metrics",
			slog.Int("total_expected_samples", expectedSamples),
			slog.Int("exchanges_with_probes", len(exchanges)),
			slog.Int("circuits", len(circuitExpectedSamples)))
	}

	recordCount := 0
	circuitActualSamples := make(map[string]int)

	for _, measurement := range activeMeasurements {
		count, records, err := c.exportSingleMeasurementResults(ctx, measurement, measurementState)
		if err != nil {
			c.log.Warn("Failed to export measurement results",
				slog.Int("measurement_id", measurement.ID),
				slog.String("description", measurement.Description),
				slog.String("error", err.Error()))
			continue // Skip this measurement if export fails
		} else {
			recordCount += count
			// Track actual samples per circuit
			for _, record := range records {
				// Create circuit label with alphabetically sorted exchanges
				var circuit string
				if record.SourceExchangeCode < record.TargetExchangeCode {
					circuit = fmt.Sprintf("%s → %s", record.SourceExchangeCode, record.TargetExchangeCode)
				} else {
					circuit = fmt.Sprintf("%s → %s", record.TargetExchangeCode, record.SourceExchangeCode)
				}
				circuitActualSamples[circuit]++
			}
		}
	}

	if err := measurementState.Save(); err != nil {
		c.log.Warn("Failed to save timestamps", slog.String("error", err.Error()))
		return err
	}
	c.log.Debug("Updated timestamp tracking file", slog.String("state_dir", stateDir))

	// Track actual samples metric per circuit
	for circuit, count := range circuitActualSamples {
		metrics.LatencySamplesPerCollectionIntervalActual.WithLabelValues("ripeatlas", circuit).Add(float64(count))
	}

	if recordCount > 0 {
		c.log.Info("RIPE Atlas - Added actual samples metrics",
			slog.Int("total_actual_samples", recordCount),
			slog.Int("circuits", len(circuitActualSamples)))
	}

	// Track missing samples metric for circuits that were expected but not received
	missingSamples := 0
	var missingCircuits []string
	for circuit := range circuitExpectedSamples {
		if _, exists := circuitActualSamples[circuit]; !exists {
			metrics.LatencySamplesPerCollectionIntervalMissing.WithLabelValues(c.env, circuit, "ripeatlas").Add(1)
			missingSamples++
			missingCircuits = append(missingCircuits, circuit)
		}
	}
	if missingSamples > 0 {
		sort.Strings(missingCircuits)
		c.log.Info("RIPE Atlas - Tracked missing samples",
			slog.Int("missing_samples", missingSamples),
			slog.Int("expected_circuits", len(circuitExpectedSamples)),
			slog.Int("actual_circuits", len(circuitActualSamples)),
			slog.Any("missing_circuits", missingCircuits))
	}

	c.log.Info("Successfully exported measurement results",
		slog.Int("records_written", recordCount))

	return nil
}

func (c *Collector) exportSingleMeasurementResults(ctx context.Context, measurement Measurement, measurementState *MeasurementState) (int, []exporter.Record, error) {
	lastTimestampUnix, exists := measurementState.GetLastTimestamp(measurement.ID)
	lastTimestamp := time.Unix(lastTimestampUnix, 0)

	// A stall shows up two ways: an empty page, and a page whose results are all
	// timeouts, which parse to zero valid latencies and so export nothing either. Both
	// leave the cursor where it was, so key the signal off that rather than off the page.
	stalled := exists && time.Since(lastTimestamp) > staleMeasurementWarnAfter

	c.log.Debug("Processing measurement",
		slog.Int("measurement_id", measurement.ID),
		slog.String("description", measurement.Description),
		slog.Bool("has_timestamp", exists),
		slog.Time("last_timestamp", lastTimestamp))

	meta, hasMeta := measurementState.GetMetadata(measurement.ID)
	if !hasMeta {
		c.log.Warn("No metadata found for measurement",
			slog.Int("measurement_id", measurement.ID))
		return 0, nil, nil
	}

	targetLocation := meta.TargetLocation
	probeToLocationLocal := make(map[int]string, len(meta.Sources))
	// Snapshot of the per-probe marks, taken once so the gate cannot move mid-pass.
	sourceMarks := make(map[int]SourceProbeMeta, len(meta.Sources))
	for _, source := range meta.Sources {
		probeToLocationLocal[source.ProbeID] = source.LocationCode
		sourceMarks[source.ProbeID] = source
	}

	fetchFrom := lastTimestampUnix
	if fetchFrom > 0 {
		fetchFrom = max(fetchFrom-int64(ResultLookback.Seconds()), 0)
	}

	results, err := c.client.GetMeasurementResultsIncremental(ctx, measurement.ID, fetchFrom)
	if err != nil {
		c.log.Warn("Failed to get results for measurement",
			slog.Int("measurement_id", measurement.ID),
			slog.String("error", err.Error()))
		return 0, nil, err
	}

	if len(results) == 0 {
		if stalled {
			c.warnStalled(measurement.ID, meta.TargetLocation, lastTimestamp, len(results))
		} else {
			c.log.Debug("No new results for measurement",
				slog.Int("measurement_id", measurement.ID),
				slog.String("target_location", meta.TargetLocation),
				slog.Int64("query_start_timestamp", fetchFrom))
		}
		return 0, nil, nil
	}

	c.log.Info("Retrieved new results for measurement",
		slog.Int("measurement_id", measurement.ID),
		slog.String("target_location", meta.TargetLocation),
		slog.Int("result_count", len(results)),
		slog.Int64("query_start_timestamp", fetchFrom))

	var maxTimestamp time.Time
	processedResults := 0

	// Tally every ping aimed at the target so a target that replies steadily but
	// rarely can be told apart from a healthy one. Both look identical to the
	// staleness check, which only asks whether anything came back at all.
	var targetAttempts, targetSuccesses, newestResult int64
	countedUpTo := time.Now().Unix()

	exported := make(map[int]int64, len(meta.Sources))

	// Process results - use slice to preserve all samples
	var records []exporter.Record
	for _, result := range results {
		// Parse latency from result (now also returns probe ID)
		latency, timestamp, probeID := c.parseLatencyFromResult(result)
		resultAt := timestamp.Unix()

		// Exclude per probe, not per measurement. The measurement cursor is the newest
		// timestamp any probe reached, so gating on it permanently discards a slow
		// probe's result for an interval its peers already reported.
		//
		// The comparison is inclusive: a result sharing the mark's second is skipped,
		// which undercounts rather than risks blacklisting a usable target.
		gate := lastTimestampUnix
		mark, listed := sourceMarks[probeID]
		if listed {
			gate = mark.LastExportedAt
		}
		if resultAt <= gate {
			continue
		}

		// Timestamps are probe-reported: a clock-skewed one would otherwise tally a bogus
		// attempt and park this probe's marks and the cursor ahead of wall clock.
		if resultAt > countedUpTo {
			c.log.Debug("Skipping future-dated result",
				slog.Int("measurement_id", measurement.ID),
				slog.Int("probe_id", probeID),
				slog.Int64("result_at", resultAt))
			continue
		}

		// A timeout never advances an unlisted probe's gate, the measurement cursor, so
		// without the loss cursor every lookback pass would tally it again and walk the
		// target toward rotation. A listed probe's own mark already dropped its replays.
		if listed || resultAt > meta.TargetLossCursor {
			targetAttempts++
			if latency > 0 {
				targetSuccesses++
			}
			if resultAt > newestResult {
				newestResult = resultAt
			}
		}

		// A result the probe uploaded proves it ran the measurement even if nothing came
		// back, and LastResponseAt aging out rotates the probe (Step 4b) and recreates
		// measurements. This is liveness, so it never waits on the exporter.
		measurementState.UpdateSourceProbeResponse(measurement.ID, probeID, resultAt)

		if resultAt > exported[probeID] {
			exported[probeID] = resultAt
		}

		if latency > 0 {
			if timestamp.After(maxTimestamp) {
				maxTimestamp = timestamp
			}

			sourceLocation, known := probeToLocationLocal[probeID]
			if !known {
				sourceLocation = "Unknown"
			}

			record := exporter.Record{
				DataProvider: exporter.DataProviderNameRIPEAtlas,
				// Source and target are swapped here to match alphabetical ordering expected by downstream systems.
				// We alphabetically sort the measurements by exchange code, but from the perspective of the measurement
				// we are pinging from a remote probe to our target exchange.
				SourceExchangeCode: targetLocation,
				TargetExchangeCode: sourceLocation,
				Timestamp:          timestamp,
				RTT:                latency,
			}

			if c.cloudMode {
				// A reply from a probe the measurement does not list is dropped under the same
				// reason as a lost result from that probe.
				if !known {
					c.dropCloudResult(measurement.ID, probeID, cloudDropUnknownProbe)
					continue
				}

				// A cloud record keeps the true direction, so the swap above does not apply to it.
				// The region of the probe sent the ping, and the target region received it.
				record.SourceExchangeCode, record.TargetExchangeCode = sourceLocation, targetLocation

				sent, received := parsePacketCountsFromResult(result)
				cloudInfo, ok := c.cloudInfoFor(sourceLocation, targetLocation, probeID, sent, received)
				if !ok {
					c.dropCloudResult(measurement.ID, probeID, cloudDropIdentity)
					continue
				}
				record.Cloud = cloudInfo
			}

			records = append(records, record)

			processedResults++
		} else if c.cloudMode {
			// A result that got no reply is exported with a zero RTT, which keeps total loss
			// distinguishable from a pair that was never measured.
			sourceLocation, ok := probeToLocationLocal[probeID]
			if !ok {
				c.dropCloudResult(measurement.ID, probeID, cloudDropUnknownProbe)
				continue
			}

			sent, received := parsePacketCountsFromResult(result)
			if reason := lossResultProblem(sent, received, timestamp); reason != "" {
				c.dropCloudResult(measurement.ID, probeID, reason)
				continue
			}

			cloudInfo, ok := c.cloudInfoFor(sourceLocation, targetLocation, probeID, sent, received)
			if !ok {
				c.dropCloudResult(measurement.ID, probeID, cloudDropIdentity)
				continue
			}

			if timestamp.After(maxTimestamp) {
				maxTimestamp = timestamp
			}

			// Like a sample, a loss record keeps the true direction of the ping.
			records = append(records, exporter.Record{
				DataProvider:       exporter.DataProviderNameRIPEAtlas,
				SourceExchangeCode: sourceLocation,
				TargetExchangeCode: targetLocation,
				Timestamp:          timestamp,
				RTT:                0,
				Cloud:              cloudInfo,
			})
		}
	}

	// A recovered late upload is older than samples already written, so order each
	// partition explicitly. Across passes per-probe gating already keeps them in order.
	sort.SliceStable(records, func(i, j int) bool {
		a, b := records[i], records[j]
		if a.SourceExchangeCode != b.SourceExchangeCode {
			return a.SourceExchangeCode < b.SourceExchangeCode
		}
		if a.TargetExchangeCode != b.TargetExchangeCode {
			return a.TargetExchangeCode < b.TargetExchangeCode
		}
		return a.Timestamp.Before(b.Timestamp)
	})

	// Write the batch of records with the exporter.
	if len(records) > 0 {
		if err := c.exporter.WriteRecords(ctx, records); err != nil {
			c.log.Warn("RIPE Atlas failed to write records", "error", err.Error(), "records", len(records))
			return 0, nil, fmt.Errorf("failed to write records: %w", err)
		}
	}

	// Only once the batch is durable: advancing a mark past a failed write would lose
	// those results.
	for probeID, at := range exported {
		measurementState.UpdateSourceProbeExported(measurement.ID, probeID, at)
	}

	// Counted only once the batch is durable. A failed write leaves every cursor where
	// it was, so the same results come back next time and are counted then; counting
	// before the write would tally them on every failed attempt.
	measurementState.RecordTargetResults(measurement.ID, targetAttempts, targetSuccesses, newestResult, countedUpTo)

	// Update the timestamp tracker with the newest timestamp seen
	if maxTimestamp.After(lastTimestamp) {
		measurementState.UpdateTimestamp(measurement.ID, maxTimestamp.Unix())
		c.log.Info("Updated timestamp for measurement",
			slog.Int("measurement_id", measurement.ID),
			slog.String("target_location", meta.TargetLocation),
			slog.Time("old_timestamp", lastTimestamp),
			slog.Time("new_timestamp", maxTimestamp),
			slog.Int("raw_results", len(results)),
			slog.Int("valid_latencies", processedResults),
			slog.Int("exported_records", len(records)))
	} else if len(records) > 0 {
		c.log.Info("Exported late results from behind the cursor",
			slog.Int("measurement_id", measurement.ID),
			slog.String("target_location", meta.TargetLocation),
			slog.Time("last_timestamp", lastTimestamp),
			slog.Time("max_result_timestamp", maxTimestamp),
			slog.Int("exported_records", len(records)))
	} else if stalled {
		c.warnStalled(measurement.ID, meta.TargetLocation, lastTimestamp, len(results))
	}

	return len(records), records, nil
}

// warnStalled reports a measurement that has produced no new sample for
// staleMeasurementWarnAfter, meaning its circuits are going missing. The measurement
// creation cycle marks the probes responsible, an hour in.
func (c *Collector) warnStalled(measurementID int, targetLocation string, lastTimestamp time.Time, rawResults int) {
	c.log.Warn("No new samples since last export (measurement stalled?)",
		slog.Int("measurement_id", measurementID),
		slog.String("target_location", targetLocation),
		slog.Time("last_timestamp", lastTimestamp),
		slog.Duration("stale_for", time.Since(lastTimestamp)),
		slog.Int("raw_results", rawResults))
}

// sourcesWithoutSamples tallies source probes that have produced no successful sample
// since their measurement started, keyed by source location, along with the total
// and a sample of at most sampleLimit human-readable identifiers.
//
// A source's LastResponseAt is zeroed whenever its measurement is created and is only
// ever advanced by a sample with a latency above zero, so a zero on a measurement
// started before startedBefore (a unix timestamp) means that probe has contributed
// nothing to it. A measurement's start is its clockStart: when it was first seen started
// after waiting, or else its creation. Measurements RIPE has not started yet, and those
// with an unknown creation time, are skipped, since their sources cannot have answered
// or their age cannot be judged.
//
// This deliberately does not claim a cause, because the state cannot distinguish one.
// A zero means RIPE never dispatched the enlistment, or the path is at total packet
// loss and every result parsed to zero latency (parseLatencyFromResult returns 0 for a
// ping array carrying no rtt). Both dark the circuit; only the first is RIPE's fault.
func sourcesWithoutSamples(measurements []Measurement, state *MeasurementState, startedBefore int64, sampleLimit int) (map[string]int, int, []string) {
	byLocation := map[string]int{}
	total := 0
	var sample []string

	for _, measurement := range measurements {
		if measurementNotStarted(measurement) {
			continue
		}
		meta, hasMeta := state.GetMetadata(measurement.ID)
		if !hasMeta || meta.CreatedAt == 0 || meta.clockStart() >= startedBefore {
			continue
		}
		for _, source := range meta.Sources {
			if source.LastResponseAt != 0 {
				continue
			}
			byLocation[source.LocationCode]++
			total++
			if len(sample) < sampleLimit {
				sample = append(sample, fmt.Sprintf("%s <- %s (probe %d, measurement %d)",
					meta.TargetLocation, source.LocationCode, source.ProbeID, measurement.ID))
			}
		}
	}

	return byLocation, total, sample
}

// ensureMeasurementStateLoaded reads the shared measurement state, retrying on every call
// until a read succeeds, so a state file repaired out of band resumes the collector without
// a restart.
//
// Both the management and the export cycle must refuse to run while this returns an error.
// Management would reconcile against an empty tracker and delete the fleet; export would
// save that empty tracker over the file and hand the next management cycle the same
// outcome one interval later.
func (c *Collector) ensureMeasurementStateLoaded(stateDir string) (*MeasurementState, error) {
	c.mu.Lock()
	defer c.mu.Unlock()

	// Create the directory before reading, so a state dir that does not exist yet is a first
	// deploy rather than an unreadable path: a typo'd or not-yet-mounted --state-dir
	// otherwise reads as a clean empty state and reconciliation deletes the live fleet.
	if err := os.MkdirAll(stateDir, 0755); err != nil {
		return nil, fmt.Errorf("failed to create state directory: %w", err)
	}

	if c.measurementState == nil {
		c.measurementState = NewMeasurementState(filepath.Join(stateDir, c.timestampFileName()))
	}
	if c.measurementStateLoaded {
		return c.measurementState, nil
	}
	if err := c.measurementState.Load(); err != nil {
		return nil, err
	}
	c.measurementStateLoaded = true
	return c.measurementState, nil
}

func (c *Collector) RunRipeAtlasMeasurementCreation(ctx context.Context, dryRun bool, probesPerLocation int, stateDir string, samplingInterval time.Duration) error {
	c.log.Info("Running RIPE Atlas measurement creation")

	if _, err := c.ensureMeasurementStateLoaded(stateDir); err != nil {
		c.log.Error("Refusing to manage measurements: measurement state could not be loaded",
			slog.String("error", err.Error()))
		return fmt.Errorf("failed to load measurement state: %w", err)
	}

	locations := c.getLocationsFunc(ctx)
	if len(locations) == 0 {
		c.log.Warn("No locations found for RIPE Atlas measurements")
		return collector.ErrNoDevicesFound
	}

	c.log.Info("Operation started: ripe_atlas_measurement_cycle",
		slog.Int("probes_per_location", probesPerLocation),
		slog.Bool("dry_run", dryRun),
		slog.Int("location_count", len(locations)))

	// The node file names each cloud region's probes, so cloud mode runs no probe discovery and
	// matches no probe by proximity. Selection happens in configureMeasurements.
	var locationMatches []LocationProbeMatch
	if c.cloudMode {
		for _, loc := range locations {
			locationMatches = append(locationMatches, LocationProbeMatch{LocationMatch: loc})
		}
	} else {
		// Convert LocationMatch to LocationProbeMatch
		var locationProbeMatches []LocationProbeMatch
		for _, loc := range locations {
			locationProbeMatches = append(locationProbeMatches, LocationProbeMatch{
				LocationMatch: loc,
				NearbyProbes:  []Probe{},
				ProbeCount:    0,
			})
		}
		c.log.Info("Found locations", slog.Int("location_count", len(locations)))

		// Get probes for all locations
		var err error
		locationMatches, err = c.client.GetProbesForLocations(ctx, locationProbeMatches)
		if err != nil {
			return collector.NewAPIError("get_probes_for_locations", "failed to get probes for locations", err).
				WithContext("location_count", len(locations))
		}

		c.log.Info("Found probes for locations", slog.Int("locations_with_probes", len(locationMatches)))

		c.mu.Lock()
		c.probeToLocation = make(map[int]string)
		for _, match := range locationMatches {
			if len(match.NearbyProbes) > 0 {
				// Map the closest probe to this location
				nearestProbes := getNearestProbesSorted(match.NearbyProbes,
					match.Latitude, match.Longitude, probesPerLocation)
				if len(nearestProbes) > 0 {
					c.probeToLocation[nearestProbes[0].ID] = match.LocationCode

					// Calculate and record distance to nearest probe
					nearestProbe := nearestProbes[0]
					if len(nearestProbe.Geometry.Coordinates) >= 2 {
						distance := collector.HaversineDistance(
							match.Latitude, match.Longitude,
							nearestProbe.Geometry.Coordinates[1], nearestProbe.Geometry.Coordinates[0])
						metrics.DistanceFromExchangeToProbe.WithLabelValues("ripeatlas", match.LocationCode).Set(distance)
					}
				}
			}
		}
		c.mu.Unlock()
	}

	// Configure measurements between locations
	if err := c.configureMeasurements(ctx, locationMatches, dryRun, probesPerLocation, stateDir, samplingInterval); err != nil {
		return collector.NewAPIError("configure_measurements", "failed to configure measurements", err).
			WithContext("location_count", len(locationMatches))
	}

	c.log.Info("Operation completed: ripe_atlas_measurement_cycle")
	return nil
}

func (c *Collector) configureMeasurements(ctx context.Context, locationMatches []LocationProbeMatch, dryRun bool, probesPerLocation int, stateDir string, samplingInterval time.Duration) error {
	// Step 1: Get measurement state (shared instance from RunRipeAtlasMeasurementCreation,
	// or fallback for standalone/test usage).
	measurementState := c.measurementState
	if measurementState == nil {
		timestampFile := filepath.Join(stateDir, c.timestampFileName())
		measurementState = NewMeasurementState(timestampFile)
		if err := measurementState.Load(); err != nil {
			c.log.Error("Failed to load measurement state", slog.String("error", err.Error()))
			return fmt.Errorf("failed to load measurement state: %w", err)
		}
	}

	// Step 2: Augment locations where all known probes are marked unresponsive with
	// non-anchor fallback probes, then generate the list of measurements we want.
	//
	// fetchProbesWithErrorHandling already falls back to non-anchor probes when the
	// RIPE Atlas API returns no anchors at all. But that covers only the "no anchors in
	// area" case. Here we handle a different failure mode: RIPE Atlas still reports the
	// anchor as "Connected" (so fetchProbesWithErrorHandling sees it and returns it), but
	// the probe has stopped responding to our measurements and was marked unresponsive in
	// the local measurement state. Without this pass the location keeps targeting the
	// marked anchor when a working probe is a wider fetch away.
	//
	// Cloud mode has no substitute to reach for: a probe outside the region's own list would
	// measure a different path than the one recorded for that region.
	var liveCloudProbes map[int]bool
	if c.cloudMode {
		liveCloudProbes = c.cloudLiveProbes(ctx)
		locationMatches = c.selectCloudProbes(locationMatches, liveCloudProbes, measurementState)
	} else {
		locationMatches = c.fetchFallbackProbesForUnresponsiveLocations(ctx, locationMatches, measurementState)
	}

	// Step 3: Generate the list of measurements we want, skipping unresponsive probes
	wantedMeasurements := c.generateWantedMeasurements(locationMatches, probesPerLocation, measurementState)

	// Step 4: Get all existing measurements
	// A failed fetch is not an empty fleet: substituting an empty list made every wanted
	// measurement look missing and every tracked one orphaned, so one API blip deleted and
	// recreated the entire fleet (#4169). Losing an interval of reconciliation is the
	// cheaper failure.
	existingMeasurements, err := c.client.GetAllMeasurements(ctx, c.measurementTag())
	if err != nil {
		c.log.Error("Failed to get existing measurements, skipping this measurement management cycle",
			slog.String("error", err.Error()))
		return fmt.Errorf("failed to get existing measurements: %w", err)
	}

	// Filter for this mode's measurements only
	var doubleZeroMeasurements []Measurement
	for _, m := range existingMeasurements {
		if c.ownsDescription(m.Description) && m.Status.Name != "Stopped" {
			doubleZeroMeasurements = append(doubleZeroMeasurements, m)
		}
	}

	// Step 3: Build map of existing measurements by target location
	//
	// A target can have more than one: a replacement is created before RIPE has applied
	// the stop of the one it replaces, and both stay listed until it does. Keep the one
	// we hold metadata for, and the newest of those. Taking whichever was listed last
	// could pick the replaced one, whose metadata is gone, and recreate the target again.
	existingByTarget := make(map[string]Measurement)
	for _, m := range doubleZeroMeasurements {
		if targetLocation, ok := c.targetLocationFromDescription(m.Description); ok {
			if prev, ok := existingByTarget[targetLocation]; ok && preferExisting(prev, m, measurementState) {
				continue
			}
			existingByTarget[targetLocation] = m
		}
	}

	// Step 4: Prune expired unresponsive probes so they get retried
	if pruned := measurementState.PruneExpiredUnresponsiveTargets(); pruned > 0 {
		c.log.Info("Pruned expired unresponsive targets",
			slog.Int("pruned_count", pruned))
	}
	if pruned := measurementState.PruneExpiredUnresponsiveProbes(); pruned > 0 {
		c.log.Info("Pruned expired unresponsive probes",
			slog.Int("pruned_count", pruned))
	}

	// Detect unresponsive probes (no exports after 1 hour)
	currentTime := time.Now().Unix()
	probeTimeout := currentTime - 3600 // 1 hour
	newUnresponsiveProbes := 0
	stateChanged := 0

	// Measurements whose target was judged stale or lossy in this cycle. Step 4b uses
	// this rather than a standing probe-level mark: under rank-last a marked target
	// keeps its measurement, so a probe-level check is re-satisfied every cycle and
	// would exempt that measurement's sources from inspection permanently.
	targetFailedThisCycle := make(map[int]bool)
	for _, measurement := range doubleZeroMeasurements {
		if meta, hasMeta := measurementState.GetMetadata(measurement.ID); hasMeta {
			// RIPE has not started it, so no probe has had a chance to answer. Judging it
			// would mark a healthy target unresponsive and recreate the measurement, which
			// restarts the wait.
			if measurementNotStarted(measurement) {
				if measurementState.MarkWaiting(measurement.ID) {
					stateChanged++
				}
				c.log.Info("Measurement not started by RIPE yet, skipping staleness check",
					slog.Int("measurement_id", measurement.ID),
					slog.String("target_location", meta.TargetLocation),
					slog.String("status", measurement.Status.Name),
					slog.Time("created_at", time.Unix(meta.CreatedAt, 0)))
				continue
			}

			// The hour to export counts from when a measurement that waited is first seen
			// started, not from its creation: one that waited in Specified past the hour
			// would otherwise be judged never_exported on its first started cycle.
			if measurementState.MarkStarted(measurement.ID, currentTime) {
				stateChanged++
				meta, _ = measurementState.GetMetadata(measurement.ID)
			}
			startedAt := meta.clockStart()

			// Check if measurement is stale - either never exported, or last export was too long ago
			isStale := false
			var reason string

			if meta.LastExportAt == 0 && startedAt > 0 && startedAt < probeTimeout {
				// Case 1: Started > 1 hour ago but never exported
				isStale = true
				reason = "never_exported"
			} else if meta.LastExportAt > 0 && meta.LastExportAt < probeTimeout {
				// Case 2: Last export was > 1 hour ago
				isStale = true
				reason = "no_recent_exports"
			}

			if isStale {
				if c.cloudMode {
					// The target is an address, not a probe, so nothing here names a probe to blame.
					c.log.Warn("Measurement has no recent exports",
						slog.Int("measurement_id", measurement.ID),
						slog.String("target_location", meta.TargetLocation),
						slog.String("target_address", meta.TargetAddress),
						slog.String("reason", reason),
						slog.Time("created_at", time.Unix(meta.CreatedAt, 0)),
						slog.Time("last_export_at", time.Unix(meta.LastExportAt, 0)))
					continue
				}
				// never_exported is the offline case: the measurement has produced
				// nothing at all in its first hour, and a probe that is offline while
				// RIPE still reports it Connected cannot source either, so it leaves
				// both pools. no_recent_exports is the NAT-like case — a probe that
				// used to answer and stopped — where the target list alone is right.
				//
				// This is the only route out of the source pool for such a probe, since
				// its LastResponseAt never leaves zero and Step 4b deliberately skips
				// that. It misses a probe that is nobody's target, which is just the
				// alphabetically last metro; that one is covered by no_recent_responses
				// once it has uploaded anything at all.
				markedSource := reason == "never_exported"
				measurementState.AddUnresponsiveTarget(meta.TargetProbeID)
				if markedSource {
					measurementState.AddUnresponsiveProbe(meta.TargetProbeID)
				}
				c.log.Warn("Marking probe as unresponsive - no exports after 1 hour",
					slog.Int("measurement_id", measurement.ID),
					slog.Int("probe_id", meta.TargetProbeID),
					slog.String("target_location", meta.TargetLocation),
					slog.String("reason", reason),
					slog.Bool("marked_target_list", true),
					slog.Bool("marked_source_list", markedSource),
					slog.Time("created_at", time.Unix(meta.CreatedAt, 0)),
					slog.Time("last_export_at", time.Unix(meta.LastExportAt, 0)))
				targetFailedThisCycle[measurement.ID] = true
				newUnresponsiveProbes++
				continue
			}

			// The loss check below names a target probe too, which cloud mode does not have.
			if c.cloudMode {
				continue
			}

			// The ratio pools every source's outcomes but charges the verdict to the
			// target, with no per-source attribution. With one source it is that single
			// circuit's reachability, so a broken path would rotate a target that
			// answered everything which reached it. Two sources contributing equally cap
			// one dead path at exactly 0.5, which does not clear MaxTargetLossRatio.
			// Sources come only from locations sorting after the target, so the
			// alphabetically penultimate metro has exactly one. Per-source tallying
			// would do better and is left to its own change.
			if len(meta.Sources) < 2 {
				c.log.Debug("Skipping target loss check, too few sources to attribute loss to the target",
					slog.Int("measurement_id", measurement.ID),
					slog.String("target_location", meta.TargetLocation),
					slog.Int("source_count", len(meta.Sources)))
				continue
			}

			// A target can reply often enough to clear the staleness check above and
			// still drop most of what is aimed at it. The surviving samples arrive too
			// sparsely to keep every circuit fresh, so circuits take turns falling out
			// of the freshness window and the location looks intermittently absent
			// rather than plainly broken.
			if lossy, attempts, successes := measurementState.EvaluateTargetLoss(measurement.ID, currentTime); lossy {
				c.log.Warn("Marking probe as unresponsive - target loss above threshold",
					slog.Int("measurement_id", measurement.ID),
					slog.Int("probe_id", meta.TargetProbeID),
					slog.String("target_location", meta.TargetLocation),
					slog.String("reason", "excessive_target_loss"),
					slog.Int64("attempts", attempts),
					slog.Int64("successes", successes),
					slog.Float64("loss_ratio", 1-float64(successes)/float64(attempts)),
					slog.Float64("max_loss_ratio", MaxTargetLossRatio))
				measurementState.AddUnresponsiveTarget(meta.TargetProbeID)
				targetFailedThisCycle[measurement.ID] = true
				newUnresponsiveProbes++
			}
		}
	}

	// Step 4b: Detect unresponsive source probes (no results after 1 hour)
	// This catches probes that are still "Connected" per RIPE Atlas but stopped sending pings
	for _, measurement := range doubleZeroMeasurements {
		if meta, hasMeta := measurementState.GetMetadata(measurement.ID); hasMeta {
			// Skip measurements whose target failed in this cycle — their sources
			// will have stale LastResponseAt because the target isn't replying, not
			// because the sources are broken.
			if targetFailedThisCycle[measurement.ID] {
				continue
			}
			// Cloud mode has no target probe carrying that signal. A measurement that is
			// not exporting makes every source of it look dark, and step 4 reported it.
			if c.cloudMode && meta.LastExportAt < probeTimeout {
				continue
			}
			for _, source := range meta.Sources {
				if measurementState.IsProbeUnresponsive(source.ProbeID) {
					continue // Already marked
				}
				// Only check probes that have had enough time to respond
				// (measurement must have been started > 1 hour ago)
				if meta.clockStart() == 0 || meta.clockStart() >= probeTimeout {
					continue
				}
				// A source that has uploaded nothing at all is Step 4c's population,
				// which is observed and not rotated on purpose: per #4153 those drops
				// have recovered unaided, and rotating one is expensive because the
				// probe is a source in every measurement whose target sorts before it,
				// all of which would be stopped and recreated. Rotating here would also
				// zero LastResponseAt for the other sources in those measurements and
				// restart their clocks. An offline target leaves the source pool through
				// the never_exported branch in Step 4 instead. Cloud mode instead judges a source
				// that never delivers against the start of its measurement.
				neverStarted := source.LastResponseAt == 0
				pastGrace := meta.clockStart() < currentTime-int64(neverStartedRotationGrace.Seconds())
				if neverStarted && !(c.cloudMode && pastGrace) {
					continue
				}
				// Last response was > 1 hour ago
				if neverStarted || source.LastResponseAt < probeTimeout {
					message := "Marking source probe as unresponsive - no results after 1 hour"
					reason := "no_recent_responses"
					if neverStarted {
						message = "Marking source probe as unresponsive - no results since creation"
						reason = "never_responded"
					}
					c.log.Warn(message,
						slog.Int("measurement_id", measurement.ID),
						slog.Int("probe_id", source.ProbeID),
						slog.String("source_location", source.LocationCode),
						slog.String("target_location", meta.TargetLocation),
						slog.String("reason", reason),
						slog.Time("last_response_at", time.Unix(source.LastResponseAt, 0)))
					measurementState.AddUnresponsiveProbe(source.ProbeID)
					newUnresponsiveProbes++
				}
			}
		}
	}

	// Step 4c: Report sources that have produced no successful sample since their
	// measurement was created. Sources are rebuilt with a zero LastResponseAt every time
	// a measurement is created, so a zero past sourceSampleGracePeriod means this probe
	// has contributed nothing to it. A circuit is enlisted exactly once, so each such
	// source silently darks its circuit with no other trace.
	//
	// Observation only, and it names no cause: RIPE not dispatching the enlistment and a
	// path at total loss are indistinguishable here. Rotating the probe is not the answer
	// either way — the drops observed so far recovered unaided — and it is expensive,
	// because a metro's probe is a source for every measurement whose target sorts before
	// it. See #4153.
	silentByLocation, silentTotal, silentSample := sourcesWithoutSamples(
		doubleZeroMeasurements, measurementState,
		currentTime-int64(sourceSampleGracePeriod.Seconds()), maxSourcesWithoutSamplesLogged)

	// Reset first so a location that recovered goes absent instead of holding its last value.
	metrics.RipeatlasSourcesWithoutSamples.Reset()
	for location, count := range silentByLocation {
		metrics.RipeatlasSourcesWithoutSamples.WithLabelValues(location).Set(float64(count))
	}
	if silentTotal > 0 {
		c.log.Warn("Sources with no successful sample since their measurement started, their circuits are dark",
			slog.Int("sources", silentTotal),
			slog.Duration("grace_period", sourceSampleGracePeriod),
			slog.Any("by_source_location", silentByLocation),
			slog.Any("sample", silentSample))
	}

	// Save state if we detected any new unresponsive probes or marked a wait or a start.
	//
	// Not under --dry-run. The flag promises to log what would be created without
	// changing anything, and create-measurements builds the collector with a nil state,
	// so configureMeasurements loads the running daemon's own file from --state-dir.
	// Persisting here would let an operator inspecting intent blacklist probes and write
	// the windows EvaluateTargetLoss just zeroed back over the file the daemon shares.
	if newUnresponsiveProbes > 0 || stateChanged > 0 {
		if dryRun {
			c.log.Info("Would save unresponsive probe state (dry run), marks not persisted",
				slog.Int("new_unresponsive_probes", newUnresponsiveProbes),
				slog.Int("start_marks", stateChanged))
		} else if err := measurementState.Save(); err != nil {
			c.log.Warn("Failed to save measurement state after detecting unresponsive probes", slog.String("error", err.Error()))
		} else {
			c.log.Info("Saved unresponsive probe state",
				slog.Int("new_unresponsive_probes", newUnresponsiveProbes),
				slog.Int("start_marks", stateChanged))
		}

	}
	if newUnresponsiveProbes > 0 {
		// Regenerate wanted measurements now that new probes are marked unresponsive,
		// so the reconciliation below uses updated probe selections
		if c.cloudMode {
			locationMatches = c.selectCloudProbes(locationMatches, liveCloudProbes, measurementState)
		}
		wantedMeasurements = c.generateWantedMeasurements(locationMatches, probesPerLocation, measurementState)
	}

	// Step 5: Determine what to create and what to remove
	toCreate := []MeasurementSpec{}
	wantedTargets := make(map[string]bool)
	wantedByTarget := make(map[string]MeasurementSpec)

	// Build map of wanted measurements by target
	for _, wanted := range wantedMeasurements {
		wantedTargets[wanted.TargetLocationCode] = true
		wantedByTarget[wanted.TargetLocationCode] = wanted
	}

	// Check each wanted measurement
	for _, wanted := range wantedMeasurements {
		existing, exists := existingByTarget[wanted.TargetLocationCode]
		if !exists {
			// No existing measurement for this target, create it
			toCreate = append(toCreate, wanted)
		} else {
			// Check if existing measurement has the correct target and source probes
			meta, hasMeta := measurementState.GetMetadata(existing.ID)
			if !hasMeta {
				// No metadata, can't verify sources, recreate
				toCreate = append(toCreate, wanted)
				continue
			}

			// Check if target probe has changed. Cloud mode pings an address, so its
			// measurement identity is the target address, not a probe.
			targetProbeChanged := !c.cloudMode && meta.TargetProbeID != wanted.TargetProbe.ID
			if targetProbeChanged {
				c.log.Info("Measurement has outdated target probe, marking for recreation",
					slog.Int("measurement_id", existing.ID),
					slog.String("target", wanted.TargetLocationCode),
					slog.Int("existing_probe_id", meta.TargetProbeID),
					slog.Int("wanted_probe_id", wanted.TargetProbe.ID))
				toCreate = append(toCreate, wanted)
				continue
			}

			// Cloud mode pings the ping target of the node file, so a new address there
			// recreates the measurement. Exchange mode is keyed by the target probe ID, and a
			// new address on the same probe does not recreate it.
			if c.cloudMode && meta.TargetAddress != wanted.TargetAddress {
				c.log.Info("Measurement has outdated target address, marking for recreation",
					slog.Int("measurement_id", existing.ID),
					slog.String("target", wanted.TargetLocationCode),
					slog.String("existing_target_address", meta.TargetAddress),
					slog.String("wanted_target_address", wanted.TargetAddress))
				toCreate = append(toCreate, wanted)
				continue
			}

			// Compare source probes (both location and probe ID)
			existingSources := make(map[string]int)
			for _, source := range meta.Sources {
				existingSources[source.LocationCode] = source.ProbeID
			}

			wantedSources := make(map[string]int)
			for _, source := range wanted.SourceSpecs {
				wantedSources[source.LocationCode] = source.Probe.ID
			}

			// Check if source sets match (location codes and probe IDs)
			sourcesMatch := len(existingSources) == len(wantedSources)
			if sourcesMatch {
				for loc, wantedProbeID := range wantedSources {
					if existingProbeID, ok := existingSources[loc]; !ok || existingProbeID != wantedProbeID {
						sourcesMatch = false
						break
					}
				}
			}

			if !sourcesMatch {
				// Sources don't match, need to recreate measurement
				c.log.Info("Measurement has outdated source probes, marking for recreation",
					slog.Int("measurement_id", existing.ID),
					slog.String("target", wanted.TargetLocationCode),
					slog.Int("existing_sources", len(existingSources)),
					slog.Int("wanted_sources", len(wantedSources)))
				toCreate = append(toCreate, wanted)
			}
		}
	}

	// Remove measurements for targets we no longer want, measurements without metadata, or measurements with outdated target/source probes
	toRemove := []Measurement{}
	measurementsToRecreate := make(map[string]bool)

	// A wanted measurement being created while one already exists for its target is a
	// replacement, so the measurement it replaces has to be stopped.
	for _, wanted := range toCreate {
		if _, exists := existingByTarget[wanted.TargetLocationCode]; exists {
			measurementsToRecreate[wanted.TargetLocationCode] = true
		}
	}

	for _, measurement := range doubleZeroMeasurements {
		// Check if measurement has metadata
		_, hasMetadata := measurementState.GetMetadata(measurement.ID)
		if !hasMetadata {
			c.log.Info("Marking measurement for removal due to missing metadata",
				slog.Int("measurement_id", measurement.ID),
				slog.String("description", measurement.Description))
			toRemove = append(toRemove, measurement)
			continue
		}

		if targetLocation, ok := c.targetLocationFromDescription(measurement.Description); ok {
			if !wantedTargets[targetLocation] {
				toRemove = append(toRemove, measurement)
			} else if measurementsToRecreate[targetLocation] {
				// This measurement needs to be recreated due to outdated target or source probes
				toRemove = append(toRemove, measurement)
			}
		}
	}

	// Step 6: Log the changes
	c.log.Info("Measurement configuration summary",
		slog.Int("wanted", len(wantedMeasurements)),
		slog.Int("existing", len(doubleZeroMeasurements)),
		slog.Int("to_create", len(toCreate)),
		slog.Int("to_remove", len(toRemove)))

	// A recreation writes fresh metadata under a new measurement ID, so the loss window
	// would be lost. Snapshot it per target location before the removals so Step 8 can
	// carry it over. Step 5 recreates on any source-set change, not only a target
	// change, so without this one unrelated metro's probe flapping resets windows
	// fleet-wide and the loss check silently never fires in a churning deployment.
	windowsByTargetLocation := make(map[string]MeasurementMeta, len(toRemove))
	for _, measurement := range toRemove {
		if meta, hasMeta := measurementState.GetMetadata(measurement.ID); hasMeta {
			windowsByTargetLocation[meta.TargetLocation] = meta
		}
	}

	// Step 7: Remove unwanted measurements
	//
	// In cloud mode a removal waits for its last export. The ClickHouse exporter keeps no
	// buffer, so the results that a failed export leaves are lost when the measurement stops
	// and its metadata goes. The measurement keeps running and keeps its metadata, the next
	// cycle tries again, and its target gets no replacement in this cycle, so the target never
	// has two measurements.
	heldTargets := make(map[string]bool)
	if len(toRemove) > 0 {

		for _, measurement := range toRemove {
			if dryRun {
				c.log.Info("Would remove measurement (dry run)",
					slog.Int("measurement_id", measurement.ID),
					slog.String("description", measurement.Description))
			} else {
				// Export results before removing (only if exporter is available)
				if c.exporter != nil {
					if _, _, err := c.exportSingleMeasurementResults(ctx, measurement, measurementState); err != nil {
						if c.cloudMode {
							c.log.Warn("Keeping measurement until its results are exported, removal retries next cycle",
								slog.Int("measurement_id", measurement.ID),
								slog.String("description", measurement.Description),
								slog.String("error", err.Error()))
							if targetLocation, ok := c.targetLocationFromDescription(measurement.Description); ok {
								heldTargets[targetLocation] = true
							}
							continue
						}
						c.log.Warn("Failed to export measurement results before removal",
							slog.Int("measurement_id", measurement.ID),
							slog.String("error", err.Error()))
						// Continue with removal even if export fails
					}
				}

				c.log.Info("Removing measurement",
					slog.Int("measurement_id", measurement.ID),
					slog.String("description", measurement.Description))
				if err := c.client.StopMeasurement(ctx, measurement.ID); err != nil {
					c.log.Warn("Failed to stop measurement",
						slog.Int("measurement_id", measurement.ID),
						slog.String("error", err.Error()))
				}
				// Always remove metadata for measurements we're removing,
				// even if the API call fails (measurement might already be stopped)
				measurementState.RemoveMetadata(measurement.ID)
				metrics.RipeatlasTotalMeasurements.Dec()
				time.Sleep(CallDelay) // Rate limiting
			}
		}

		// Save updated state after removals
		if err := measurementState.Save(); err != nil {
			c.log.Warn("Failed to save measurement state after removals", slog.String("error", err.Error()))
		}
	}

	// Step 7b: Clean up orphaned metadata (measurements in state file but not in API)
	activeIDs := make(map[int]bool)
	for _, m := range doubleZeroMeasurements {
		activeIDs[m.ID] = true
	}

	orphanedIDs := []int{}
	for id := range measurementState.GetAllMetadata() {
		if !activeIDs[id] {
			orphanedIDs = append(orphanedIDs, id)
		}
	}

	if len(orphanedIDs) > 0 {
		c.log.Info("Cleaning up orphaned metadata entries",
			slog.Int("count", len(orphanedIDs)))
		for _, id := range orphanedIDs {
			if meta, hasMeta := measurementState.GetMetadata(id); hasMeta {
				ageSeconds := currentTime - meta.CreatedAt
				c.log.Info("Removing orphaned metadata",
					slog.Int("measurement_id", id),
					slog.String("target_location", meta.TargetLocation),
					slog.Int("target_probe_id", meta.TargetProbeID),
					slog.Time("created_at", time.Unix(meta.CreatedAt, 0)),
					slog.Int64("age_seconds", ageSeconds))
			} else {
				c.log.Info("Removing orphaned metadata (no metadata found)",
					slog.Int("measurement_id", id))
			}
			measurementState.RemoveMetadata(id)
		}
		if err := measurementState.Save(); err != nil {
			c.log.Warn("Failed to save state after orphan cleanup", slog.String("error", err.Error()))
		}
	}

	// Step 8: Create new measurements
	for _, spec := range toCreate {
		if heldTargets[spec.TargetLocationCode] {
			c.log.Info("Not creating measurement, the measurement it replaces is still running",
				slog.String("target_location", spec.TargetLocation))
			continue
		}
		if dryRun {
			c.log.Info("Would create measurement (dry run)",
				slog.String("target_location", spec.TargetLocation),
				slog.Int("target_probe", spec.TargetProbe.ID),
				slog.String("target_address", spec.TargetAddress),
				slog.Int("source_count", len(spec.SourceSpecs)))
		} else {
			// Use simplified description without source list
			var description string
			if c.cloudMode {
				if c.env != "" {
					description = fmt.Sprintf("%s[%s] to %s target %s",
						cloudDescriptionPrefix, c.env, spec.TargetLocationCode, spec.TargetAddress)
				} else {
					description = fmt.Sprintf("%sto %s target %s",
						cloudDescriptionPrefix, spec.TargetLocationCode, spec.TargetAddress)
				}
			} else if c.env != "" {
				description = fmt.Sprintf("DoubleZero [%s] to %s probe %d",
					c.env, spec.TargetLocationCode, spec.TargetProbe.ID)
			} else {
				description = fmt.Sprintf("DoubleZero to %s probe %d",
					spec.TargetLocationCode, spec.TargetProbe.ID)
			}

			// Build tags including environment if set
			var tags []string
			if c.env != "" {
				tags = append(tags, c.measurementTag())
			}
			if c.cloudMode {
				tags = append(tags, cloudMeasurementTag)
			} else {
				tags = append(tags, "doublezero")
			}

			// Exchange mode pings the target probe. Cloud mode pings the ping target of the node file.
			target := spec.TargetProbe.Address
			if c.cloudMode {
				target = spec.TargetAddress
			}

			var probes []MeasurementProbe
			for _, source := range spec.SourceSpecs {
				probes = append(probes, MeasurementProbe{
					Value:     source.Probe.ID,
					Type:      "probes",
					Requested: 1,
				})
			}

			measurementRequest := MeasurementRequest{
				Definitions: []MeasurementDefinition{
					{
						Type:           "ping",
						AF:             4,
						Interval:       int(samplingInterval.Seconds()),
						Packets:        1,
						PacketInterval: 1000, // Delay between packets; only matters when Packets > 1
						Target:         target,
						Description:    description,
						Tags:           tags,
					},
				},
				Probes: probes,
			}

			response, err := c.client.CreateMeasurement(ctx, measurementRequest)
			if err != nil {
				c.log.Warn("Failed to create measurement",
					slog.String("target_location", spec.TargetLocation),
					slog.Int("target_probe", spec.TargetProbe.ID),
					slog.Int("source_count", len(spec.SourceSpecs)),
					slog.String("error", err.Error()))
			} else {
				measurementID := response.Measurements[0]
				c.log.Info("Created measurement",
					slog.Int("measurement_id", measurementID),
					slog.String("description", description))

				sources := make([]SourceProbeMeta, len(spec.SourceSpecs))
				for i, source := range spec.SourceSpecs {
					sources[i] = SourceProbeMeta{
						LocationCode: source.LocationCode,
						ProbeID:      source.Probe.ID,
					}
				}

				meta := MeasurementMeta{
					TargetLocation: spec.TargetLocationCode,
					TargetProbeID:  spec.TargetProbe.ID,
					TargetAddress:  spec.TargetAddress,
					Sources:        sources,
					CreatedAt:      time.Now().Unix(),
				}

				// Only when the target probe is unchanged. A new target starts clean:
				// the old one's loss says nothing about it.
				if old, ok := windowsByTargetLocation[spec.TargetLocationCode]; ok &&
					old.TargetProbeID == spec.TargetProbe.ID {
					meta.TargetWindowStart = old.TargetWindowStart
					meta.TargetAttempts = old.TargetAttempts
					meta.TargetSuccesses = old.TargetSuccesses
					meta.TargetLossCursor = old.TargetLossCursor
				}

				measurementState.SetMetadata(measurementID, meta)
				if err := measurementState.Save(); err != nil {
					c.log.Warn("Failed to save measurement metadata", slog.String("error", err.Error()))
				} else {
					// Update metrics
					metrics.RipeatlasTotalMeasurements.Inc()
					metrics.RipeatlasProbesPerMeasurement.Set(float64(len(sources)))
				}
			}
			time.Sleep(CallDelay)
		}
	}

	// Step 9: Calculate and update expected daily credits metric
	// Use API-provided estimates when available
	totalProbeCount := 0
	expectedDailyResults := 0.0
	expectedDailyCredits := 0.0

	// Build maps for API-provided values
	measurementAPIData := make(map[int]Measurement)
	for _, m := range doubleZeroMeasurements {
		measurementAPIData[m.ID] = m
	}

	allMetadata := measurementState.GetAllMetadata()
	for id, meta := range allMetadata {
		probeCount := len(meta.Sources)
		totalProbeCount += probeCount

		// Use API-provided estimates if available
		if apiData, ok := measurementAPIData[id]; ok {
			if apiData.EstimatedResultsPerDay > 0 {
				expectedDailyResults += apiData.EstimatedResultsPerDay
			} else {
				// Fallback calculation if API doesn't provide estimate
				samplesPerDay := (24 * time.Hour) / samplingInterval
				expectedDailyResults += float64(probeCount) * float64(samplesPerDay)
			}

			if apiData.CreditsPerResult > 0 && apiData.EstimatedResultsPerDay > 0 {
				expectedDailyCredits += apiData.CreditsPerResult * apiData.EstimatedResultsPerDay
			} else {
				// Fallback: assume 2 credits per result
				samplesPerDay := (24 * time.Hour) / samplingInterval
				expectedDailyCredits += 2.0 * float64(probeCount) * float64(samplesPerDay)
			}
		} else {
			// No API data available, use fallback calculation
			samplesPerDay := (24 * time.Hour) / samplingInterval
			expectedDailyResults += float64(probeCount) * float64(samplesPerDay)
			expectedDailyCredits += 2.0 * float64(probeCount) * float64(samplesPerDay)
		}
	}

	metrics.RipeatlasExpectedDailyResults.Set(expectedDailyResults)
	metrics.RipeatlasExpectedDailyCredits.Set(expectedDailyCredits)

	c.log.Info("Updated expected daily metrics",
		slog.Float64("expected_daily_results", expectedDailyResults),
		slog.Float64("expected_daily_credits", expectedDailyCredits),
		slog.Int("total_probe_count", totalProbeCount),
		slog.Int("measurement_count", len(allMetadata)),
		slog.String("source", "api_estimates_with_fallback"))

	return nil
}

// preferExisting reports whether prev should stay the measurement of record for its
// target over m: one with metadata beats one without, then the higher, newer ID wins.
func preferExisting(prev, m Measurement, state *MeasurementState) bool {
	_, prevHasMeta := state.GetMetadata(prev.ID)
	_, mHasMeta := state.GetMetadata(m.ID)
	if prevHasMeta != mHasMeta {
		return prevHasMeta
	}
	return prev.ID > m.ID
}

// fetchFallbackProbesForUnresponsiveLocations returns a copy of locationMatches where
// locations whose every known probe is marked unresponsive as a target in
// measurementState carry non-anchor Connected probes fetched from the RIPE Atlas API
// in FallbackTargetProbes. NearbyProbes is left alone so source selection is unaffected.
//
// This finds a location a working target when its anchor probe stops responding while
// RIPE Atlas still reports it as "Connected" — a lag that means fetchProbesWithErrorHandling
// always sees the anchor and never triggers its own fallback.
func (c *Collector) fetchFallbackProbesForUnresponsiveLocations(ctx context.Context, locationMatches []LocationProbeMatch, measurementState *MeasurementState) []LocationProbeMatch {
	result := make([]LocationProbeMatch, len(locationMatches))
	copy(result, locationMatches)

	for i, match := range result {
		if len(match.NearbyProbes) == 0 {
			continue
		}
		hasUnmarked := false
		for _, probe := range filterSelectableTargets(match.NearbyProbes) {
			if !measurementState.IsTargetUnresponsive(probe.ID) {
				hasUnmarked = true
				break
			}
		}
		if hasUnmarked {
			continue
		}

		c.log.Info("All known probes unresponsive for location, fetching non-anchor fallback probes",
			slog.String("location", match.LocationCode))

		probes, err := c.client.GetProbesInRadius(ctx, match.Latitude, match.Longitude, int(collector.MaxDistanceKM), false)
		if err != nil {
			c.log.Warn("Failed to fetch non-anchor fallback probes for location",
				slog.String("location", match.LocationCode),
				slog.String("error", err.Error()))
			continue
		}

		fallbackProbes := filterValidProbes(c.log, probes)
		if len(fallbackProbes) > 0 {
			c.log.Info("Using non-anchor fallback probes for location",
				slog.String("location", match.LocationCode),
				slog.Int("count", len(fallbackProbes)))
			result[i].FallbackTargetProbes = fallbackProbes
		} else {
			c.log.Warn("No non-anchor fallback probes found for location",
				slog.String("location", match.LocationCode))
		}

		time.Sleep(CallDelay)
	}

	return result
}

func (c *Collector) generateWantedMeasurements(locationMatches []LocationProbeMatch, probesPerLocation int, measurementState *MeasurementState) []MeasurementSpec {
	var wantedMeasurements []MeasurementSpec

	// Target selection demotes the union of both lists, so neither count alone says how
	// many probes are ranked last.
	unresponsiveProbes := measurementState.GetUnresponsiveProbes()
	unresponsiveTargets := measurementState.GetUnresponsiveTargets()
	demoted := make(map[int]struct{}, len(unresponsiveProbes)+len(unresponsiveTargets))
	for _, probeID := range unresponsiveProbes {
		demoted[probeID] = struct{}{}
	}
	for _, probeID := range unresponsiveTargets {
		demoted[probeID] = struct{}{}
	}
	c.log.Info("Generating wanted measurements",
		slog.Int("unresponsive_probe_count", len(unresponsiveProbes)),
		slog.Int("unresponsive_target_count", len(unresponsiveTargets)),
		slog.Int("demoted_target_count", len(demoted)))

	// Sort locations alphabetically by location code to ensure deterministic ordering
	sortedLocations := make([]LocationProbeMatch, len(locationMatches))
	copy(sortedLocations, locationMatches)
	sort.Slice(sortedLocations, func(i, j int) bool {
		return sortedLocations[i].LocationCode < sortedLocations[j].LocationCode
	})

	// Create one measurement per target location
	// Each measurement will ping from all other locations' probes to this target
	for targetIdx, targetLocation := range sortedLocations {
		// Cloud mode pings a fixed address, so the target location needs no probe of its own.
		var targetProbe Probe
		var targetAddress string
		if c.cloudMode {
			node, ok := c.cloudNodes[targetLocation.LocationCode]
			if !ok || node.PingTarget == "" {
				c.log.Warn("No ping target for location, skipping measurement",
					slog.String("location", targetLocation.LocationCode))
				continue
			}
			targetAddress = node.PingTarget
		} else {
			if len(targetLocation.NearbyProbes) == 0 {
				continue
			}

			targetCandidates := targetLocation.NearbyProbes
			if len(targetLocation.FallbackTargetProbes) > 0 {
				targetCandidates = append(append([]Probe{}, targetCandidates...),
					targetLocation.FallbackTargetProbes...)
			}

			selectableTargets := filterSelectableTargets(targetCandidates)
			if len(selectableTargets) == 0 {
				c.log.Warn("No selectable target probes found for location",
					slog.String("location", targetLocation.LocationCode))
				continue
			}

			targetProbes := rankTargets(selectableTargets,
				targetLocation.Latitude, targetLocation.Longitude, measurementState)
			if len(targetProbes) == 0 {
				continue
			}
			targetProbe = targetProbes[0]
			if measurementState.IsTargetUnresponsive(targetProbe.ID) {
				c.log.Warn("Every target candidate for location is marked unresponsive, keeping the nearest",
					slog.String("location", targetLocation.LocationCode),
					slog.Int("target_probe_id", targetProbe.ID),
					slog.Int("candidate_count", len(selectableTargets)))
			}
		}

		// Collect source probes from all other locations
		// Since we're iterating in alphabetical order and only need to measure once between any pair,
		// we only include sources from locations that come after this target in the alphabet
		var sourceSpecs []SourceSpec
		for sourceIdx, sourceLocation := range sortedLocations {
			// Skip if this is the target location itself
			if sourceIdx == targetIdx {
				continue
			}

			// Only include sources that come after the target alphabetically
			// This ensures we only measure once between any pair
			if sourceIdx < targetIdx {
				continue
			}

			if len(sourceLocation.NearbyProbes) == 0 {
				continue
			}

			if c.cloudMode {
				// Selection already named the region's one probe, from its own list.
				sourceSpecs = append(sourceSpecs, SourceSpec{
					LocationCode: sourceLocation.LocationCode,
					Probe:        sourceLocation.NearbyProbes[0],
				})
				continue
			}

			responsiveSourceProbes := filterResponsiveProbes(sourceLocation.NearbyProbes, measurementState)
			if len(responsiveSourceProbes) == 0 {
				continue
			}

			sourceProbes := getNearestProbesSorted(responsiveSourceProbes,
				sourceLocation.Latitude, sourceLocation.Longitude, probesPerLocation)
			if len(sourceProbes) > 0 {
				sourceSpecs = append(sourceSpecs, SourceSpec{
					LocationCode: sourceLocation.LocationCode,
					Probe:        sourceProbes[0],
				})
			}
		}

		if len(sourceSpecs) > 0 {
			wantedMeasurements = append(wantedMeasurements, MeasurementSpec{
				TargetLocation:     targetLocation.LocationCode,
				TargetLocationCode: targetLocation.LocationCode,
				TargetProbe:        targetProbe,
				TargetAddress:      targetAddress,
				SourceSpecs:        sourceSpecs,
			})
		}
	}

	return wantedMeasurements
}

func (c *Collector) Run(ctx context.Context, dryRun bool, probesPerLocation int, stateDir string, samplingInterval, measurementInterval, exportInterval time.Duration) error {
	// Validate intervals
	if samplingInterval <= 0 {
		return fmt.Errorf("RIPE Atlas sampling interval must be positive, got %v", samplingInterval)
	}
	if measurementInterval <= 0 {
		return fmt.Errorf("RIPE Atlas measurement interval must be positive, got %v", measurementInterval)
	}
	if exportInterval <= 0 {
		return fmt.Errorf("RIPE Atlas export interval must be positive, got %v", exportInterval)
	}

	// Seeds the state both goroutines share. A load failure must hold off the cycles, not
	// kill the process, so it is logged rather than returned.
	if _, err := c.ensureMeasurementStateLoaded(stateDir); err != nil {
		c.log.Error("Failed to load measurement state at startup, measurement management and export are held off until it loads",
			slog.String("error", err.Error()))
	}
	if moved := c.measurementState.MigratedTargetMarks(); moved > 0 {
		c.log.Info("Reclassified target failures out of the unresponsive source list",
			slog.Int("moved_count", moved))
	}

	var wg sync.WaitGroup

	// Run measurement creation immediately on startup
	c.log.Info("Running initial RIPE Atlas measurement creation")
	managementStart := time.Now()
	if err := c.RunRipeAtlasMeasurementCreation(ctx, dryRun, probesPerLocation, stateDir, samplingInterval); err != nil {
		c.log.Error("Initial measurement creation failed", slog.String("error", err.Error()))
		metrics.RipeatlasMeasurementManagementFailuresTotal.Inc()
		// Continue running even if initial creation fails
	} else {
		managementDuration := time.Since(managementStart)
		metrics.RunDurationSeconds.WithLabelValues("ripeatlas", "manage_measurements").Observe(managementDuration.Seconds())
		c.log.Info("RIPE Atlas measurement management completed",
			slog.Duration("duration", managementDuration))
		metrics.RipeatlasMeasurementManagementRunsTotal.Inc()
	}

	// Measurement management
	wg.Add(1)
	go func() {
		defer wg.Done()
		// Create ticker with configurable interval
		ticker := time.NewTicker(measurementInterval)
		defer ticker.Stop()

		for {
			select {
			case <-ctx.Done():
				c.log.Info("Stopping RIPE Atlas measurement creation")
				return
			case <-ticker.C:
				managementStart := time.Now()
				if err := c.RunRipeAtlasMeasurementCreation(ctx, dryRun, probesPerLocation, stateDir, samplingInterval); err != nil {
					c.log.Error("Operation failed: create_ripeatlas_measurements", slog.String("error", err.Error()))
					metrics.RipeatlasMeasurementManagementFailuresTotal.Inc()
				} else {
					managementDuration := time.Since(managementStart)
					metrics.RunDurationSeconds.WithLabelValues("ripeatlas", "manage_measurements").Observe(managementDuration.Seconds())
					c.log.Info("RIPE Atlas measurement management completed",
						slog.Duration("duration", managementDuration))
					metrics.RipeatlasMeasurementManagementRunsTotal.Inc()
				}
			}
		}
	}()

	// Data export
	wg.Add(1)
	go func() {
		defer wg.Done()
		c.log.Info("Starting RIPE Atlas export")
		// Create ticker with configurable interval
		ticker := time.NewTicker(exportInterval)
		defer ticker.Stop()

		for {
			select {
			case <-ctx.Done():
				c.log.Info("Stopping RIPE Atlas export")
				return
			case <-ticker.C:
				exportStart := time.Now()
				if err := c.ExportMeasurementResults(ctx, stateDir); err != nil {
					c.log.Warn("Failed to export RIPE Atlas measurements", slog.String("error", err.Error()))
					metrics.CollectionFailuresTotal.WithLabelValues("ripeatlas").Inc()
				} else {
					exportDuration := time.Since(exportStart)
					metrics.RunDurationSeconds.WithLabelValues("ripeatlas", "export").Observe(exportDuration.Seconds())
					c.log.Info("RIPE Atlas export completed",
						slog.Duration("duration", exportDuration))
					metrics.CollectionRunsTotal.WithLabelValues("ripeatlas").Inc()
				}

				if balance, err := c.client.GetCreditBalance(ctx); err != nil {
					c.log.Warn("Failed to get RIPE Atlas credit balance", slog.String("error", err.Error()))
				} else {
					metrics.RipeatlasCreditBalance.Set(balance)
				}
			}
		}
	}()

	// Wait for context cancellation
	<-ctx.Done()
	c.log.Info("RIPE Atlas collector shutting down")

	// Wait for all goroutines to complete
	wg.Wait()

	return nil
}
