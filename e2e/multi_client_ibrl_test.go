//go:build e2e

package e2e_test

import (
	"errors"
	"fmt"
	"log/slog"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/malbeclabs/doublezero/e2e/internal/devnet"
	"github.com/malbeclabs/doublezero/e2e/internal/docker"
	"github.com/malbeclabs/doublezero/e2e/internal/random"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

const (
	routeLivenessPort = 44880
)

func TestE2E_MultiClientIBRL(t *testing.T) {
	t.Parallel()

	deployID := "dz-e2e-" + t.Name() + "-" + random.ShortID()
	log := newTestLoggerForTest(t)

	currentDir, err := os.Getwd()
	require.NoError(t, err)
	serviceabilityProgramKeypairPath := filepath.Join(currentDir, "data", "serviceability-program-keypair.json")

	dn, err := devnet.New(devnet.DevnetSpec{
		DeployID:  deployID,
		DeployDir: t.TempDir(),

		CYOANetwork: devnet.CYOANetworkSpec{
			CIDRPrefix: subnetCIDRPrefix,
		},
		Manager: devnet.ManagerSpec{
			ServiceabilityProgramKeypairPath: serviceabilityProgramKeypairPath,
		},
	}, log, dockerClient, subnetAllocator)
	require.NoError(t, err)
	destroyOnCleanup(t, dn)

	log.Debug("==> Starting devnet")
	err = dn.Start(t.Context(), nil)
	require.NoError(t, err)
	log.Debug("--> Devnet started")

	linkNetwork := devnet.NewMiscNetwork(dn, log, "la2-dz01:ewr1-dz01")
	_, err = linkNetwork.CreateIfNotExists(t.Context())
	require.NoError(t, err)

	var wg sync.WaitGroup
	deviceCode1 := "la2-dz01"
	deviceCode2 := "ewr1-dz01"
	var devicePK1, devicePK2 string

	wg.Add(1)
	go func() {
		defer wg.Done()

		// Add la2-dz01 device in xlax exchange.
		device1, err := dn.AddDevice(t.Context(), devnet.DeviceSpec{
			Code:     deviceCode1,
			Location: "lax",
			Exchange: "xlax",
			// .8/29 has network address .8, allocatable up to .14, and broadcast .15
			CYOANetworkIPHostID:          8,
			CYOANetworkAllocatablePrefix: 29,
			AdditionalNetworks:           []string{linkNetwork.Name},
			Interfaces: map[string]string{
				"Ethernet2": "physical",
			},
			LoopbackInterfaces: map[string]string{
				"Loopback255": "vpnv4",
				"Loopback256": "ipv4",
			},
		})
		require.NoError(t, err)
		devicePK1 = device1.ID
		log.Debug("--> Device1 added", "deviceCode", deviceCode1, "devicePK", devicePK1)
	}()

	wg.Add(1)
	go func() {
		defer wg.Done()

		// Add ewr1-dz01 device in xewr exchange.
		device2, err := dn.AddDevice(t.Context(), devnet.DeviceSpec{
			Code:     deviceCode2,
			Location: "ewr",
			Exchange: "xewr",
			// .16/29 has network address .16, allocatable up to .22, and broadcast .23
			CYOANetworkIPHostID:          16,
			CYOANetworkAllocatablePrefix: 29,
			AdditionalNetworks:           []string{linkNetwork.Name},
			Interfaces: map[string]string{
				"Ethernet2": "physical",
			},
			LoopbackInterfaces: map[string]string{
				"Loopback255": "vpnv4",
				"Loopback256": "ipv4",
			},
		})
		require.NoError(t, err)
		devicePK2 = device2.ID
		log.Debug("--> Device2 added", "deviceCode", deviceCode2, "devicePK", devicePK2)
	}()

	// Wait for devices to be added.
	wg.Wait()

	// Wait for devices to exist onchain.
	log.Debug("==> Waiting for devices to exist onchain")
	serviceabilityClient, err := dn.Ledger.GetServiceabilityClient()
	require.NoError(t, err)
	require.Eventually(t, func() bool {
		data, err := serviceabilityClient.GetProgramData(t.Context())
		require.NoError(t, err)
		return len(data.Devices) == 2
	}, 30*time.Second, 1*time.Second)
	log.Debug("--> Devices exist onchain", "deviceCode1", deviceCode1, "devicePK1", devicePK1, "deviceCode2", deviceCode2, "devicePK2", devicePK2)

	log.Debug("==> Creating link onchain")
	_, err = dn.Manager.Exec(t.Context(), []string{"bash", "-c", "doublezero link create wan --code \"la2-dz01:ewr1-dz01\" --contributor co01 --side-a la2-dz01 --side-a-interface Ethernet2 --side-z ewr1-dz01 --side-z-interface Ethernet2 --bandwidth \"10 Gbps\" --delay-ms 40 --jitter-ms 3 --desired-status activated"})
	require.NoError(t, err)
	log.Debug("--> Link created onchain")

	// Add client1.
	log.Debug("==> Adding client1")
	client1, err := dn.AddClient(t.Context(), devnet.ClientSpec{
		CYOANetworkIPHostID:       100,
		RouteLivenessEnableActive: true,
		RouteLivenessBackoffMax:   3 * time.Second,
	})
	require.NoError(t, err)
	log.Debug("--> Client1 added", "client1Pubkey", client1.Pubkey, "client1IP", client1.CYOANetworkIP)

	// Add client2.
	log.Debug("==> Adding client2")
	client2, err := dn.AddClient(t.Context(), devnet.ClientSpec{
		CYOANetworkIPHostID:        110,
		RouteLivenessEnablePassive: true, // route liveness in passive mode for this client
		RouteLivenessBackoffMax:    3 * time.Second,
	})
	require.NoError(t, err)
	log.Debug("--> Client2 added", "client2Pubkey", client2.Pubkey, "client2IP", client2.CYOANetworkIP)

	// Add client3.
	log.Debug("==> Adding client3")
	client3, err := dn.AddClient(t.Context(), devnet.ClientSpec{
		CYOANetworkIPHostID:       120,
		RouteLivenessEnableActive: true, //
		RouteLivenessBackoffMax:   3 * time.Second,
	})
	require.NoError(t, err)
	log.Debug("--> Client3 added", "client3Pubkey", client3.Pubkey, "client3IP", client3.CYOANetworkIP)

	// Add client4.
	log.Debug("==> Adding client4")
	client4, err := dn.AddClient(t.Context(), devnet.ClientSpec{
		CYOANetworkIPHostID:        130,
		RouteLivenessEnablePassive: false, // route liveness subsystem is disabled for this client
		RouteLivenessEnableActive:  false,
	})
	require.NoError(t, err)
	log.Debug("--> Client4 added", "client4Pubkey", client4.Pubkey, "client4IP", client4.CYOANetworkIP)

	// Wait for client latency results.
	log.Debug("==> Waiting for client latency results")
	err = client1.WaitForLatencyResults(t.Context(), devicePK1, 90*time.Second)
	require.NoError(t, err)
	err = client2.WaitForLatencyResults(t.Context(), devicePK2, 90*time.Second)
	require.NoError(t, err)
	err = client3.WaitForLatencyResults(t.Context(), devicePK2, 90*time.Second)
	require.NoError(t, err)
	err = client4.WaitForLatencyResults(t.Context(), devicePK2, 90*time.Second)
	require.NoError(t, err)
	log.Debug("--> Finished waiting for client latency results")

	log.Debug("==> Add clients to user Access Pass")
	_, err = dn.Manager.Exec(t.Context(), []string{"bash", "-c", "doublezero access-pass set --accesspass-type prepaid --client-ip " + client1.CYOANetworkIP + " --user-payer " + client1.Pubkey})
	require.NoError(t, err)
	_, err = dn.Manager.Exec(t.Context(), []string{"bash", "-c", "doublezero access-pass set --accesspass-type prepaid --client-ip " + client2.CYOANetworkIP + " --user-payer " + client2.Pubkey})
	require.NoError(t, err)
	_, err = dn.Manager.Exec(t.Context(), []string{"bash", "-c", "doublezero access-pass set --accesspass-type prepaid --client-ip " + client3.CYOANetworkIP + " --user-payer " + client3.Pubkey})
	require.NoError(t, err)
	_, err = dn.Manager.Exec(t.Context(), []string{"bash", "-c", "doublezero access-pass set --accesspass-type prepaid --client-ip " + client4.CYOANetworkIP + " --user-payer " + client4.Pubkey})
	require.NoError(t, err)
	log.Debug("--> Clients added to user Access Pass")

	// Run IBRL workflow test.
	runMultiClientIBRLWorkflowTest(t, log, dn, client1, client2, client3, client4, deviceCode1, deviceCode2)
}

func runMultiClientIBRLWorkflowTest(t *testing.T, log *slog.Logger, dn *devnet.Devnet, client1 *devnet.Client, client2 *devnet.Client, client3 *devnet.Client, client4 *devnet.Client, deviceCode1 string, deviceCode2 string) {
	// Check that the clients are disconnected and do not have a DZ IP allocated.
	log.Debug("==> Checking that the clients are disconnected and do not have a DZ IP allocated")
	status, err := client1.GetTunnelStatus(t.Context())
	require.NoError(t, err)
	require.Len(t, status, 1, status)
	require.Nil(t, status[0].DoubleZeroIP, status)
	require.Equal(t, devnet.ClientSessionStatusDisconnected, status[0].DoubleZeroStatus.SessionStatus)
	status, err = client2.GetTunnelStatus(t.Context())
	require.NoError(t, err)
	require.Len(t, status, 1, status)
	require.Nil(t, status[0].DoubleZeroIP, status)
	require.Equal(t, devnet.ClientSessionStatusDisconnected, status[0].DoubleZeroStatus.SessionStatus)
	status, err = client3.GetTunnelStatus(t.Context())
	require.NoError(t, err)
	require.Len(t, status, 1, status)
	require.Nil(t, status[0].DoubleZeroIP, status)
	require.Equal(t, devnet.ClientSessionStatusDisconnected, status[0].DoubleZeroStatus.SessionStatus)
	status, err = client4.GetTunnelStatus(t.Context())
	require.NoError(t, err)
	require.Len(t, status, 1, status)
	require.Nil(t, status[0].DoubleZeroIP, status)
	require.Equal(t, devnet.ClientSessionStatusDisconnected, status[0].DoubleZeroStatus.SessionStatus)
	log.Debug("--> Confirmed clients are disconnected and do not have a DZ IP allocated")

	// Connect client1 in IBRL mode to device1 (xlax exchange).
	log.Debug("==> Connecting client1 in IBRL mode to device1")
	_, err = client1.Exec(t.Context(), []string{"doublezero", "connect", "ibrl", "--client-ip", client1.CYOANetworkIP, "--device", deviceCode1})
	require.NoError(t, err)
	log.Debug("--> Client1 connected in IBRL mode to device1")

	// Connect client2 in IBRL mode to device2 (xewr exchange).
	log.Debug("==> Connecting client2 in IBRL mode to device2")
	_, err = client2.Exec(t.Context(), []string{"doublezero", "connect", "ibrl", "--client-ip", client2.CYOANetworkIP, "--device", deviceCode2})
	require.NoError(t, err)
	log.Debug("--> Client2 connected in IBRL mode to device2")

	// Connect client3 in IBRL mode to device2 (xewr exchange).
	log.Debug("==> Connecting client3 in IBRL mode to device2")
	_, err = client3.Exec(t.Context(), []string{"doublezero", "connect", "ibrl", "--client-ip", client3.CYOANetworkIP, "--device", deviceCode2})
	require.NoError(t, err)
	log.Debug("--> Client3 connected in IBRL mode to device2")

	// Connect client4 in IBRL mode to device2 (xewr exchange).
	log.Debug("==> Connecting client4 in IBRL mode to device2")
	_, err = client4.Exec(t.Context(), []string{"doublezero", "connect", "ibrl", "--client-ip", client4.CYOANetworkIP, "--device", deviceCode2})
	require.NoError(t, err)
	log.Debug("--> Client4 connected in IBRL mode to device2")

	// Wait for all clients to be connected.
	log.Debug("==> Waiting for all clients to be connected")
	err = client1.WaitForTunnelUp(t.Context(), 90*time.Second)
	require.NoError(t, err)
	err = client2.WaitForTunnelUp(t.Context(), 90*time.Second)
	require.NoError(t, err)
	err = client3.WaitForTunnelUp(t.Context(), 90*time.Second)
	require.NoError(t, err)
	err = client4.WaitForTunnelUp(t.Context(), 90*time.Second)
	require.NoError(t, err)
	log.Debug("--> All clients connected")

	// Check that the clients have a DZ IP equal to their client IP when not configured to use an allocated IP.
	log.Debug("==> Checking that the clients have a DZ IP as public IP when not configured to use an allocated IP")
	status, err = client1.GetTunnelStatus(t.Context())
	require.Len(t, status, 1)
	client1DZIP := status[0].DoubleZeroIP.String()
	require.NoError(t, err)
	require.Equal(t, client1.CYOANetworkIP, client1DZIP)
	status, err = client2.GetTunnelStatus(t.Context())
	require.Len(t, status, 1)
	client2DZIP := status[0].DoubleZeroIP.String()
	require.NoError(t, err)
	require.Equal(t, client2.CYOANetworkIP, client2DZIP)
	status, err = client3.GetTunnelStatus(t.Context())
	require.Len(t, status, 1)
	client3DZIP := status[0].DoubleZeroIP.String()
	require.NoError(t, err)
	require.Equal(t, client3.CYOANetworkIP, client3DZIP)
	status, err = client4.GetTunnelStatus(t.Context())
	require.Len(t, status, 1)
	client4DZIP := status[0].DoubleZeroIP.String()
	require.NoError(t, err)
	require.Equal(t, client4.CYOANetworkIP, client4DZIP)
	log.Debug("--> Clients have a DZ IP as public IP when not configured to use an allocated IP")

	// Wait for cross-exchange routes to propagate via iBGP between devices.
	log.Debug("==> Waiting for cross-exchange routes to propagate via iBGP")
	require.Eventually(t, func() bool {
		output, err := dn.Devices[deviceCode1].Exec(t.Context(), []string{"bash", "-c", fmt.Sprintf("Cli -c \"show ip route vrf vrf1 %s/32\"", client2DZIP)})
		if err != nil {
			return false
		}
		return strings.Contains(string(output), client2DZIP)
	}, 90*time.Second, 1*time.Second, "device1 should have route to client2 via iBGP")
	require.Eventually(t, func() bool {
		output, err := dn.Devices[deviceCode2].Exec(t.Context(), []string{"bash", "-c", fmt.Sprintf("Cli -c \"show ip route vrf vrf1 %s/32\"", client1DZIP)})
		if err != nil {
			return false
		}
		return strings.Contains(string(output), client1DZIP)
	}, 90*time.Second, 1*time.Second, "device2 should have route to client1 via iBGP")
	log.Debug("--> Cross-exchange routes have propagated via iBGP")

	// Check that the clients have routes to each other.
	log.Debug("==> Checking that the clients have routes to each other")

	// Client1 (on DZD1) should have routes to client2 (on DZD2) and client3 (on DZD2).
	log.Debug("--> Client1 (on DZD1) should have routes to client2 (on DZD2) and client3 (on DZD2)")
	requireClientHasRoutes(t, log, "client1", client1, 60*time.Second, 1*time.Second, client2DZIP, client3DZIP)

	// Client2 (on DZD2) should have routes to client1 (on DZD1) only.
	log.Debug("--> Client2 (on DZD2) should have routes to client1 (on DZD1) only")
	requireClientHasRoutes(t, log, "client2", client2, 120*time.Second, 5*time.Second, client1DZIP)

	// Client3 (on DZD2) should have routes to client1 (on DZD1) only.
	log.Debug("--> Client3 (on DZD2) should have routes to client1 (on DZD1) only")
	requireClientHasRoutes(t, log, "client3", client3, 120*time.Second, 5*time.Second, client1DZIP)

	// Client2 (on DZD2) should not have routes to client3 (on DZD2).
	log.Debug("--> Client2 (on DZD2) should not have routes to client3 (on DZD2)")
	require.Never(t, func() bool {
		output, err := client2.Exec(t.Context(), []string{"ip", "r", "list", "dev", "doublezero0"})
		if err != nil {
			t.Logf("error listing routes on client2: %v", err)
			return false
		}
		return strings.Contains(string(output), client3DZIP)
	}, 1*time.Second, 100*time.Millisecond, "client2 should not have route to client3")

	// Client3 (on DZD2) should not have routes to client2 (on DZD2).
	log.Debug("--> Client3 (on DZD2) should not have routes to client2 (on DZD2)")
	require.Never(t, func() bool {
		output, err := client3.Exec(t.Context(), []string{"ip", "r", "list", "dev", "doublezero0"})
		if err != nil {
			t.Logf("error listing routes on client3: %v", err)
			return false
		}
		return strings.Contains(string(output), client2DZIP)
	}, 1*time.Second, 100*time.Millisecond, "client3 should not have route to client2")

	// Client4 (on DZD2) should have route to client1 (on DZD1).
	log.Debug("--> Client4 (on DZD2) should have route to client1 (on DZD1)")
	requireClientHasRoutes(t, log, "client4", client4, 120*time.Second, 5*time.Second, client1DZIP)

	log.Debug("--> Clients have routes to each other")

	// Check that the clients can reach each other via their DZ IPs, via ping.
	log.Debug("==> Checking that the clients can reach each other via their DZ IPs")

	// Client1 can reach client2 and client3 over doublezero0 interface.
	_, err = client1.Exec(t.Context(), []string{"ping", "-I", "doublezero0", "-c", "3", client2DZIP, "-W", "1"})
	require.NoError(t, err)
	_, err = client1.Exec(t.Context(), []string{"ping", "-I", "doublezero0", "-c", "3", client3DZIP, "-W", "1"})
	require.NoError(t, err)

	// Client2 can reach client1 over doublezero0 interface.
	_, err = client2.Exec(t.Context(), []string{"ping", "-I", "doublezero0", "-c", "3", client1DZIP, "-W", "1"})
	require.NoError(t, err)
	// Client2 cannot reach client3 over doublezero0 interface.
	_, err = client2.Exec(t.Context(), []string{"ping", "-I", "doublezero0", "-c", "3", client3DZIP, "-W", "1"}, docker.NoPrintOnError())
	require.Error(t, err)

	// Client3 can reach client1 over doublezero0 interface.
	_, err = client3.Exec(t.Context(), []string{"ping", "-I", "doublezero0", "-c", "3", client1DZIP, "-W", "1"})
	require.NoError(t, err)
	// Client3 cannot reach client2 over doublezero0 interface.
	_, err = client3.Exec(t.Context(), []string{"ping", "-I", "doublezero0", "-c", "3", client2DZIP, "-W", "1"}, docker.NoPrintOnError())
	require.Error(t, err)

	// Client4 cannot reach client1 over doublezero0 interface, since client1 does not have a route to client4 and so replies over eth0/1.
	_, err = client4.Exec(t.Context(), []string{"ping", "-I", "doublezero0", "-c", "3", client1DZIP, "-W", "1"}, docker.NoPrintOnError())
	require.Error(t, err)

	// Client1 can reach client2 and client3 without specifying the interface.
	_, err = client1.Exec(t.Context(), []string{"ping", "-c", "3", client2DZIP, "-W", "1"})
	require.NoError(t, err)
	_, err = client1.Exec(t.Context(), []string{"ping", "-c", "3", client3DZIP, "-W", "1"})
	require.NoError(t, err)

	// Client2 can reach client1 and client3 without specifying the interface.
	_, err = client2.Exec(t.Context(), []string{"ping", "-c", "3", client1DZIP, "-W", "1"})
	require.NoError(t, err)
	_, err = client2.Exec(t.Context(), []string{"ping", "-c", "3", client3DZIP, "-W", "1"})
	require.NoError(t, err)

	// Client3 can reach client1 and client2 without specifying the interface.
	_, err = client3.Exec(t.Context(), []string{"ping", "-c", "3", client1DZIP, "-W", "1"})
	require.NoError(t, err)
	_, err = client3.Exec(t.Context(), []string{"ping", "-c", "3", client2DZIP, "-W", "1"})
	require.NoError(t, err)

	// Client4 can reach client1, client2, and client3 without specifying the interface.
	_, err = client4.Exec(t.Context(), []string{"ping", "-c", "3", client1DZIP, "-W", "1"})
	require.NoError(t, err)
	_, err = client4.Exec(t.Context(), []string{"ping", "-c", "3", client2DZIP, "-W", "1"})
	require.NoError(t, err)
	_, err = client4.Exec(t.Context(), []string{"ping", "-c", "3", client3DZIP, "-W", "1"})
	require.NoError(t, err)

	log.Debug("--> Clients can reach each other via their DZ IPs")

	// Disconnect client1.
	log.Debug("==> Disconnecting client1 from IBRL")
	_, err = client1.Exec(t.Context(), []string{"doublezero", "disconnect", "--client-ip", client1.CYOANetworkIP})
	require.NoError(t, err)
	log.Debug("--> Client1 disconnected from IBRL")

	// Disconnect client2.
	log.Debug("==> Disconnecting client2 from IBRL")
	_, err = client2.Exec(t.Context(), []string{"doublezero", "disconnect", "--client-ip", client2.CYOANetworkIP})
	require.NoError(t, err)
	log.Debug("--> Client2 disconnected from IBRL")

	// Disconnect client3.
	log.Debug("==> Disconnecting client3 from IBRL")
	_, err = client3.Exec(t.Context(), []string{"doublezero", "disconnect", "--client-ip", client3.CYOANetworkIP})
	require.NoError(t, err)
	log.Debug("--> Client3 disconnected from IBRL")

	// Disconnect client4.
	log.Debug("==> Disconnecting client4 from IBRL")
	_, err = client4.Exec(t.Context(), []string{"doublezero", "disconnect", "--client-ip", client4.CYOANetworkIP})
	require.NoError(t, err)
	log.Debug("--> Client4 disconnected from IBRL")

	// Wait for users to be deleted onchain.
	log.Debug("==> Waiting for users to be deleted onchain")
	serviceabilityClient, err := dn.Ledger.GetServiceabilityClient()
	require.NoError(t, err)
	require.Eventually(t, func() bool {
		data, err := serviceabilityClient.GetProgramData(t.Context())
		require.NoError(t, err)
		return len(data.Users) == 0
	}, 30*time.Second, 1*time.Second)
	log.Debug("--> Users deleted onchain")

	// Check that the clients are eventually disconnected and do not have a DZ IP allocated.
	log.Debug("==> Checking that the clients are eventually disconnected and do not have a DZ IP allocated")
	err = client1.WaitForTunnelDisconnected(t.Context(), 60*time.Second)
	require.NoError(t, err)
	err = client2.WaitForTunnelDisconnected(t.Context(), 60*time.Second)
	require.NoError(t, err)
	err = client3.WaitForTunnelDisconnected(t.Context(), 60*time.Second)
	require.NoError(t, err)
	err = client4.WaitForTunnelDisconnected(t.Context(), 60*time.Second)
	require.NoError(t, err)
	status, err = client1.GetTunnelStatus(t.Context())
	require.NoError(t, err)
	require.Len(t, status, 1, status)
	require.Nil(t, status[0].DoubleZeroIP, status)
	status, err = client2.GetTunnelStatus(t.Context())
	require.NoError(t, err)
	require.Len(t, status, 1, status)
	require.Nil(t, status[0].DoubleZeroIP, status)
	status, err = client3.GetTunnelStatus(t.Context())
	require.NoError(t, err)
	require.Len(t, status, 1, status)
	require.Nil(t, status[0].DoubleZeroIP, status)
	status, err = client4.GetTunnelStatus(t.Context())
	require.NoError(t, err)
	require.Len(t, status, 1, status)
	require.Nil(t, status[0].DoubleZeroIP, status)
	require.Equal(t, devnet.ClientSessionStatusDisconnected, status[0].DoubleZeroStatus.SessionStatus)
	log.Debug("--> Confirmed clients are disconnected and do not have a DZ IP allocated")
}

func blockUDPLiveness(t *testing.T, c *devnet.Client) {
	t.Helper()
	cmd := []string{"iptables", "-A", "INPUT", "-p", "udp", "--dport", strconv.Itoa(routeLivenessPort), "-j", "DROP"}
	_, err := c.Exec(t.Context(), cmd)
	require.NoError(t, err)
}

func unblockUDPLiveness(t *testing.T, c *devnet.Client) {
	t.Helper()
	cmd := []string{"iptables", "-D", "INPUT", "-p", "udp", "--dport", strconv.Itoa(routeLivenessPort), "-j", "DROP"}
	_, err := c.Exec(t.Context(), cmd)
	require.NoError(t, err)
}

func hasRoute(t *testing.T, from *devnet.Client, ip string) (bool, error) {
	t.Helper()
	out, err := from.Exec(t.Context(), []string{"ip", "r", "list", "dev", "doublezero0"})
	if err != nil {
		return false, err
	}
	return strings.Contains(string(out), ip), nil
}

// requireEventuallyRoute asserts that a route to ip is present (want=true) or absent
// (want=false) in name's doublezero0 route table within the timeout, dumping diagnostics
// and failing the test on timeout.
//
// msg/args follow the fmt.Sprintf convention (testify's msgAndArgs style) so callers can
// render loop counters such as the liveness matrix pass number. Passing a preformatted
// string with unrendered verbs would otherwise put a literal "pass %d" in the CI log.
func requireEventuallyRoute(t *testing.T, log *slog.Logger, from *devnet.Client, name string, ip string, want bool, wait, tick time.Duration, msg string, args ...any) {
	t.Helper()
	desc := fmt.Sprintf("%s (%s route to %s, want present=%v)", fmt.Sprintf(msg, args...), name, ip, want)
	ok := assert.Eventually(t, func() bool {
		has, err := hasRoute(t, from, ip)
		if err != nil {
			t.Logf("hasRoute error (will retry): %v", err)
			return false
		}
		return has == want
	}, wait, tick, "%s", desc)
	if ok {
		return
	}
	dumpClientRouteDiag(t, log, name, from, ip)
	t.Fatalf("%s", desc)
}

func requireUDPLivenessOnDZ0(t *testing.T, c *devnet.Client, host string, msg string) {
	t.Helper()
	// A capture can miss probes that the daemon sent, so retry before failing.
	deadline := time.Now().Add(30 * time.Second)
	for {
		n, out, err := udpLivenessCaptureCount(t, c, "doublezero0", host, 5*time.Second, 1)
		require.NoError(t, err)
		if n > 0 {
			return
		}
		t.Logf("%s: no liveness packets captured in 5s, tcpdump output:\n%s", msg, out)
		if time.Now().After(deadline) {
			require.Fail(t, msg)
		}
	}
}

func requireNoUDPLivenessOnDZ0(t *testing.T, c *devnet.Client, host string, msg string) {
	t.Helper()
	n, _, err := udpLivenessCaptureCount(t, c, "doublezero0", host, 1*time.Second, 1)
	require.NoError(t, err)
	require.Equal(t, 0, n, msg)
}

func requireNoUDPLivenessOnEth01(t *testing.T, c *devnet.Client, host string, msg string) {
	t.Helper()
	n, _, err := udpLivenessCaptureCount(t, c, "eth0", host, 1*time.Second, 1)
	require.NoError(t, err)
	require.Equal(t, 0, n, msg)
	n, _, err = udpLivenessCaptureCount(t, c, "eth1", host, 1*time.Second, 1)
	require.NoError(t, err)
	require.Equal(t, 0, n, msg)
}

func udpLivenessCaptureCount(t *testing.T, c *devnet.Client, iface string, host string, duration time.Duration, stopAtPacketCount int) (int, string, error) {
	t.Helper()
	var iargs []string
	// We should only specify one interface at a time, or else the filters will not apply to them all.
	iargs = append(iargs, "-i", iface)
	// tshark reads the stderr of dumpcap as its control channel, so a libibverbs warning there stops the capture with 0 packets.
	// tcpdump prints the warning and keeps capturing. On SIGINT it prints the count and exits 0.
	cmd := fmt.Sprintf(`timeout -s INT --preserve-status %d tcpdump -n %s -c %d "udp port %d and host %s and not proto gre"`, int(duration.Seconds()), strings.Join(iargs, " "), stopAtPacketCount, routeLivenessPort, host)
	args := append([]string{"bash", "-lc"}, cmd)
	out, err := c.Exec(t.Context(), args)
	require.NoError(t, err)
	// Expect a line like: "9 packets captured" or "1 packet captured"
	s := string(out)
	for line := range strings.SplitSeq(s, "\n") {
		var idx int
		if strings.Contains(line, " packets captured") {
			idx = strings.LastIndex(line, " packets captured")
		} else if strings.Contains(line, " packet captured") {
			idx = strings.LastIndex(line, " packet captured")
		} else {
			continue
		}
		numStr := strings.TrimSpace(line[:idx])
		n, err := strconv.Atoi(numStr)
		require.NoError(t, err)
		return n, s, nil
	}
	return 0, s, errors.New("no capture count found in output")
}
