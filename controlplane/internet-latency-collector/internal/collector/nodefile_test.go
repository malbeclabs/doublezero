package collector

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/stretchr/testify/require"
)

const validNodeFile = `[
  {"Name": "AWS us-east-1", "Code": "us-east-1", "Cloud": "aws", "Latitude": 39.0438, "Longitude": -77.4874, "AtlasProbeIDs": [1003385], "PingTarget": "34.192.0.54"},
  {"Name": "AWS eu-central-1", "Code": "eu-central-1", "Cloud": "aws", "Latitude": 50.1109, "Longitude": 8.6821, "AtlasProbeIDs": [1000566, 1000567], "PingTarget": "3.64.0.0"}
]`

func TestInternetLatency_NodeFile_LoadNodesFromJSON(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	testFile := filepath.Join(t.TempDir(), "nodes.json")
	require.NoError(t, os.WriteFile(testFile, []byte(validNodeFile), 0644))

	nodes, err := LoadNodesFromJSON(log, testFile)
	require.NoError(t, err, "LoadNodesFromJSON() failed")

	require.Len(t, nodes, 2)

	require.Equal(t, "AWS us-east-1", nodes[0].Name)
	require.Equal(t, "us-east-1", nodes[0].Code)
	require.Equal(t, "aws", nodes[0].Cloud)
	require.InDelta(t, 39.0438, nodes[0].Latitude, 0.0001)
	require.InDelta(t, -77.4874, nodes[0].Longitude, 0.0001)
	require.Equal(t, []int{1003385}, nodes[0].AtlasProbeIDs)
	require.Equal(t, "34.192.0.54", nodes[0].PingTarget)

	require.Equal(t, "eu-central-1", nodes[1].Code)
	require.Equal(t, []int{1000566, 1000567}, nodes[1].AtlasProbeIDs)
	require.Equal(t, "3.64.0.0", nodes[1].PingTarget)
}

