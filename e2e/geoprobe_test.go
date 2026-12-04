//go:build e2e

package e2e_test

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"log/slog"
	"net/netip"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/gagliardetto/solana-go"
	"github.com/malbeclabs/doublezero/e2e/internal/devnet"
	"github.com/malbeclabs/doublezero/e2e/internal/docker"
	"github.com/malbeclabs/doublezero/e2e/internal/logging"
	"github.com/malbeclabs/doublezero/e2e/internal/netutil"
	"github.com/malbeclabs/doublezero/e2e/internal/random"
	solanautil "github.com/malbeclabs/doublezero/e2e/internal/solana"
	"github.com/moby/moby/api/pkg/stdcopy"
	mobycontainer "github.com/moby/moby/api/types/container"
	"github.com/moby/moby/api/types/network"
	dockerclient "github.com/moby/moby/client"
	"github.com/stretchr/testify/require"
	"github.com/testcontainers/testcontainers-go"
	"github.com/testcontainers/testcontainers-go/wait"
)

// TestE2E_GeoprobeDiscovery verifies the full geoprobe flow:
// onchain probe creation → telemetry-agent discovery → TWAMP measurement → offset delivery →
// composite offset forwarding to a target.
func TestE2E_GeoprobeDiscovery(t *testing.T) {
	t.Parallel()

	deployID := "dz-e2e-" + t.Name() + "-" + random.ShortID()
	log := newTestLoggerForTest(t)

	currentDir, err := os.Getwd()
	require.NoError(t, err)
	serviceabilityProgramKeypairPath := filepath.Join(currentDir, "data", "serviceability-program-keypair.json")

	minBalanceSOL := 3.0
	topUpSOL := 5.0
	dn, err := devnet.New(devnet.DevnetSpec{
		DeployID:  deployID,
		DeployDir: t.TempDir(),
		CYOANetwork: devnet.CYOANetworkSpec{
			CIDRPrefix: subnetCIDRPrefix,
		},
		DeviceTunnelNet: "192.168.99.0/24",
		Manager: devnet.ManagerSpec{
			ServiceabilityProgramKeypairPath: serviceabilityProgramKeypairPath,
		},
		Funder: devnet.FunderSpec{
			Verbose:       true,
			MinBalanceSOL: minBalanceSOL,
			TopUpSOL:      topUpSOL,
			Interval:      3 * time.Second,
		},
	}, log, dockerClient, subnetAllocator)
	require.NoError(t, err)
	destroyOnCleanup(t, dn)

	log.Debug("==> Starting containernet")
	err = dn.Start(t.Context(), nil)
	require.NoError(t, err)

	// Dump diagnostic info on failure.
	t.Cleanup(func() {
		if !t.Failed() {
			return
		}
		ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
		defer cancel()

		var buf strings.Builder
		fmt.Fprintf(&buf, "\n=== GEOPROBE DIAGNOSTIC DUMP (deploy=%s) ===\n", deployID)
		for code, device := range dn.Devices {
			for _, cmd := range []struct {
				label   string
				command []string
			}{
				{"doublezero-telemetry log (last 200 lines)", []string{"tail", "-200", "/var/log/agents-latest/doublezero-telemetry"}},
				{"Launcher log (last 50 lines)", []string{"bash", "-c", "tail -50 /var/log/agents/Launcher-*"}},
			} {
				output, err := device.Exec(ctx, cmd.command)
				if err != nil {
					fmt.Fprintf(&buf, "\n--- Device %s: %s (ERROR: %v)\n", code, cmd.label, err)
				} else {
					fmt.Fprintf(&buf, "\n--- Device %s: %s\n%s", code, cmd.label, string(output))
				}
			}
		}
		fmt.Fprintf(&buf, "\n=== GEOPROBE DIAGNOSTIC DUMP END ===\n")
		fmt.Fprint(os.Stderr, buf.String())
	})

	// Create a link network for device-to-device connectivity.
	linkNetwork := devnet.NewMiscNetwork(dn, log, "ams-dz01:ams-dz02")
	_, err = linkNetwork.CreateIfNotExists(t.Context())
	require.NoError(t, err)

	// Add 2 devices in parallel at the same exchange (xams).
	var (
		dz1TelemetryKeypairPK solana.PublicKey
		dz2TelemetryKeypairPK solana.PublicKey
	)

	var wg sync.WaitGroup
	wg.Add(2)
	go func() {
		defer wg.Done()
		telemetryKeypair := solana.NewWallet().PrivateKey
		telemetryKeypairJSON, _ := json.Marshal(telemetryKeypair[:])
		telemetryKeypairPath := t.TempDir() + "/ams-dz01-telemetry-keypair.json"
		require.NoError(t, os.WriteFile(telemetryKeypairPath, telemetryKeypairJSON, 0600))
		dz1TelemetryKeypairPK = telemetryKeypair.PublicKey()

		_, err := dn.AddDevice(t.Context(), devnet.DeviceSpec{
			Code:                         "ams-dz01",
			Location:                     "ams",
			Exchange:                     "xams",
			MetricsPublisherPK:           dz1TelemetryKeypairPK.String(),
			CYOANetworkIPHostID:          8,
			CYOANetworkAllocatablePrefix: 29,
			Telemetry: devnet.DeviceTelemetrySpec{
				Enabled:              true,
				KeypairPath:          telemetryKeypairPath,
				TWAMPListenPort:      862,
				ProbeInterval:        2 * time.Second,
				SubmissionInterval:   5 * time.Second,
				PeersRefreshInterval: 5 * time.Second,
				Verbose:              true,
			},
			AdditionalNetworks: []string{linkNetwork.Name},
			Interfaces: map[string]string{
				"Ethernet2": "physical",
			},
		})
		require.NoError(t, err)
		requireEventuallyFunded(t, log, dn.Ledger.GetRPCClient(), dz1TelemetryKeypairPK, minBalanceSOL, "dz1 telemetry publisher")
	}()
	go func() {
		defer wg.Done()
		telemetryKeypair := solana.NewWallet().PrivateKey
		telemetryKeypairJSON, _ := json.Marshal(telemetryKeypair[:])
		telemetryKeypairPath := t.TempDir() + "/ams-dz02-telemetry-keypair.json"
		require.NoError(t, os.WriteFile(telemetryKeypairPath, telemetryKeypairJSON, 0600))
		dz2TelemetryKeypairPK = telemetryKeypair.PublicKey()

		_, err := dn.AddDevice(t.Context(), devnet.DeviceSpec{
			Code:                         "ams-dz02",
			Location:                     "ams",
			Exchange:                     "xams",
			MetricsPublisherPK:           dz2TelemetryKeypairPK.String(),
			CYOANetworkIPHostID:          16,
			CYOANetworkAllocatablePrefix: 29,
			Telemetry: devnet.DeviceTelemetrySpec{
				Enabled:              true,
				KeypairPath:          telemetryKeypairPath,
				TWAMPListenPort:      862,
				ProbeInterval:        2 * time.Second,
				SubmissionInterval:   5 * time.Second,
				PeersRefreshInterval: 5 * time.Second,
				Verbose:              true,
			},
			AdditionalNetworks: []string{linkNetwork.Name},
			Interfaces: map[string]string{
				"Ethernet2": "physical",
			},
		})
		require.NoError(t, err)
		requireEventuallyFunded(t, log, dn.Ledger.GetRPCClient(), dz2TelemetryKeypairPK, minBalanceSOL, "dz2 telemetry publisher")
	}()
	wg.Wait()

	_ = dz2TelemetryKeypairPK // dz2 exists to form a link pair; not directly used below.

	dz1 := dn.Devices["ams-dz01"]
	require.NotNil(t, dz1)

	// Compute the geoprobe container's CYOA IP (host ID 32).
	geoprobeHostID := uint32(32)
	geoprobeIP, err := netutil.DeriveIPFromCIDR(dn.CYOANetwork.SubnetCIDR, geoprobeHostID)
	require.NoError(t, err)
	geoprobeIPStr := geoprobeIP.To4().String()
	log.Debug("==> Geoprobe CYOA IP", "ip", geoprobeIPStr)

	// Get the exchange PK for xams from onchain.
	exchangePK := getExchangePK(t, dn, "xams")
	log.Debug("==> Exchange PK", "exchange", "xams", "pk", exchangePK)

	// Get dz1's device PK from onchain.
	dz1DevicePK := dz1.ID
	require.NotEmpty(t, dz1DevicePK)
	log.Debug("==> DZ1 device PK", "pk", dz1DevicePK)

	// Create geoprobe onchain.
	log.Debug("==> Creating geoprobe onchain")
	geoprobeAccountPK := createGeoprobeOnchain(t, dn, "geoprobe1", exchangePK, geoprobeIPStr, dz1TelemetryKeypairPK.String())
	log.Debug("==> Geoprobe created", "accountPK", geoprobeAccountPK)

	// Add dz1 as parent of the geoprobe.
	log.Debug("==> Adding dz1 as geoprobe parent")
	addGeoprobeParent(t, dn, "geoprobe1", dz1DevicePK)

	// Compute the geoprobe target container's CYOA IP (host ID 40).
	targetHostID := uint32(40)
	targetIP, err := netutil.DeriveIPFromCIDR(dn.CYOANetwork.SubnetCIDR, targetHostID)
	require.NoError(t, err)
	targetIPStr := targetIP.To4().String()

	log.Debug("==> Starting ClickHouse container")
	chContainerID := startClickhouseContainer(t, log, dn)
	log.Debug("==> ClickHouse started")

	t.Cleanup(func() {
		if !t.Failed() {
			return
		}
		ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
		defer cancel()
		output, err := docker.Exec(ctx, dockerClient, chContainerID, []string{
			"clickhouse-client", "--password", "test",
			"--query", "SELECT * FROM default.location_offsets FORMAT Vertical",
		})
		if err == nil {
			fmt.Fprintf(os.Stderr, "\n--- ClickHouse location_offsets ---\n%s\n", string(output))
		}
	})

	// Start the geoprobe target container before creating onchain targets,
	// since we need to generate the sender keypair inside it.
	log.Debug("==> Starting geoprobe target container")
	targetContainerID := startGeoprobeTarget(t, log, dn, targetIPStr, &geoprobeTargetOpts{
		clickhouseAddr: "clickhouse:8123",
		clickhousePass: "test",
	})

	senderKeypairPath := "/tmp/target-sender-keypair.json"
	senderPubkey := generateKeypairInContainer(t, targetContainerID, senderKeypairPath)
	log.Debug("==> Target-sender keypair generated", "pubkey", senderPubkey)

	// Create a GeolocationUser with outbound + inbound targets (replaces CLI flags).
	tokenAccount := solana.NewWallet().PublicKey().String()
	log.Debug("==> Creating GeolocationUser onchain")
	createGeolocationUser(t, dn, "geo-user-01", tokenAccount)
	updateGeolocationUserPayment(t, dn, "geo-user-01", "paid")

	log.Debug("==> Adding outbound target")
	addGeolocationOutboundTarget(t, dn, "geo-user-01", targetIPStr, 8923, "geoprobe1")

	log.Debug("==> Adding inbound target")
	addGeolocationInboundTarget(t, dn, "geo-user-01", senderPubkey, "geoprobe1")

	// Start agent — no CLI flags for targets or pubkeys; all discovered onchain.
	log.Debug("==> Starting geoprobe agent")
	agent := startGeoprobeAgent(t, log, dn, geoprobeIPStr, geoprobeAccountPK,
		dn.Manager.GeolocationProgramID, dn.Manager.ServiceabilityProgramID,
		&geoprobeAgentOpts{
			probeInterval: 5 * time.Second,
			// Short verify-interval so the two sequential target-sender runs
			// (unchallenged then challenged) aren't rate-limited.
			verifyInterval: 1 * time.Second,
		})
	log.Debug("==> Geoprobe agent started", "pubkey", agent.agentPubkey)

	// --- Outbound flow ---
	// Wait for dz1's telemetry agent to discover the geoprobe and successfully probe it.
	log.Debug("==> Waiting for geoprobe discovery and successful measurement")
	waitForGeoprobeSuccess(t, dz1, geoprobeIPStr, 180*time.Second)
	log.Debug("==> Geoprobe discovery and measurement verified")

	// Wait for the agent to forward a composite offset to the target.
	log.Debug("==> Waiting for geoprobe target to receive composite offset")
	waitForTargetOffsetReceived(t, targetContainerID, 120*time.Second)
	log.Debug("==> Geoprobe target received valid composite offset")

	log.Debug("==> Verifying offsets in ClickHouse")
	verifyClickhouseOffsets(t, chContainerID)
	log.Debug("==> ClickHouse verification passed")

	// --- Inbound flow (unchallenged) ---
	// Run target-sender from the target container to send signed TWAMP probes to the agent.
	// The agent should reply with cached DZD offsets embedded in signed replies.
	log.Debug("==> Running target-sender for inbound probing (unchallenged)")
	const unchallengedLog = "/tmp/target-sender-unchallenged.log"
	runTargetSender(t, targetContainerID, geoprobeIPStr, agent.agentPubkey, senderKeypairPath, unchallengedLog, false)

	log.Debug("==> Waiting for successful unchallenged inbound probe with offsets")
	waitForInboundProbeSuccess(t, targetContainerID, unchallengedLog, false, 120*time.Second)
	log.Debug("==> Unchallenged inbound probing verified")

	// --- Inbound flow (challenged) ---
	// Re-run target-sender with --challenged so the sender echoes the Reply 0 nonce
	// into Probe 1 (RFC16 challenge-response). The agent should flag Reply 1.Challenged=true.
	log.Debug("==> Running target-sender for inbound probing (challenged)")
	const challengedLog = "/tmp/target-sender-challenged.log"
	runTargetSender(t, targetContainerID, geoprobeIPStr, agent.agentPubkey, senderKeypairPath, challengedLog, true)

	log.Debug("==> Waiting for successful challenged inbound probe with offsets")
	waitForInboundProbeSuccess(t, targetContainerID, challengedLog, true, 120*time.Second)
	log.Debug("==> Challenged inbound probing verified")
}

