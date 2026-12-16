package ripeatlas

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"log/slog"
	"net/http"
	"os"
	"strconv"
	"strings"
	"time"

	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/collector"
)

const CallDelay = 100 * time.Millisecond

type Client struct {
	BaseURL    string
	APIKey     string
	HTTPClient collector.HTTPClient
	log        *slog.Logger
}

type Probe struct {
	ID        int     `json:"id"`
	Address   string  `json:"address_v4"`
	AddressV6 string  `json:"address_v6"`
	ASN       int     `json:"asn_v4"`
	Latitude  float64 `json:"latitude"`
	Longitude float64 `json:"longitude"`
	Prefix    string  `json:"prefix_v4"`
	Status    struct {
		ID    int    `json:"id"`
		Name  string `json:"name"`
		Since string `json:"since"`
	} `json:"status"`
	Tags []struct {
		Name string `json:"name"`
		Slug string `json:"slug"`
	} `json:"tags"`
	Type     string `json:"type"`
	Geometry struct {
		Type        string    `json:"type"`
		Coordinates []float64 `json:"coordinates"`
	} `json:"geometry"`
}

// tagIPv4DoesntWork is RIPE's system tag for a probe that cannot measure over IPv4.
// The collector only ever measures IPv4, so a tagged probe is unusable everywhere.
//
// The mirror tag system-ipv4-works is deliberately not required: RIPE leaves working
// probes untagged, so only the explicit negative is a safe exclusion.
const tagIPv4DoesntWork = "system-ipv4-doesnt-work"

// hasTag reports whether the probe carries the given RIPE tag slug.
func (p Probe) hasTag(slug string) bool {
	for _, tag := range p.Tags {
		if tag.Slug == slug {
			return true
		}
	}
	return false
}

// GetCoordinates implements the collector.CoordinatesGetter interface
func (p Probe) GetCoordinates() (latitude, longitude float64) {
	return p.Latitude, p.Longitude
}

type ProbesResponse struct {
	Count    int     `json:"count"`
	Next     string  `json:"next"`
	Previous string  `json:"previous"`
	Results  []Probe `json:"results"`
}

type MeasurementDefinition struct {
	Type           string   `json:"type"`
	AF             int      `json:"af"`
	Interval       int      `json:"interval"`
	Packets        int      `json:"packets"`
	PacketInterval int      `json:"packet_interval"`
	Target         string   `json:"target"`
	Description    string   `json:"description"`
	Tags           []string `json:"tags,omitempty"`
}

type MeasurementProbe struct {
	Value     int    `json:"value"`
	Type      string `json:"type"`
	Requested int    `json:"requested"`
}

type MeasurementRequest struct {
	Definitions []MeasurementDefinition `json:"definitions"`
	Probes      []MeasurementProbe      `json:"probes"`
}

type MeasurementResponse struct {
	Measurements []int `json:"measurements"`
}

type MeasurementListResponse struct {
	Count    int           `json:"count"`
	Next     string        `json:"next"`
	Previous string        `json:"previous"`
	Results  []Measurement `json:"results"`
}

type Measurement struct {
	ID          int    `json:"id"`
	Description string `json:"description"`
	Status      struct {
		Name string `json:"name"`
		ID   int    `json:"id"`
	} `json:"status"`
	Type                   string   `json:"type"`
	Target                 string   `json:"target"`
	Tags                   []string `json:"tags,omitempty"`
	CreditsPerResult       float64  `json:"credits_per_result"`
	EstimatedResultsPerDay float64  `json:"estimated_results_per_day"`
}

// liveMeasurementStatuses is the status filter for listing measurements: the ones RIPE
// has not stopped, including those it has accepted but not yet started.
const liveMeasurementStatuses = "Specified,Scheduled,Ongoing"

// measurementNotStarted reports whether RIPE has accepted a measurement but not yet
// started it, so it cannot have produced results.
func measurementNotStarted(m Measurement) bool {
	return m.Status.Name == "Specified" || m.Status.Name == "Scheduled"
}

type ClientConfig struct {
	BaseURL    string
	APIKey     string
	HTTPClient collector.HTTPClient
}