func TestInternetLatency_NodeFile_LoadNodesFromJSON_Invalid(t *testing.T) {
	t.Parallel()

	tests := []struct {
		name        string
		jsonContent string
		wantReason  string
	}{
		{
			name:        "Empty array",
			jsonContent: `[]`,
			wantReason:  "node file contains empty array",
		},
		{
			name:        "Missing code",
			jsonContent: `[{"Cloud": "aws", "Latitude": 1.0, "Longitude": 2.0, "AtlasProbeIDs": [1], "PingTarget": "1.2.3.4"}]`,
			wantReason:  "missing code",
		},
		{
			name:        "Missing cloud",
			jsonContent: `[{"Code": "us-east-1", "Latitude": 1.0, "Longitude": 2.0, "AtlasProbeIDs": [1], "PingTarget": "1.2.3.4"}]`,
			wantReason:  "missing cloud",
		},
		{
			name:        "Zero coordinates",
			jsonContent: `[{"Code": "us-east-1", "Cloud": "aws", "Latitude": 0.0, "Longitude": 0.0, "AtlasProbeIDs": [1], "PingTarget": "1.2.3.4"}]`,
			wantReason:  "invalid coordinates",
		},
		{
			name:        "No probe ids",
			jsonContent: `[{"Code": "us-east-1", "Cloud": "aws", "Latitude": 1.0, "Longitude": 2.0, "AtlasProbeIDs": [], "PingTarget": "1.2.3.4"}]`,
			wantReason:  "no atlas probe ids",
		},
		{
			name:        "Ping target not an address",
			jsonContent: `[{"Code": "us-east-1", "Cloud": "aws", "Latitude": 1.0, "Longitude": 2.0, "AtlasProbeIDs": [1], "PingTarget": "not-an-address"}]`,
			wantReason:  "ping target is not an IPv4 address",
		},
		{
			name:        "Ping target is IPv6",
			jsonContent: `[{"Code": "us-east-1", "Cloud": "aws", "Latitude": 1.0, "Longitude": 2.0, "AtlasProbeIDs": [1], "PingTarget": "2001:db8::1"}]`,
			wantReason:  "ping target is not an IPv4 address",
		},
		{
			name:        "Ping target is not routable",
			jsonContent: `[{"Code": "us-east-1", "Cloud": "aws", "Latitude": 1.0, "Longitude": 2.0, "AtlasProbeIDs": [1], "PingTarget": "10.0.0.1"}]`,
			wantReason:  "ping target is not a routable address",
		},
		{
			name:        "Ping target is unspecified",
			jsonContent: `[{"Code": "us-east-1", "Cloud": "aws", "Latitude": 1.0, "Longitude": 2.0, "AtlasProbeIDs": [1], "PingTarget": "0.0.0.0"}]`,
			wantReason:  "ping target is not a routable address",
		},
		{
			name:        "Ping target is carrier-grade NAT",
			jsonContent: `[{"Code": "us-east-1", "Cloud": "aws", "Latitude": 1.0, "Longitude": 2.0, "AtlasProbeIDs": [1], "PingTarget": "100.64.0.1"}]`,
			wantReason:  "ping target is not a routable address",
		},
		{
			name: "Duplicate code",
			jsonContent: `[
  {"Code": "us-east-1", "Cloud": "aws", "Latitude": 1.0, "Longitude": 2.0, "AtlasProbeIDs": [1], "PingTarget": "1.2.3.4"},
  {"Code": "us-east-1", "Cloud": "aws", "Latitude": 3.0, "Longitude": 4.0, "AtlasProbeIDs": [2], "PingTarget": "5.6.7.8"}
]`,
			wantReason: "duplicate code",
		},
		{
			name: "One probe listed under two codes",
			jsonContent: `[
  {"Code": "us-east-1", "Cloud": "aws", "Latitude": 1.0, "Longitude": 2.0, "AtlasProbeIDs": [1, 2], "PingTarget": "1.2.3.4"},
  {"Code": "us-east-2", "Cloud": "aws", "Latitude": 3.0, "Longitude": 4.0, "AtlasProbeIDs": [3, 2], "PingTarget": "5.6.7.8"}
]`,
			wantReason: "atlas probe id listed under more than one code",
		},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()

			log := logger.With("test", t.Name())

			testFile := filepath.Join(t.TempDir(), "nodes.json")
			require.NoError(t, os.WriteFile(testFile, []byte(tt.jsonContent), 0644))

			_, err := LoadNodesFromJSON(log, testFile)
			require.Error(t, err, "expected an error but got none")

			var collectorErr *CollectorError
			require.True(t, isCollectorErrorLocation(err, &collectorErr),
				"error should be CollectorError, got %T", err)
			require.Equal(t, "node_file_validation", collectorErr.Operation)
			require.Equal(t, tt.wantReason, collectorErr.GetContext("reason"))
			require.ErrorContains(t, err, tt.wantReason, "the error text must give the reason")
		})
	}
}

// A region may list the same probe twice. That is not a probe shared by two regions.
func TestInternetLatency_NodeFile_RepeatedProbeInOneRegion(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	content := `[{"Code": "us-east-1", "Cloud": "aws", "Latitude": 1.0, "Longitude": 2.0, "AtlasProbeIDs": [1, 1], "PingTarget": "1.2.3.4"}]`
	testFile := filepath.Join(t.TempDir(), "nodes.json")
	require.NoError(t, os.WriteFile(testFile, []byte(content), 0644))

	_, err := LoadNodesFromJSON(log, testFile)
	require.NoError(t, err)
}