// getExchangePK retrieves the onchain PK for an exchange by its code.
func getExchangePK(t *testing.T, dn *devnet.Devnet, exchangeCode string) string {
	t.Helper()
	output, err := dn.Manager.Exec(t.Context(), []string{
		"doublezero", "exchange", "get", "--code", exchangeCode, "--json",
	})
	require.NoError(t, err, "exchange get failed: %s", string(output))

	var result struct {
		Account string `json:"account"`
	}
	require.NoError(t, json.Unmarshal(output, &result))
	require.NotEmpty(t, result.Account, "exchange account PK should not be empty")
	return result.Account
}

// createGeoprobeOnchain creates a geoprobe account via the geolocation CLI on the manager.
// Returns the geoprobe account PK (base58).
func createGeoprobeOnchain(t *testing.T, dn *devnet.Devnet, code, exchangePK, publicIP, signingKeypair string) string {
	t.Helper()
	output, err := dn.Manager.Exec(t.Context(), []string{
		"doublezero", "geolocation", "probe", "create",
		"--code", code,
		"--exchange", exchangePK,
		"--public-ip", publicIP,
		"--port", "8923",
		"--signing-pubkey", signingKeypair,
	})
	require.NoError(t, err, "probe create failed: %s", string(output))

	// Parse the geoprobe account PK from the output.
	// Expected: "Account: <base58>"
	outputStr := string(output)
	for _, line := range strings.Split(outputStr, "\n") {
		if strings.HasPrefix(line, "Account:") {
			parts := strings.Fields(line)
			if len(parts) >= 2 {
				return parts[1]
			}
		}
	}

	// Fallback: look up via probe get.
	return getGeoprobePK(t, dn, code)
}

