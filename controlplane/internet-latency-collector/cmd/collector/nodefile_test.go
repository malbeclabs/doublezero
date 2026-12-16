package main

import (
	"context"
	"log/slog"
	"os"
	"path/filepath"
	"slices"
	"testing"

	"github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/awsreach"
	collector "github.com/malbeclabs/doublezero/controlplane/internet-latency-collector/internal/collector"
	"github.com/spf13/cobra"
	"github.com/stretchr/testify/require"
)

// testNodeFile holds three regions in the node file format. The deployment keeps the real node
// file, so the tests do not read it.
const testNodeFile = "testdata/nodes-aws.json"

func TestInternetLatency_NodeFile_WriteMatchesTheFileFormat(t *testing.T) {
	t.Parallel()

	fixture, err := os.ReadFile(testNodeFile)
	require.NoError(t, err)

	nodes, err := collector.LoadNodesFromJSON(slog.New(slog.DiscardHandler), testNodeFile)
	require.NoError(t, err)
	require.Len(t, nodes, 3)

	path := filepath.Join(t.TempDir(), "nodes.json")
	slices.Reverse(nodes)
	require.NoError(t, writeNodeFile(path, nodes))

	written, err := os.ReadFile(path)
	require.NoError(t, err)
	require.Equal(t, string(fixture), string(written),
		"generate must rewrite an unchanged node file byte for byte")
}

func TestInternetLatency_NodeFile_NodeFileFlagIsRequired(t *testing.T) {
	t.Parallel()

	flag := nodefileCmd.PersistentFlags().Lookup("node-file")
	require.NotNil(t, flag)
	require.Empty(t, flag.DefValue, "the repository has no node file to use as a default")
	require.Equal(t, []string{"true"}, flag.Annotations[cobra.BashCompOneRequiredFlag],
		"generate and verify must not start without --node-file")
}

func TestInternetLatency_NodeFile_ChooseNodeTargetSkipPing(t *testing.T) {
	previous := nodeFileSkipPing
	nodeFileSkipPing = true
	defer func() { nodeFileSkipPing = previous }()

	chosen, err := chooseNodeTarget(t.Context(), []string{"1.1.1.1", "2.2.2.2"}, "2.2.2.2")
	require.NoError(t, err)
	require.Equal(t, "2.2.2.2", chosen, "the address already in the file is kept when it is still published")

	_, err = chooseNodeTarget(t.Context(), nil, "2.2.2.2")
	require.Error(t, err)
}

func TestInternetLatency_NodeFile_TargetAnswersRetriesLostPackets(t *testing.T) {
	t.Parallel()

	calls := 0
	flaky := func(ctx context.Context, address string) bool {
		calls++
		return calls == 2
	}
	require.True(t, targetAnswers(t.Context(), "1.1.1.1", flaky, 3), "one lost packet must not fail the region")
	require.Equal(t, 2, calls, "retrying stops at the first answer")

	calls = 0
	silent := func(ctx context.Context, address string) bool {
		calls++
		return false
	}
	require.False(t, targetAnswers(t.Context(), "1.1.1.1", silent, 3))
	require.Equal(t, 3, calls, "a silent target gets every attempt and no more")

	ctx, cancel := context.WithCancel(t.Context())
	cancel()
	calls = 0
	require.False(t, targetAnswers(ctx, "1.1.1.1", silent, 3))
	require.Zero(t, calls, "a cancelled context stops the retries")
}

// generate adds a region by setting its ping target, so it must load an entry that has none yet.
// It must still run every check of the collector before it writes the file.
func TestInternetLatency_NodeFile_GenerateSetsAMissingPingTarget(t *testing.T) {
	previous := nodeFileSkipPing
	nodeFileSkipPing = true
	defer func() { nodeFileSkipPing = previous }()

	log := slog.New(slog.DiscardHandler)

	newRegion := `[
  {"Name": "AWS eu-west-1", "Code": "eu-west-1", "Cloud": "aws", "Latitude": 53.3498, "Longitude": -6.2603, "AtlasProbeIDs": [1000441], "PingTarget": "3.248.0.0"},
  {"Name": "AWS us-east-1", "Code": "us-east-1", "Cloud": "aws", "Latitude": 39.0438, "Longitude": -77.4874, "AtlasProbeIDs": [1000731]}
]`
	path := filepath.Join(t.TempDir(), "nodes.json")
	require.NoError(t, os.WriteFile(path, []byte(newRegion), 0644))

	_, err := collector.LoadNodesFromJSON(log, path)
	require.Error(t, err, "the collector must not load an entry with no ping target")

	nodes, err := collector.LoadNodeDraftFromJSON(log, path)
	require.NoError(t, err, "generate must load an entry with no ping target")

	targets := awsreach.RegionTargets{
		"eu-west-1": {"3.248.0.0"},
		"us-east-1": {"34.192.0.54"},
	}
	problems, err := resolveNodeFile(t.Context(), log, nodes, targets)
	require.NoError(t, err)
	require.Empty(t, problems)
	require.NoError(t, writeNodeFile(path, nodes))

	written, err := collector.LoadNodesFromJSON(log, path)
	require.NoError(t, err, "the collector must load the file that generate wrote")
	require.Equal(t, "3.248.0.0", written[0].PingTarget)
	require.Equal(t, "34.192.0.54", written[1].PingTarget)

	// The draft load skips only the ping target check.
	noCloud := filepath.Join(t.TempDir(), "nodes.json")
	require.NoError(t, os.WriteFile(noCloud, []byte(`[{"Code": "us-east-1", "Latitude": 1.0, "Longitude": 2.0, "AtlasProbeIDs": [1]}]`), 0644))
	_, err = collector.LoadNodeDraftFromJSON(log, noCloud)
	require.ErrorContains(t, err, "missing cloud")
}

// A target that the collector would refuse must stop generate before it writes the file.
func TestInternetLatency_NodeFile_GenerateChecksTheWholeFile(t *testing.T) {
	previous := nodeFileSkipPing
	nodeFileSkipPing = true
	defer func() { nodeFileSkipPing = previous }()

	log := slog.New(slog.DiscardHandler)

	nodes := []collector.JSONLocation{
		{Name: "AWS us-east-1", Code: "us-east-1", Cloud: "aws", Latitude: 39.0438, Longitude: -77.4874, AtlasProbeIDs: []int{1000731}},
	}
	problems, err := resolveNodeFile(t.Context(), log, nodes, awsreach.RegionTargets{"us-east-1": {"10.0.0.1"}})
	require.Empty(t, problems)
	require.ErrorContains(t, err, "ping target is not a routable address")

	problems, err = resolveNodeFile(t.Context(), log, nodes, awsreach.RegionTargets{})
	require.NoError(t, err)
	require.Equal(t, []string{"us-east-1: region absent from the AWS address list"}, problems)
}
