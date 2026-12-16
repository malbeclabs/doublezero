package main

import (
	"context"
	"log/slog"
	"os"
	"path/filepath"
	"slices"
	"testing"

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