// getGeoprobePK looks up a geoprobe's onchain PK by code.
func getGeoprobePK(t *testing.T, dn *devnet.Devnet, code string) string {
	t.Helper()
	output, err := dn.Manager.Exec(t.Context(), []string{
		"doublezero", "geolocation", "probe", "get", "--probe", code, "--json",
	})
	require.NoError(t, err, "probe get failed: %s", string(output))

	var result struct {
		Account string `json:"account"`
	}
	require.NoError(t, json.Unmarshal(output, &result))
	require.NotEmpty(t, result.Account, "geoprobe account PK should not be empty")
	return result.Account
}

// addGeoprobeParent adds a device as a parent of the geoprobe.
func addGeoprobeParent(t *testing.T, dn *devnet.Devnet, code, devicePK string) {
	t.Helper()
	output, err := dn.Manager.Exec(t.Context(), []string{
		"doublezero", "geolocation", "probe", "add-parent",
		"--probe", code,
		"--device", devicePK,
	})
	require.NoError(t, err, "probe add-parent failed: %s", string(output))
}

type geoprobeAgentOpts struct {
	probeInterval  time.Duration
	verifyInterval time.Duration // Rate-limit window for inbound probing (0 = agent default).
	capNetRaw      bool          // Add CAP_NET_RAW for ICMP probing.
}

// geoprobeAgentResult holds the container ID and generated pubkeys from starting a geoprobe agent.
type geoprobeAgentResult struct {
	containerID string
	agentPubkey string
}

// startGeoprobeAgent creates and starts a geoprobe-agent container with the binary as its
// entrypoint. Generates the agent keypair in Go and mounts it via Files. Returns the
// container ID and agent pubkey.
func startGeoprobeAgent(t *testing.T, log *slog.Logger, dn *devnet.Devnet, cyoaIP, geoprobeAccountPK, geolocationProgramID, serviceabilityProgramID string, opts *geoprobeAgentOpts) geoprobeAgentResult {
	t.Helper()

	geoprobeImage := os.Getenv("DZ_GEOPROBE_IMAGE")
	require.NotEmpty(t, geoprobeImage, "DZ_GEOPROBE_IMAGE must be set")

	// Generate agent keypair in Go.
	agentKeypairJSON, err := solanautil.GenerateKeypairJSON()
	require.NoError(t, err)
	agentPubkey, err := solanautil.PubkeyFromKeypairJSON(agentKeypairJSON)
	require.NoError(t, err)

	const containerKeypairPath = "/tmp/geoprobe-keypair.json"

	cmd := []string{
		"doublezero-geoprobe-agent",
		"-ledger-rpc-url", dn.Ledger.InternalRPCURL,
		"-keypair", containerKeypairPath,
		"-geoprobe-pubkey", geoprobeAccountPK,
		"-geolocation-program-id", geolocationProgramID,
		"-serviceability-program-id", serviceabilityProgramID,
		"-twamp-listen-port", "8925",
		"-udp-listen-port", "8923",
		"-verbose",
	}
	if opts != nil && opts.probeInterval > 0 {
		cmd = append(cmd, "-probe-interval", opts.probeInterval.String())
	}
	if opts != nil && opts.verifyInterval > 0 {
		cmd = append(cmd, "-verify-interval", opts.verifyInterval.String())
	}

	req := testcontainers.ContainerRequest{
		Image: geoprobeImage,
		Name:  dn.Spec.DeployID + "-geoprobe",
		ConfigModifier: func(cfg *mobycontainer.Config) {
			cfg.Hostname = "geoprobe"
		},
		Cmd:      cmd,
		Networks: []string{dn.DefaultNetwork.Name},
		Files: []testcontainers.ContainerFile{
			{
				Reader:            bytes.NewReader(agentKeypairJSON),
				ContainerFilePath: containerKeypairPath,
				FileMode:          0600,
			},
		},
		WaitingFor: wait.ForLog("Starting geoprobe agent").WithStartupTimeout(30 * time.Second),
		Resources: mobycontainer.Resources{
			NanoCPUs: 1_000_000_000,
			Memory:   512 * 1024 * 1024,
		},
		Labels: dn.Labels(),
	}

	if opts != nil && opts.capNetRaw {
		req.HostConfigModifier = func(hc *mobycontainer.HostConfig) {
			hc.CapAdd = []string{"NET_RAW"}
		}
	}

	container, err := testcontainers.GenericContainer(t.Context(), testcontainers.GenericContainerRequest{
		ContainerRequest: req,
		Started:          true,
		Logger:           logging.NewTestcontainersAdapter(log),
	})
	require.NoError(t, err)

	containerID := container.GetContainerID()

	cyoaAddr, err := netip.ParseAddr(cyoaIP)
	require.NoError(t, err, "failed to parse CYOA network IP %s", cyoaIP)
	_, err = dockerClient.NetworkConnect(t.Context(), dn.CYOANetwork.Name, dockerclient.NetworkConnectOptions{
		Container: containerID,
		EndpointConfig: &network.EndpointSettings{
			IPAddress: cyoaAddr,
			IPAMConfig: &network.EndpointIPAMConfig{
				IPv4Address: cyoaAddr,
			},
		},
	})
	require.NoError(t, err, "failed to connect geoprobe to CYOA network with IP %s", cyoaIP)

	t.Cleanup(func() {
		if !t.Failed() {
			return
		}
		ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
		defer cancel()
		dumpContainerLogs(ctx, containerID, "geoprobe-agent")
	})

	return geoprobeAgentResult{
		containerID: containerID,
		agentPubkey: agentPubkey,
	}
}