func NewClient(logger *slog.Logger) *Client {
	return &Client{
		BaseURL: "https://atlas.ripe.net/api/v2",
		APIKey:  os.Getenv("RIPE_ATLAS_API_KEY"),
		HTTPClient: &http.Client{
			Timeout: 30 * time.Second,
		},
		log: logger,
	}
}

func (c *Client) setCommonHeaders(req *http.Request, contentType string) {
	if c.APIKey != "" {
		req.Header.Set("Authorization", fmt.Sprintf("Key %s", c.APIKey))
	}
	req.Header.Set("User-Agent", "DoubleZero-Collector/1.0")
	if contentType != "" {
		req.Header.Set("Content-Type", contentType)
	}
}

func (c *Client) fetchProbesWithErrorHandling(ctx context.Context, lat, lng float64, entityName string) ([]Probe, error) {
	probes, err := c.GetProbesInRadius(ctx, lat, lng, int(collector.MaxDistanceKM), true)
	if err != nil {
		c.log.Warn("Failed to get anchor probes for location",
			slog.String("entity_name", entityName),
			slog.Float64("latitude", lat),
			slog.Float64("longitude", lng),
			slog.String("error", err.Error()))
		return []Probe{}, nil
	}

	valid := filterValidProbes(c.log, probes)

	// Fall back to any Connected probe in radius when no anchors are available.
	// A single-anchor location otherwise goes dark the moment that anchor becomes unresponsive.
	if len(valid) == 0 {
		c.log.Warn("No anchor probes found, falling back to non-anchor Connected probes",
			slog.String("entity_name", entityName),
			slog.Float64("latitude", lat),
			slog.Float64("longitude", lng))
		probes, err = c.GetProbesInRadius(ctx, lat, lng, int(collector.MaxDistanceKM), false)
		if err != nil {
			c.log.Warn("Failed to get fallback probes for location",
				slog.String("entity_name", entityName),
				slog.String("error", err.Error()))
			return []Probe{}, nil
		}
		valid = filterValidProbes(c.log, probes)
	}

	return valid, nil
}

func (c *Client) makeRequest(ctx context.Context, endpoint string) (*http.Response, error) {
	url := c.BaseURL + endpoint

	req, err := http.NewRequestWithContext(ctx, "GET", url, nil)
	if err != nil {
		return nil, fmt.Errorf("failed to create request: %w", err)
	}

	c.setCommonHeaders(req, "")

	resp, err := c.HTTPClient.Do(req)
	if err != nil {
		return nil, fmt.Errorf("failed to make request: %w", err)
	}

	if resp.StatusCode != http.StatusOK {
		resp.Body.Close()
		return nil, fmt.Errorf("API request failed with status: %d", resp.StatusCode)
	}

	return resp, nil
}

func (c *Client) GetProbesInRadius(ctx context.Context, latitude, longitude float64, radiusKm int, anchorsOnly bool) ([]Probe, error) {
	radiusParam := fmt.Sprintf("%.6f,%.6f:%d", latitude, longitude, radiusKm)
	endpoint := "/probes/?radius=" + radiusParam + "&status_name=Connected"
	if anchorsOnly {
		endpoint += "&is_anchor=true"
	}

	allProbes := []Probe{}

	for {
		resp, err := c.makeRequest(ctx, endpoint)
		if err != nil {
			return nil, err
		}

		defer resp.Body.Close()

		var response ProbesResponse
		decoder := json.NewDecoder(resp.Body)
		if err := decoder.Decode(&response); err != nil {
			return nil, fmt.Errorf("failed to decode response: %w", err)
		}

		// Process geometry coordinates for this batch
		for i := range response.Results {
			if len(response.Results[i].Geometry.Coordinates) >= 2 {
				response.Results[i].Longitude = response.Results[i].Geometry.Coordinates[0]
				response.Results[i].Latitude = response.Results[i].Geometry.Coordinates[1]
			}
		}

		allProbes = append(allProbes, response.Results...)

		// Check if there's a next page
		if response.Next == "" {
			break
		}

		// Update endpoint for next page
		endpoint = response.Next
		if len(endpoint) > len(c.BaseURL) {
			endpoint = endpoint[len(c.BaseURL):]
		}
	}

	return allProbes, nil
}