func TestInternetLatency_NodeFile_SharedProbeNamesBothCodes(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	content := `[
  {"Code": "us-east-1", "Cloud": "aws", "Latitude": 1.0, "Longitude": 2.0, "AtlasProbeIDs": [7], "PingTarget": "1.2.3.4"},
  {"Code": "us-east-2", "Cloud": "aws", "Latitude": 3.0, "Longitude": 4.0, "AtlasProbeIDs": [7], "PingTarget": "5.6.7.8"}
]`
	testFile := filepath.Join(t.TempDir(), "nodes.json")
	require.NoError(t, os.WriteFile(testFile, []byte(content), 0644))

	_, err := LoadNodesFromJSON(log, testFile)
	require.Error(t, err)
	require.ErrorContains(t, err, `entry 1 (code "us-east-2")`)
	require.ErrorContains(t, err, `probe 7 is also listed under "us-east-1"`)

	var collectorErr *CollectorError
	require.True(t, isCollectorErrorLocation(err, &collectorErr), "error should be CollectorError, got %T", err)
	require.Equal(t, 7, collectorErr.GetContext("probe_id"))
	require.Equal(t, "us-east-1", collectorErr.GetContext("other_code"))
}

// The error text is what an operator sees in the log, so it must name the entry that failed, its
// code and the reason, and not only say that the file is invalid.
func TestInternetLatency_NodeFile_ErrorNamesTheEntry(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	content := `[
  {"Code": "us-east-1", "Cloud": "aws", "Latitude": 1.0, "Longitude": 2.0, "AtlasProbeIDs": [1], "PingTarget": "1.2.3.4"},
  {"Code": "eu-west-2", "Cloud": "aws", "Latitude": 3.0, "Longitude": 4.0, "AtlasProbeIDs": [2], "PingTarget": "10.0.0.1"}
]`
	testFile := filepath.Join(t.TempDir(), "nodes.json")
	require.NoError(t, os.WriteFile(testFile, []byte(content), 0644))

	_, err := LoadNodesFromJSON(log, testFile)
	require.Error(t, err)
	require.ErrorContains(t, err, "entry 1")
	require.ErrorContains(t, err, `code "eu-west-2"`)
	require.ErrorContains(t, err, "ping target is not a routable address")
	require.ErrorContains(t, err, `"10.0.0.1"`)

	var collectorErr *CollectorError
	require.True(t, isCollectorErrorLocation(err, &collectorErr), "error should be CollectorError, got %T", err)
	require.Equal(t, 1, collectorErr.GetContext("index"))
	require.Equal(t, "eu-west-2", collectorErr.GetContext("code"))
	require.Equal(t, "10.0.0.1", collectorErr.GetContext("ping_target"))
}

func TestInternetLatency_NodeFile_LoadNodesFromJSON_InvalidJSON(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	testFile := filepath.Join(t.TempDir(), "nodes.json")
	require.NoError(t, os.WriteFile(testFile, []byte(`{"Code": "us-east-1"}`), 0644))

	_, err := LoadNodesFromJSON(log, testFile)
	require.Error(t, err)
	require.ErrorContains(t, err, "invalid JSON format")
}

func TestInternetLatency_NodeFile_LoadNodesFromJSON_NonexistentFile(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	_, err := LoadNodesFromJSON(log, "nonexistent_nodes.json")
	require.Error(t, err)
	require.ErrorContains(t, err, "no such file or directory")
}

// The node file had snake_case keys before it took the location file format. A file in the old
// format must fail to load and must not start cloud mode with empty fields.
func TestInternetLatency_NodeFile_LoadNodesFromJSON_RejectsTheOldKeys(t *testing.T) {
	t.Parallel()

	log := logger.With("test", t.Name())

	oldFormat := `[{"code": "us-east-1", "cloud": "aws", "lat": 39.0438, "lng": -77.4874, "atlas_probe_ids": [1003385], "ping_target": "34.192.0.54"}]`
	testFile := filepath.Join(t.TempDir(), "nodes.json")
	require.NoError(t, os.WriteFile(testFile, []byte(oldFormat), 0644))

	_, err := LoadNodesFromJSON(log, testFile)
	require.Error(t, err)

	var collectorErr *CollectorError
	require.True(t, isCollectorErrorLocation(err, &collectorErr), "error should be CollectorError, got %T", err)
	require.Equal(t, "invalid coordinates", collectorErr.GetContext("reason"))
}