// generateKeypairInContainer creates a Solana keypair inside a container using
// solana-keygen and returns its base58 pubkey. Used for processes that run as
// docker exec inside an existing container (e.g., target-sender).
func generateKeypairInContainer(t *testing.T, containerID, path string) string {
	t.Helper()

	_, err := docker.Exec(t.Context(), dockerClient, containerID, []string{
		"solana-keygen", "new", "--no-bip39-passphrase", "-o", path, "--force",
	})
	require.NoError(t, err)

	output, err := docker.Exec(t.Context(), dockerClient, containerID, []string{
		"solana-keygen", "pubkey", path,
	})
	require.NoError(t, err)
	pubkey := strings.TrimSpace(string(output))
	require.NotEmpty(t, pubkey)
	return pubkey
}

// waitForGeoprobeSuccess polls the telemetry-agent log on a device until it shows
// successful geoprobe discovery and measurement.
func waitForGeoprobeSuccess(t *testing.T, device *devnet.Device, geoprobeIP string, timeout time.Duration) {
	t.Helper()

	require.Eventually(t, func() bool {
		output, err := device.Exec(t.Context(), []string{
			"tail", "-300", "/var/log/agents-latest/doublezero-telemetry",
		})
		if err != nil {
			return false
		}
		logStr := string(output)

		hasProbeSuccess := strings.Contains(logStr, "Probe succeeded") && strings.Contains(logStr, geoprobeIP)
		hasOffsetDelivery := strings.Contains(logStr, "sent offset to probe") && strings.Contains(logStr, geoprobeIP)

		return hasProbeSuccess && hasOffsetDelivery
	}, timeout, 5*time.Second, "Expected telemetry log to show 'Probe succeeded' and 'sent offset to probe' for geoprobe IP %s", geoprobeIP)
}

// dumpContainerLogs writes the last 200 lines of a container's stdout/stderr to test output.
func dumpContainerLogs(ctx context.Context, containerID, label string) {
	logsReader, err := dockerClient.ContainerLogs(ctx, containerID, dockerclient.ContainerLogsOptions{
		ShowStdout: true,
		ShowStderr: true,
		Tail:       "200",
	})
	if err != nil {
		fmt.Fprintf(os.Stderr, "\n--- %s container logs (ERROR: %v)\n", label, err)
		return
	}
	defer logsReader.Close()
	var stdout, stderr bytes.Buffer
	_, _ = stdcopy.StdCopy(&stdout, &stderr, logsReader)
	fmt.Fprintf(os.Stderr, "\n--- %s container logs (stdout) ---\n%s", label, stdout.String())
	if stderr.Len() > 0 {
		fmt.Fprintf(os.Stderr, "\n--- %s container logs (stderr) ---\n%s", label, stderr.String())
	}
}

// startGeoprobeTarget creates and starts a geoprobe-target container with the binary
// as its entrypoint. Returns the container ID.
func startGeoprobeTarget(t *testing.T, log *slog.Logger, dn *devnet.Devnet, cyoaIP string, opts *geoprobeTargetOpts) string {
	t.Helper()

	geoprobeImage := os.Getenv("DZ_GEOPROBE_IMAGE")
	require.NotEmpty(t, geoprobeImage, "DZ_GEOPROBE_IMAGE must be set")

	env := map[string]string{}
	if opts != nil && opts.clickhouseAddr != "" {
		env["CLICKHOUSE_ADDR"] = opts.clickhouseAddr
		env["CLICKHOUSE_USER"] = "default"
		env["CLICKHOUSE_PASS"] = opts.clickhousePass
		env["CLICKHOUSE_TLS_DISABLED"] = "true"
	}

	containerName := "geoprobe-target"
	if opts != nil && opts.nameSuffix != "" {
		containerName = opts.nameSuffix
	}

	req := testcontainers.ContainerRequest{
		Image: geoprobeImage,
		Name:  dn.Spec.DeployID + "-" + containerName,
		ConfigModifier: func(cfg *mobycontainer.Config) {
			cfg.Hostname = containerName
		},
		Cmd:        []string{"doublezero-geoprobe-target", "-twamp-port", "8925", "-udp-port", "8923"},
		Env:        env,
		Networks:   []string{dn.DefaultNetwork.Name},
		WaitingFor: wait.ForLog("UDP listener started").WithStartupTimeout(30 * time.Second),
		Resources: mobycontainer.Resources{
			NanoCPUs: 1_000_000_000,
			Memory:   512 * 1024 * 1024,
		},
		Labels: dn.Labels(),
	}

	container, err := testcontainers.GenericContainer(t.Context(), testcontainers.GenericContainerRequest{
		ContainerRequest: req,
		Started:          true,
		Logger:           logging.NewTestcontainersAdapter(log),
	})
	require.NoError(t, err)

	containerID := container.GetContainerID()

	cyoaAddr, err := netip.ParseAddr(cyoaIP)
	require.NoError(t, err, "failed to parse CYOA network IP %s", cyoaIP)
	_, err = dockerClient.NetworkConnect(t.Context(), dn.CYOANetwork.Name, dockerclient.NetworkConnectOptions{
		Container: containerID,
		EndpointConfig: &network.EndpointSettings{
			IPAddress: cyoaAddr,
			IPAMConfig: &network.EndpointIPAMConfig{
				IPv4Address: cyoaAddr,
			},
		},
	})
	require.NoError(t, err, "failed to connect geoprobe-target to CYOA network with IP %s", cyoaIP)

	t.Cleanup(func() {
		if !t.Failed() {
			return
		}
		ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
		defer cancel()
		dumpContainerLogs(ctx, containerID, containerName)
	})

	return containerID
}

type geoprobeTargetOpts struct {
	clickhouseAddr string
	clickhousePass string
	nameSuffix     string // optional: overrides container name/hostname (default: "geoprobe-target")
}

// waitForTargetOffsetReceived polls the geoprobe-target container logs until they show
// a received LocationOffset with a valid signature chain.
func waitForTargetOffsetReceived(t *testing.T, containerID string, timeout time.Duration) {
	t.Helper()

	require.Eventually(t, func() bool {
		ctx, cancel := context.WithTimeout(t.Context(), 10*time.Second)
		defer cancel()
		logsReader, err := dockerClient.ContainerLogs(ctx, containerID, dockerclient.ContainerLogsOptions{
			ShowStdout: true,
			ShowStderr: true,
		})
		if err != nil {
			return false
		}
		defer logsReader.Close()
		var stdout, stderr bytes.Buffer
		_, _ = stdcopy.StdCopy(&stdout, &stderr, logsReader)
		logStr := stdout.String() + stderr.String()
		return strings.Contains(logStr, "received LocationOffset") &&
			strings.Contains(logStr, "signature_valid=true")
	}, timeout, 5*time.Second, "Expected geoprobe-target to log 'received LocationOffset' with 'signature_valid=true'")
}