// GetConnectedProbeIDs returns which of the given probe IDs RIPE Atlas currently reports as
// Connected, which is status 1, and able to measure over IPv4. The call carries no measurement credits.
func (c *Client) GetConnectedProbeIDs(ctx context.Context, probeIDs []int) (map[int]bool, error) {
	connected := make(map[int]bool, len(probeIDs))
	if len(probeIDs) == 0 {
		return connected, nil
	}

	ids := make([]string, len(probeIDs))
	for i, probeID := range probeIDs {
		ids[i] = strconv.Itoa(probeID)
	}
	endpoint := "/probes/?status=1&id__in=" + strings.Join(ids, ",")

	for {
		resp, err := c.makeRequest(ctx, endpoint)
		if err != nil {
			return nil, fmt.Errorf("failed to get probe status: %w", err)
		}

		var response ProbesResponse
		err = json.NewDecoder(resp.Body).Decode(&response)
		resp.Body.Close()
		if err != nil {
			return nil, fmt.Errorf("failed to decode probes response: %w", err)
		}

		for _, probe := range response.Results {
			if probe.hasTag(tagIPv4DoesntWork) {
				c.log.Info("Excluding RIPE probe that cannot perform IPv4 measurements",
					slog.Int("probe_id", probe.ID),
					slog.String("tag", tagIPv4DoesntWork))
				continue
			}
			connected[probe.ID] = true
		}

		if response.Next == "" {
			break
		}
		endpoint = strings.TrimPrefix(response.Next, c.BaseURL)
	}

	return connected, nil
}

func (c *Client) GetProbesForLocations(ctx context.Context, locations []LocationProbeMatch) ([]LocationProbeMatch, error) {
	var locationMatches []LocationProbeMatch

	for _, location := range locations {
		if location.Latitude == 0 && location.Longitude == 0 {
			locationMatches = append(locationMatches, LocationProbeMatch{
				LocationMatch: location.LocationMatch,
				NearbyProbes:  []Probe{},
				ProbeCount:    0,
			})
			continue
		}

		nearbyProbes, err := c.fetchProbesWithErrorHandling(ctx, location.Latitude, location.Longitude, location.LocationCode)
		if err != nil {
			return nil, err
		}

		locationMatches = append(locationMatches, LocationProbeMatch{
			LocationMatch: location.LocationMatch,
			NearbyProbes:  nearbyProbes,
			ProbeCount:    len(nearbyProbes),
		})

		time.Sleep(CallDelay)
	}

	return locationMatches, nil
}

func (c *Client) CreateMeasurement(ctx context.Context, request MeasurementRequest) (*MeasurementResponse, error) {
	requestJSON, err := json.Marshal(request)
	if err != nil {
		return nil, fmt.Errorf("failed to marshal measurement request: %w", err)
	}

	url := c.BaseURL + "/measurements/"
	req, err := http.NewRequestWithContext(ctx, "POST", url, bytes.NewBuffer(requestJSON))
	if err != nil {
		return nil, fmt.Errorf("failed to create HTTP request: %w", err)
	}

	c.setCommonHeaders(req, "application/json")

	resp, err := c.HTTPClient.Do(req)
	if err != nil {
		return nil, fmt.Errorf("failed to execute HTTP request: %w", err)
	}
	defer resp.Body.Close()

	responseBytes, err := io.ReadAll(resp.Body)
	if err != nil {
		return nil, fmt.Errorf("failed to read response body: %w", err)
	}

	if resp.StatusCode != http.StatusCreated {
		return nil, fmt.Errorf("measurement creation failed with status %d: %s", resp.StatusCode, string(responseBytes))
	}

	var measurementResponse MeasurementResponse
	if err := json.Unmarshal(responseBytes, &measurementResponse); err != nil {
		return nil, fmt.Errorf("failed to unmarshal measurement response: %w", err)
	}

	return &measurementResponse, nil
}