// runTargetSender runs geoprobe-target-sender in the target container to send 3
// signed TWAMP probe pairs to the agent's reflector, blocking until the process
// exits. Writes JSON output to logPath; pass challenged=true to exercise the
// RFC16 nonce-echo path.
func runTargetSender(t *testing.T, containerID, agentIP, agentPubkey, keypairPath, logPath string, challenged bool) {
	t.Helper()

	challengedFlag := ""
	if challenged {
		challengedFlag = "-challenged "
	}

	cmd := fmt.Sprintf(
		"doublezero-geoprobe-target-sender "+
			"-probe-ip %s "+
			"-probe-port 8924 "+
			"-probe-pk %s "+
			"-keypair %s "+
			"-count 3 "+
			"-interval 5s "+
			"-log-format json "+
			"-verbose "+
			"%s"+
			"> %s 2>&1",
		agentIP, agentPubkey, keypairPath, challengedFlag, logPath,
	)
	_, err := docker.Exec(t.Context(), dockerClient, containerID, []string{"bash", "-c", cmd})
	require.NoError(t, err)

	t.Cleanup(func() {
		if !t.Failed() {
			return
		}
		ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
		defer cancel()
		output, err := docker.Exec(ctx, dockerClient, containerID, []string{
			"bash", "-c", fmt.Sprintf("cat %s 2>/dev/null || echo 'no log file'", logPath),
		})
		if err == nil {
			fmt.Fprintf(os.Stderr, "\n--- Target-sender log (%s) ---\n%s\n", logPath, string(output))
		}
	})
}

// TestE2E_GeoprobeIcmpTargets verifies end-to-end ICMP outbound offset delivery.
// The geoprobe agent discovers an outbound-icmp target from a GeolocationUser account,
// measures it via ICMP echo, and delivers a composite LocationOffset.
func TestE2E_GeoprobeIcmpTargets(t *testing.T) {
	t.Parallel()

	deployID := "dz-e2e-" + t.Name() + "-" + random.ShortID()
	log := newTestLoggerForTest(t)

	currentDir, err := os.Getwd()
	require.NoError(t, err)
	serviceabilityProgramKeypairPath := filepath.Join(currentDir, "data", "serviceability-program-keypair.json")

	minBalanceSOL := 3.0
	topUpSOL := 5.0
	dn, err := devnet.New(devnet.DevnetSpec{
		DeployID:  deployID,
		DeployDir: t.TempDir(),
		CYOANetwork: devnet.CYOANetworkSpec{
			CIDRPrefix: subnetCIDRPrefix,
		},
		DeviceTunnelNet: "192.168.99.0/24",
		Manager: devnet.ManagerSpec{
			ServiceabilityProgramKeypairPath: serviceabilityProgramKeypairPath,
		},
		Funder: devnet.FunderSpec{
			Verbose:       true,
			MinBalanceSOL: minBalanceSOL,
			TopUpSOL:      topUpSOL,
			Interval:      3 * time.Second,
		},
	}, log, dockerClient, subnetAllocator)
	require.NoError(t, err)
	destroyOnCleanup(t, dn)

	log.Debug("==> Starting containernet")
	err = dn.Start(t.Context(), nil)
	require.NoError(t, err)

	t.Cleanup(func() {
		if !t.Failed() {
			return
		}
		ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
		defer cancel()

		var buf strings.Builder
		fmt.Fprintf(&buf, "\n=== GEOPROBE ICMP DIAGNOSTIC DUMP (deploy=%s) ===\n", deployID)
		for code, device := range dn.Devices {
			for _, cmd := range []struct {
				label   string
				command []string
			}{
				{"doublezero-telemetry log (last 200 lines)", []string{"tail", "-200", "/var/log/agents-latest/doublezero-telemetry"}},
			} {
				output, err := device.Exec(ctx, cmd.command)
				if err != nil {
					fmt.Fprintf(&buf, "\n--- Device %s: %s (ERROR: %v)\n", code, cmd.label, err)
				} else {
					fmt.Fprintf(&buf, "\n--- Device %s: %s\n%s", code, cmd.label, string(output))
				}
			}
		}
		fmt.Fprintf(&buf, "\n=== GEOPROBE ICMP DIAGNOSTIC DUMP END ===\n")
		fmt.Fprint(os.Stderr, buf.String())
	})

	linkNetwork := devnet.NewMiscNetwork(dn, log, "ams-dz01:ams-dz02")
	_, err = linkNetwork.CreateIfNotExists(t.Context())
	require.NoError(t, err)

	// Add 2 devices in parallel.
	var (
		dz1TelemetryKeypairPK solana.PublicKey
		dz2TelemetryKeypairPK solana.PublicKey
	)

	var wg sync.WaitGroup
	wg.Add(2)
	go func() {
		defer wg.Done()
		telemetryKeypair := solana.NewWallet().PrivateKey
		telemetryKeypairJSON, _ := json.Marshal(telemetryKeypair[:])
		telemetryKeypairPath := t.TempDir() + "/ams-dz01-telemetry-keypair.json"
		require.NoError(t, os.WriteFile(telemetryKeypairPath, telemetryKeypairJSON, 0600))
		dz1TelemetryKeypairPK = telemetryKeypair.PublicKey()

		_, err := dn.AddDevice(t.Context(), devnet.DeviceSpec{
			Code:                         "ams-dz01",
			Location:                     "ams",
			Exchange:                     "xams",
			MetricsPublisherPK:           dz1TelemetryKeypairPK.String(),
			CYOANetworkIPHostID:          8,
			CYOANetworkAllocatablePrefix: 29,
			Telemetry: devnet.DeviceTelemetrySpec{
				Enabled:              true,
				KeypairPath:          telemetryKeypairPath,
				TWAMPListenPort:      862,
				ProbeInterval:        2 * time.Second,
				SubmissionInterval:   5 * time.Second,
				PeersRefreshInterval: 5 * time.Second,
				Verbose:              true,
			},
			AdditionalNetworks: []string{linkNetwork.Name},
			Interfaces: map[string]string{
				"Ethernet2": "physical",
			},
		})
		require.NoError(t, err)
		requireEventuallyFunded(t, log, dn.Ledger.GetRPCClient(), dz1TelemetryKeypairPK, minBalanceSOL, "dz1 telemetry publisher")
	}()
	go func() {
		defer wg.Done()
		telemetryKeypair := solana.NewWallet().PrivateKey
		telemetryKeypairJSON, _ := json.Marshal(telemetryKeypair[:])
		telemetryKeypairPath := t.TempDir() + "/ams-dz02-telemetry-keypair.json"
		require.NoError(t, os.WriteFile(telemetryKeypairPath, telemetryKeypairJSON, 0600))
		dz2TelemetryKeypairPK = telemetryKeypair.PublicKey()

		_, err := dn.AddDevice(t.Context(), devnet.DeviceSpec{
			Code:                         "ams-dz02",
			Location:                     "ams",
			Exchange:                     "xams",
			MetricsPublisherPK:           dz2TelemetryKeypairPK.String(),
			CYOANetworkIPHostID:          16,
			CYOANetworkAllocatablePrefix: 29,
			Telemetry: devnet.DeviceTelemetrySpec{
				Enabled:              true,
				KeypairPath:          telemetryKeypairPath,
				TWAMPListenPort:      862,
				ProbeInterval:        2 * time.Second,
				SubmissionInterval:   5 * time.Second,
				PeersRefreshInterval: 5 * time.Second,
				Verbose:              true,
			},
			AdditionalNetworks: []string{linkNetwork.Name},
			Interfaces: map[string]string{
				"Ethernet2": "physical",
			},
		})
		require.NoError(t, err)
		requireEventuallyFunded(t, log, dn.Ledger.GetRPCClient(), dz2TelemetryKeypairPK, minBalanceSOL, "dz2 telemetry publisher")
	}()
	wg.Wait()

	dz1 := dn.Devices["ams-dz01"]
	require.NotNil(t, dz1)

	geoprobeHostID := uint32(32)
	geoprobeIP, err := netutil.DeriveIPFromCIDR(dn.CYOANetwork.SubnetCIDR, geoprobeHostID)
	require.NoError(t, err)
	geoprobeIPStr := geoprobeIP.To4().String()

	exchangePK := getExchangePK(t, dn, "xams")

	dz1DevicePK := dz1.ID
	require.NotEmpty(t, dz1DevicePK)

	log.Debug("==> Creating geoprobe onchain")
	geoprobeAccountPK := createGeoprobeOnchain(t, dn, "geoprobe1", exchangePK, geoprobeIPStr, dz1TelemetryKeypairPK.String())

	log.Debug("==> Adding dz1 as geoprobe parent")
	addGeoprobeParent(t, dn, "geoprobe1", dz1DevicePK)

	targetHostID := uint32(40)
	targetIP, err := netutil.DeriveIPFromCIDR(dn.CYOANetwork.SubnetCIDR, targetHostID)
	require.NoError(t, err)
	targetIPStr := targetIP.To4().String()

	// Start the target container (receives offsets via UDP; TWAMP reflector is unused).
	log.Debug("==> Starting geoprobe target container")
	targetContainerID := startGeoprobeTarget(t, log, dn, targetIPStr, nil)

	// Create a GeolocationUser with a single outbound-icmp target.
	tokenAccount := solana.NewWallet().PublicKey().String()
	log.Debug("==> Creating GeolocationUser onchain")
	createGeolocationUser(t, dn, "geo-user-01", tokenAccount)
	updateGeolocationUserPayment(t, dn, "geo-user-01", "paid")

	log.Debug("==> Adding outbound-icmp target")
	addGeolocationOutboundIcmpTarget(t, dn, "geo-user-01", targetIPStr, 8923, "geoprobe1")

	// ICMP targets require a result destination for offset delivery (no UDP listener on the
	// measurement target itself). Point it at the target container's UDP listener.
	log.Debug("==> Setting result destination for ICMP offset delivery")
	setGeolocationUserResultDestination(t, dn, "geo-user-01", targetIPStr+":8923")

	// Start agent with CAP_NET_RAW for ICMP probing.
	log.Debug("==> Starting geoprobe agent (ICMP target discovery)")
	_ = startGeoprobeAgent(t, log, dn, geoprobeIPStr, geoprobeAccountPK,
		dn.Manager.GeolocationProgramID, dn.Manager.ServiceabilityProgramID,
		&geoprobeAgentOpts{
			probeInterval: 5 * time.Second,
			capNetRaw:     true,
		})

	// --- Outbound flow (ICMP) ---
	// Wait for dz1's telemetry agent to discover the geoprobe and send offsets.
	log.Debug("==> Waiting for geoprobe discovery and successful measurement")
	waitForGeoprobeSuccess(t, dz1, geoprobeIPStr, 180*time.Second)

	// Wait for the agent to forward a composite offset to the target via ICMP measurement.
	log.Debug("==> Waiting for geoprobe target to receive composite offset from ICMP flow")
	waitForTargetOffsetReceived(t, targetContainerID, 120*time.Second)
}

// createGeolocationUser creates a GeolocationUser account onchain.
func createGeolocationUser(t *testing.T, dn *devnet.Devnet, code, tokenAccount string) {
	t.Helper()
	output, err := dn.Manager.Exec(t.Context(), []string{
		"doublezero", "geolocation", "user", "create",
		"--code", code,
		"--token-account", tokenAccount,
	})
	require.NoError(t, err, "user create failed: %s", string(output))
}

// updateGeolocationUserPayment sets the payment status of a GeolocationUser.
func updateGeolocationUserPayment(t *testing.T, dn *devnet.Devnet, code, status string) {
	t.Helper()
	output, err := dn.Manager.Exec(t.Context(), []string{
		"doublezero", "geolocation", "user", "update-payment-status",
		"--user", code,
		"--status", status,
	})
	require.NoError(t, err, "user update-payment-status failed: %s", string(output))
}

// setGeolocationUserResultDestination sets the result destination on a GeolocationUser.
func setGeolocationUserResultDestination(t *testing.T, dn *devnet.Devnet, userCode, destination string) {
	t.Helper()
	output, err := dn.Manager.Exec(t.Context(), []string{
		"doublezero", "geolocation", "user", "set-result-destination",
		"--user", userCode,
		"--destination", destination,
	})
	require.NoError(t, err, "user set-result-destination failed: %s", string(output))
}

// addGeolocationOutboundTarget adds an outbound target to a GeolocationUser.
func addGeolocationOutboundTarget(t *testing.T, dn *devnet.Devnet, userCode, targetIP string, targetPort int, probeCode string) {
	t.Helper()
	output, err := dn.Manager.Exec(t.Context(), []string{
		"doublezero", "geolocation", "user", "add-target",
		"--user", userCode,
		"--type", "outbound",
		"--target-ip", targetIP,
		"--target-port", fmt.Sprintf("%d", targetPort),
		"--probe", probeCode,
	})
	require.NoError(t, err, "user add-target outbound failed: %s", string(output))
}

// addGeolocationOutboundIcmpTarget adds an outbound-icmp target to a GeolocationUser.
func addGeolocationOutboundIcmpTarget(t *testing.T, dn *devnet.Devnet, userCode, targetIP string, targetPort int, probeCode string) {
	t.Helper()
	output, err := dn.Manager.Exec(t.Context(), []string{
		"doublezero", "geolocation", "user", "add-target",
		"--user", userCode,
		"--type", "outbound-icmp",
		"--target-ip", targetIP,
		"--target-port", fmt.Sprintf("%d", targetPort),
		"--probe", probeCode,
	})
	require.NoError(t, err, "user add-target outbound-icmp failed: %s", string(output))
}

// addGeolocationInboundTarget adds an inbound target to a GeolocationUser.
func addGeolocationInboundTarget(t *testing.T, dn *devnet.Devnet, userCode, targetPK, probeCode string) {
	t.Helper()
	output, err := dn.Manager.Exec(t.Context(), []string{
		"doublezero", "geolocation", "user", "add-target",
		"--user", userCode,
		"--type", "inbound",
		"--target-signing-pubkey", targetPK,
		"--probe", probeCode,
	})
	require.NoError(t, err, "user add-target inbound failed: %s", string(output))
}