func (c *Client) GetAllMeasurements(ctx context.Context, tag string) ([]Measurement, error) {
	if tag == "" {
		return nil, fmt.Errorf("tag parameter is required")
	}

	allMeasurements := []Measurement{}
	// Every status a live measurement can be in: 0=Specified, 1=Scheduled, 2=Ongoing.
	// A new measurement stays Specified until RIPE schedules it, which has taken over
	// two hours. Leaving Specified out made each new measurement invisible for that long:
	// reconciliation saw its target as missing and its metadata as orphaned, and created
	// another every cycle while none of them was stopped.
	endpoint := fmt.Sprintf("/measurements/my/?status=%s&tags=%s", liveMeasurementStatuses, tag)

	for {
		resp, err := c.makeRequest(ctx, endpoint)
		if err != nil {
			return nil, fmt.Errorf("failed to get measurements (endpoint: %s): %w", endpoint, err)
		}
		defer resp.Body.Close()

		var response MeasurementListResponse
		decoder := json.NewDecoder(resp.Body)
		if err := decoder.Decode(&response); err != nil {
			return nil, fmt.Errorf("failed to decode measurements response: %w", err)
		}

		allMeasurements = append(allMeasurements, response.Results...)

		if response.Next == "" {
			break
		}

		endpoint = response.Next
		if len(endpoint) > len(c.BaseURL) {
			endpoint = endpoint[len(c.BaseURL):]
		}
	}

	return allMeasurements, nil
}

// GetMeasurementResultsIncremental returns results strictly newer than startTimestamp,
// which is the newest timestamp the caller has already consumed.
//
// RIPE's ?start= filter is inclusive, so we ask for the following second. Passing the
// caller's timestamp verbatim returns the boundary result on every poll, and re-exporting
// it appends a duplicate sample each cycle, which makes the recorded sample count outrun
// the declared sampling interval.
//
// The cost is a one-second blind spot: a probe stamping that same second but uploading
// after the caller's last poll is skipped rather than deduplicated.
func (c *Client) GetMeasurementResultsIncremental(ctx context.Context, measurementID int, startTimestamp int64) ([]any, error) {
	endpoint := fmt.Sprintf("/measurements/%d/results/", measurementID)

	if startTimestamp > 0 {
		endpoint = fmt.Sprintf("%s?start=%d", endpoint, startTimestamp+1)
	}

	resp, err := c.makeRequest(ctx, endpoint)
	if err != nil {
		return nil, fmt.Errorf("failed to get measurement results: %w", err)
	}
	defer resp.Body.Close()

	var results []any
	decoder := json.NewDecoder(resp.Body)
	if err := decoder.Decode(&results); err != nil {
		return nil, fmt.Errorf("failed to decode measurement results: %w", err)
	}

	return results, nil
}

func (c *Client) StopMeasurement(ctx context.Context, measurementID int) error {
	endpoint := fmt.Sprintf("/measurements/%d", measurementID)
	url := c.BaseURL + endpoint

	req, err := http.NewRequestWithContext(ctx, "DELETE", url, nil)
	if err != nil {
		return fmt.Errorf("failed to create delete request: %w", err)
	}

	c.setCommonHeaders(req, "")

	resp, err := c.HTTPClient.Do(req)
	if err != nil {
		return fmt.Errorf("failed to delete measurement: %w", err)
	}
	defer resp.Body.Close()

	var responseBody []byte
	if resp.Body != nil {
		responseBody, _ = io.ReadAll(resp.Body)
	}

	if resp.StatusCode != http.StatusNoContent && resp.StatusCode != http.StatusOK && resp.StatusCode != http.StatusAccepted {
		return fmt.Errorf("failed to stop measurement %d: status %d, response: %s", measurementID, resp.StatusCode, string(responseBody))
	}

	c.log.Debug("Successfully stopped measurement",
		slog.Int("measurement_id", measurementID),
		slog.Int("status_code", resp.StatusCode))
	return nil
}

func (c *Client) GetCreditBalance(ctx context.Context) (float64, error) {
	endpoint := "/credits/"
	resp, err := c.makeRequest(ctx, endpoint)
	if err != nil {
		return 0, fmt.Errorf("failed to get credit balance: %w", err)
	}
	defer resp.Body.Close()

	var response struct {
		CurrentBalance float64 `json:"current_balance"`
	}
	decoder := json.NewDecoder(resp.Body)
	if err := decoder.Decode(&response); err != nil {
		return 0, fmt.Errorf("failed to decode credit balance response: %w", err)
	}

	return response.CurrentBalance, nil
}