func startClickhouseContainer(t *testing.T, log *slog.Logger, dn *devnet.Devnet) string {
	t.Helper()

	req := testcontainers.ContainerRequest{
		Image: "clickhouse/clickhouse-server:24.12",
		Name:  dn.Spec.DeployID + "-clickhouse",
		ConfigModifier: func(cfg *mobycontainer.Config) {
			cfg.Hostname = "clickhouse"
		},
		Env: map[string]string{
			"CLICKHOUSE_USER":     "default",
			"CLICKHOUSE_PASSWORD": "test",
		},
		Networks: []string{dn.DefaultNetwork.Name},
		NetworkAliases: map[string][]string{
			dn.DefaultNetwork.Name: {"clickhouse"},
		},
		Labels: dn.Labels(),
	}

	container, err := testcontainers.GenericContainer(t.Context(), testcontainers.GenericContainerRequest{
		ContainerRequest: req,
		Started:          true,
		Logger:           logging.NewTestcontainersAdapter(log),
	})
	require.NoError(t, err)

	containerID := container.GetContainerID()

	require.Eventually(t, func() bool {
		output, err := docker.Exec(t.Context(), dockerClient, containerID, []string{
			"clickhouse-client", "--password", "test", "--query", "SELECT 1",
		})
		return err == nil && strings.TrimSpace(string(output)) == "1"
	}, 30*time.Second, 1*time.Second, "ClickHouse should be ready")

	return containerID
}

func verifyClickhouseOffsets(t *testing.T, chContainerID string) {
	t.Helper()

	require.Eventually(t, func() bool {
		output, err := docker.Exec(t.Context(), dockerClient, chContainerID, []string{
			"clickhouse-client",
			"--password", "test",
			"--query", "SELECT count(), sum(signature_valid), min(rtt_ns) FROM default.location_offsets FORMAT TabSeparated",
		})
		if err != nil {
			return false
		}
		parts := strings.Fields(strings.TrimSpace(string(output)))
		if len(parts) < 3 {
			return false
		}
		count := parts[0]
		sigValidSum := parts[1]
		minRttNs := parts[2]
		return count != "0" && count == sigValidSum && minRttNs != "0"
	}, 60*time.Second, 5*time.Second, "Expected location_offsets to contain rows with valid signatures and non-zero rtt_ns")
}

// waitForInboundProbeSuccess polls the target-sender log at logPath for a successful
// probe pair where reply signatures are valid, DZD offset data is present, and the
// challenged flag matches wantChallenged.
func waitForInboundProbeSuccess(t *testing.T, containerID, logPath string, wantChallenged bool, timeout time.Duration) {
	t.Helper()

	require.Eventually(t, func() bool {
		output, err := docker.Exec(t.Context(), dockerClient, containerID, []string{
			"bash", "-c", fmt.Sprintf("cat %s 2>/dev/null", logPath),
		})
		if err != nil {
			return false
		}
		logStr := string(output)

		// Look for a JSON line with valid reply signatures, non-empty offsets, and
		// the expected challenged flag.
		for _, line := range strings.Split(logStr, "\n") {
			line = strings.TrimSpace(line)
			if !strings.HasPrefix(line, "{") {
				continue
			}
			var result struct {
				Reply1SigValid bool `json:"reply1_sig_valid"`
				Challenged     bool `json:"challenged"`
				Offsets        []struct {
					SigValid bool `json:"sig_valid"`
				} `json:"offsets"`
				Error string `json:"error"`
			}
			if err := json.Unmarshal([]byte(line), &result); err != nil {
				continue
			}
			if result.Error != "" || !result.Reply1SigValid {
				continue
			}
			if result.Challenged != wantChallenged {
				continue
			}
			if len(result.Offsets) > 0 && result.Offsets[0].SigValid {
				return true
			}
		}
		return false
	}, timeout, 5*time.Second, "Expected target-sender log at %s to contain a successful probe pair with challenged=%v, valid signatures, and offsets", logPath, wantChallenged)
}

// TestE2E_GeoprobeResultDestination verifies that composite offsets are routed to a
// ResultDestination instead of the measurement target. The test sets up an outbound target
// at one IP and a result destination listener at a different IP, then confirms the offset
// arrives at the result destination.
func TestE2E_GeoprobeResultDestination(t *testing.T) {
	t.Parallel()

	deployID := "dz-e2e-" + t.Name() + "-" + random.ShortID()
	log := newTestLoggerForTest(t)

	currentDir, err := os.Getwd()
	require.NoError(t, err)
	serviceabilityProgramKeypairPath := filepath.Join(currentDir, "data", "serviceability-program-keypair.json")

	minBalanceSOL := 3.0
	topUpSOL := 5.0
	dn, err := devnet.New(devnet.DevnetSpec{
		DeployID:  deployID,
		DeployDir: t.TempDir(),
		CYOANetwork: devnet.CYOANetworkSpec{
			CIDRPrefix: subnetCIDRPrefix,
		},
		DeviceTunnelNet: "192.168.99.0/24",
		Manager: devnet.ManagerSpec{
			ServiceabilityProgramKeypairPath: serviceabilityProgramKeypairPath,
		},
		Funder: devnet.FunderSpec{
			Verbose:       true,
			MinBalanceSOL: minBalanceSOL,
			TopUpSOL:      topUpSOL,
			Interval:      3 * time.Second,
		},
	}, log, dockerClient, subnetAllocator)
	require.NoError(t, err)
	destroyOnCleanup(t, dn)

	log.Debug("==> Starting containernet")
	err = dn.Start(t.Context(), nil)
	require.NoError(t, err)

	t.Cleanup(func() {
		if !t.Failed() {
			return
		}
		ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
		defer cancel()

		var buf strings.Builder
		fmt.Fprintf(&buf, "\n=== GEOPROBE RESULT-DEST DIAGNOSTIC DUMP (deploy=%s) ===\n", deployID)
		for code, device := range dn.Devices {
			for _, cmd := range []struct {
				label   string
				command []string
			}{
				{"doublezero-telemetry log (last 200 lines)", []string{"tail", "-200", "/var/log/agents-latest/doublezero-telemetry"}},
			} {
				output, err := device.Exec(ctx, cmd.command)
				if err != nil {
					fmt.Fprintf(&buf, "\n--- Device %s: %s (ERROR: %v)\n", code, cmd.label, err)
				} else {
					fmt.Fprintf(&buf, "\n--- Device %s: %s\n%s", code, cmd.label, string(output))
				}
			}
		}
		fmt.Fprintf(&buf, "\n=== GEOPROBE RESULT-DEST DIAGNOSTIC DUMP END ===\n")
		fmt.Fprint(os.Stderr, buf.String())
	})

	linkNetwork := devnet.NewMiscNetwork(dn, log, "ams-dz01:ams-dz02")
	_, err = linkNetwork.CreateIfNotExists(t.Context())
	require.NoError(t, err)

	// Add 2 devices in parallel.
	var (
		dz1TelemetryKeypairPK solana.PublicKey
		dz2TelemetryKeypairPK solana.PublicKey
	)

	var wg sync.WaitGroup
	wg.Add(2)
	go func() {
		defer wg.Done()
		telemetryKeypair := solana.NewWallet().PrivateKey
		telemetryKeypairJSON, _ := json.Marshal(telemetryKeypair[:])
		telemetryKeypairPath := t.TempDir() + "/ams-dz01-telemetry-keypair.json"
		require.NoError(t, os.WriteFile(telemetryKeypairPath, telemetryKeypairJSON, 0600))
		dz1TelemetryKeypairPK = telemetryKeypair.PublicKey()

		_, err := dn.AddDevice(t.Context(), devnet.DeviceSpec{
			Code:                         "ams-dz01",
			Location:                     "ams",
			Exchange:                     "xams",
			MetricsPublisherPK:           dz1TelemetryKeypairPK.String(),
			CYOANetworkIPHostID:          8,
			CYOANetworkAllocatablePrefix: 29,
			Telemetry: devnet.DeviceTelemetrySpec{
				Enabled:              true,
				KeypairPath:          telemetryKeypairPath,
				TWAMPListenPort:      862,
				ProbeInterval:        2 * time.Second,
				SubmissionInterval:   5 * time.Second,
				PeersRefreshInterval: 5 * time.Second,
				Verbose:              true,
			},
			AdditionalNetworks: []string{linkNetwork.Name},
			Interfaces: map[string]string{
				"Ethernet2": "physical",
			},
		})
		require.NoError(t, err)
		requireEventuallyFunded(t, log, dn.Ledger.GetRPCClient(), dz1TelemetryKeypairPK, minBalanceSOL, "dz1 telemetry publisher")
	}()
	go func() {
		defer wg.Done()
		telemetryKeypair := solana.NewWallet().PrivateKey
		telemetryKeypairJSON, _ := json.Marshal(telemetryKeypair[:])
		telemetryKeypairPath := t.TempDir() + "/ams-dz02-telemetry-keypair.json"
		require.NoError(t, os.WriteFile(telemetryKeypairPath, telemetryKeypairJSON, 0600))
		dz2TelemetryKeypairPK = telemetryKeypair.PublicKey()

		_, err := dn.AddDevice(t.Context(), devnet.DeviceSpec{
			Code:                         "ams-dz02",
			Location:                     "ams",
			Exchange:                     "xams",
			MetricsPublisherPK:           dz2TelemetryKeypairPK.String(),
			CYOANetworkIPHostID:          16,
			CYOANetworkAllocatablePrefix: 29,
			Telemetry: devnet.DeviceTelemetrySpec{
				Enabled:              true,
				KeypairPath:          telemetryKeypairPath,
				TWAMPListenPort:      862,
				ProbeInterval:        2 * time.Second,
				SubmissionInterval:   5 * time.Second,
				PeersRefreshInterval: 5 * time.Second,
				Verbose:              true,
			},
			AdditionalNetworks: []string{linkNetwork.Name},
			Interfaces: map[string]string{
				"Ethernet2": "physical",
			},
		})
		require.NoError(t, err)
		requireEventuallyFunded(t, log, dn.Ledger.GetRPCClient(), dz2TelemetryKeypairPK, minBalanceSOL, "dz2 telemetry publisher")
	}()
	wg.Wait()

	_ = dz2TelemetryKeypairPK // dz2 exists to form a link pair; not directly used below.

	dz1 := dn.Devices["ams-dz01"]
	require.NotNil(t, dz1)

	geoprobeHostID := uint32(32)
	geoprobeIP, err := netutil.DeriveIPFromCIDR(dn.CYOANetwork.SubnetCIDR, geoprobeHostID)
	require.NoError(t, err)
	geoprobeIPStr := geoprobeIP.To4().String()

	exchangePK := getExchangePK(t, dn, "xams")

	dz1DevicePK := dz1.ID
	require.NotEmpty(t, dz1DevicePK)

	log.Debug("==> Creating geoprobe onchain")
	geoprobeAccountPK := createGeoprobeOnchain(t, dn, "geoprobe1", exchangePK, geoprobeIPStr, dz1TelemetryKeypairPK.String())

	log.Debug("==> Adding dz1 as geoprobe parent")
	addGeoprobeParent(t, dn, "geoprobe1", dz1DevicePK)

	// Measurement target: geoprobe-target container that the agent probes via TWAMP.
	measurementHostID := uint32(40)
	measurementIP, err := netutil.DeriveIPFromCIDR(dn.CYOANetwork.SubnetCIDR, measurementHostID)
	require.NoError(t, err)
	measurementIPStr := measurementIP.To4().String()

	// Result destination: separate geoprobe-target container that receives the composite offset.
	resultDestHostID := uint32(48)
	resultDestIP, err := netutil.DeriveIPFromCIDR(dn.CYOANetwork.SubnetCIDR, resultDestHostID)
	require.NoError(t, err)
	resultDestIPStr := resultDestIP.To4().String()

	log.Debug("==> Starting measurement target container", "ip", measurementIPStr)
	_ = startGeoprobeTarget(t, log, dn, measurementIPStr, &geoprobeTargetOpts{
		nameSuffix: "measurement-target",
	})

	log.Debug("==> Starting result destination container", "ip", resultDestIPStr)
	resultDestContainerID := startGeoprobeTarget(t, log, dn, resultDestIPStr, &geoprobeTargetOpts{
		nameSuffix: "result-dest",
	})

	// Create a GeolocationUser with an outbound target pointing at the measurement container.
	tokenAccount := solana.NewWallet().PublicKey().String()
	log.Debug("==> Creating GeolocationUser onchain")
	createGeolocationUser(t, dn, "geo-user-01", tokenAccount)
	updateGeolocationUserPayment(t, dn, "geo-user-01", "paid")

	log.Debug("==> Adding outbound target (measurement)")
	addGeolocationOutboundTarget(t, dn, "geo-user-01", measurementIPStr, 8923, "geoprobe1")

	// Set result destination to the separate container — offsets should land here, not
	// at the measurement target.
	log.Debug("==> Setting result destination", "destination", resultDestIPStr+":8923")
	setGeolocationUserResultDestination(t, dn, "geo-user-01", resultDestIPStr+":8923")

	// Start agent — it will discover the target and result destination from onchain state.
	log.Debug("==> Starting geoprobe agent")
	_ = startGeoprobeAgent(t, log, dn, geoprobeIPStr, geoprobeAccountPK,
		dn.Manager.GeolocationProgramID, dn.Manager.ServiceabilityProgramID,
		&geoprobeAgentOpts{
			probeInterval: 5 * time.Second,
		})

	// --- Outbound flow with result destination ---
	// Wait for dz1's telemetry agent to discover the geoprobe and successfully probe it.
	log.Debug("==> Waiting for geoprobe discovery and successful measurement")
	waitForGeoprobeSuccess(t, dz1, geoprobeIPStr, 180*time.Second)

	// Wait for the result destination container (not the measurement target) to receive
	// the composite offset. This proves the offset was routed to the alternate address.
	log.Debug("==> Waiting for result destination to receive composite offset")
	waitForTargetOffsetReceived(t, resultDestContainerID, 120*time.Second)
	log.Debug("==> Result destination received valid composite offset — routing verified")
}
