package manager

import (
	"context"
	"encoding/json"
	"fmt"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/google/go-cmp/cmp"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/api"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/bgp"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/latency"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/liveness"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/pim"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/routing"
	"github.com/malbeclabs/doublezero/smartcontract/sdk/go/serviceability"
	"github.com/mr-tron/base58"
	"github.com/prometheus/client_golang/prometheus/testutil"
)

// --- test mocks ---

type mockFetcher struct {
	mu    sync.Mutex
	data  *serviceability.ProgramData
	err   error
	calls int
}

func (m *mockFetcher) GetProgramData(_ context.Context) (*serviceability.ProgramData, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.calls++
	return m.data, m.err
}

func (m *mockFetcher) Calls() int {
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.calls
}

type mockNetlink struct {
	routes        []*routing.Route
	tunnelDeletes int
}

func (m *mockNetlink) TunnelAdd(*routing.Tunnel) error  { return nil }
func (m *mockNetlink) TunnelDown(*routing.Tunnel) error { return nil }
func (m *mockNetlink) TunnelDelete(*routing.Tunnel) error {
	m.tunnelDeletes++
	return nil
}
func (m *mockNetlink) TunnelAddrAdd(*routing.Tunnel, string, int) error { return nil }
func (m *mockNetlink) TunnelUp(*routing.Tunnel) error                   { return nil }
func (m *mockNetlink) RouteAdd(*routing.Route) error                    { return nil }
func (m *mockNetlink) RouteDelete(*routing.Route) error                 { return nil }
func (m *mockNetlink) RouteGet(net.IP) ([]*routing.Route, error)        { return m.routes, nil }
func (m *mockNetlink) RuleAdd(*routing.IPRule) error                    { return nil }
func (m *mockNetlink) RuleDel(*routing.IPRule) error                    { return nil }
func (m *mockNetlink) LinkSetRPFilter(string, int) error                { return nil }
func (m *mockNetlink) LinkDisableGRO(string) error                      { return nil }
func (m *mockNetlink) LinkDropGRE(string) error                         { return nil }
func (m *mockNetlink) RouteByProtocol(int) ([]*routing.Route, error) {
	return m.routes, nil
}

type mockBgpServer struct{}

func (m *mockBgpServer) Serve([]net.Listener) error                { return nil }
func (m *mockBgpServer) AddPeer(*bgp.PeerConfig, []bgp.NLRI) error { return nil }
func (m *mockBgpServer) DeletePeer(net.IP) error                   { return nil }
func (m *mockBgpServer) GetPeerStatus(net.IP) bgp.Session          { return bgp.Session{} }

type mockPIMServer struct{}

func (m *mockPIMServer) Start(pim.RawConner, string, net.IP, []net.IP) error { return nil }
func (m *mockPIMServer) UpdateGroups([]net.IP) error                         { return nil }
func (m *mockPIMServer) Close() error                                        { return nil }

type mockHeartbeatSender struct{}

func (m *mockHeartbeatSender) Start(string, net.IP, []net.IP, int, time.Duration) error {
	return nil
}
func (m *mockHeartbeatSender) UpdateGroups([]net.IP) error { return nil }
func (m *mockHeartbeatSender) Close() error                { return nil }

type mockRegisterSender struct {
	mu          sync.Mutex
	capturedRPs []net.IP
}

func (m *mockRegisterSender) Start(iface string, srcOverlay, innerSrc net.IP, groups []net.IP, rp net.IP, dport int, payload []byte, interval time.Duration) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.capturedRPs = append(m.capturedRPs, rp)
	return nil
}
func (m *mockRegisterSender) UpdateGroups([]net.IP) error { return nil }
func (m *mockRegisterSender) Close() error                { return nil }

type mockLatencyProvider struct {
	results []latency.LatencyResult
}

func (m *mockLatencyProvider) GetResultsCache() []latency.LatencyResult {
	return m.results
}

// --- test helpers ---

func newTestNLM(fetcher Fetcher, opts ...Option) *NetlinkManager {
	nl := &mockNetlink{}
	bgpSrv := &mockBgpServer{}
	pimSrv := &mockPIMServer{}
	hb := &mockHeartbeatSender{}
	reg := &mockRegisterSender{}
	return NewNetlinkManager(nl, bgpSrv, pimSrv, hb, reg, append([]Option{WithFetcher(fetcher)}, opts...)...)
}

func newTestNLMWithNetlink(nl routing.Netlinker, fetcher Fetcher, opts ...Option) *NetlinkManager {
	bgpSrv := &mockBgpServer{}
	pimSrv := &mockPIMServer{}
	hb := &mockHeartbeatSender{}
	reg := &mockRegisterSender{}
	return NewNetlinkManager(nl, bgpSrv, pimSrv, hb, reg, append([]Option{WithFetcher(fetcher)}, opts...)...)
}

// newTestNLMWithRegisterSender is like newTestNLM but returns the register
// mock so callers can inspect captured arguments.
func newTestNLMWithRegisterSender(fetcher Fetcher, opts ...Option) (*NetlinkManager, *mockRegisterSender) {
	nl := &mockNetlink{}
	bgpSrv := &mockBgpServer{}
	pimSrv := &mockPIMServer{}
	hb := &mockHeartbeatSender{}
	reg := &mockRegisterSender{}
	mgr := NewNetlinkManager(nl, bgpSrv, pimSrv, hb, reg, append([]Option{WithFetcher(fetcher)}, opts...)...)
	return mgr, reg
}

func testDevice(pk [32]byte, ip [4]uint8, prefixes [][5]uint8) serviceability.Device {
	return serviceability.Device{
		PubKey:     pk,
		PublicIp:   ip,
		DzPrefixes: prefixes,
	}
}

func testUser(clientIP [4]uint8, devicePK [32]byte, userType serviceability.UserUserType, status serviceability.UserStatus) serviceability.User {
	return serviceability.User{
		ClientIp:     clientIP,
		DevicePubKey: devicePK,
		UserType:     userType,
		Status:       status,
		DzIp:         [4]uint8{10, 0, 0, 1},
		TunnelNet:    [5]uint8{10, 1, 0, 0, 31},
	}
}

func testGlobalConfig() *serviceability.GlobalConfig {
	return &serviceability.GlobalConfig{
		LocalASN:  65000,
		RemoteASN: 65001,
	}
}

// --- reconcile tests ---

func TestReconcile_ProvisionUnicast(t *testing.T) {
	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.UnicastService == nil {
		t.Fatal("expected unicast service to be provisioned")
	}
	pr := n.UnicastService.ProvisionRequest()
	if pr.UserType != api.UserTypeIBRL {
		t.Fatalf("expected UserTypeIBRL, got %v", pr.UserType)
	}
	if !pr.TunnelDst.Equal(net.IPv4(5, 6, 7, 8)) {
		t.Fatalf("expected tunnel dst 5.6.7.8, got %v", pr.TunnelDst)
	}
	if pr.BgpLocalAsn != 65000 {
		t.Fatalf("expected bgp local asn 65000, got %d", pr.BgpLocalAsn)
	}
}

func TestReconcile_ProvisionUnicast_WithTunnelEndpoint(t *testing.T) {
	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	user := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)
	user.TunnelEndpoint = [4]uint8{10, 0, 0, 99}

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{user},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.UnicastService == nil {
		t.Fatal("expected unicast service to be provisioned")
	}
	pr := n.UnicastService.ProvisionRequest()
	if !pr.TunnelDst.Equal(net.IPv4(10, 0, 0, 99)) {
		t.Fatalf("expected tunnel dst 10.0.0.99 (from TunnelEndpoint), got %v", pr.TunnelDst)
	}
}

func TestReconcile_RemoveUnicast(t *testing.T) {
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Users:        []serviceability.User{}, // no matching users
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	// Pre-provision a unicast service so reconcile will remove it
	provisionUnicast(t, n)

	n.reconcile(context.Background())

	if n.UnicastService != nil {
		t.Fatal("expected unicast service to be removed")
	}
}

func TestReconcile_NoopWhenAlreadyProvisioned(t *testing.T) {
	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, nil)},
			Users:        []serviceability.User{testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	// Let the reconciler do the initial provision so state matches.
	n.reconcile(context.Background())
	origSvc := n.UnicastService
	if origSvc == nil {
		t.Fatal("expected unicast service to be provisioned")
	}

	// Second reconcile with identical state — service should be unchanged.
	n.reconcile(context.Background())

	if n.UnicastService != origSvc {
		t.Fatal("expected service to remain unchanged (noop)")
	}
}

func TestReconcile_NoopWhenNoMatchingUsers(t *testing.T) {
	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, nil)},
			Users:        []serviceability.User{testUser([4]uint8{9, 9, 9, 9}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.UnicastService != nil {
		t.Fatal("expected no unicast service")
	}
	if n.MulticastService != nil {
		t.Fatal("expected no multicast service")
	}
}

func TestReconcile_IgnoresNonActivatedStatuses(t *testing.T) {
	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	statuses := []serviceability.UserStatus{
		serviceability.UserStatusPendingDeprecated,
		serviceability.UserStatusSuspendedDeprecated,
		serviceability.UserStatusDeleted,
		serviceability.UserStatusRejectedDeprecated,
		serviceability.UserStatusPendingBanDeprecated,
		serviceability.UserStatusBanned,
		serviceability.UserStatusUpdatingDeprecated,
	}

	for _, status := range statuses {
		fetcher := &mockFetcher{
			data: &serviceability.ProgramData{
				GlobalConfig: testGlobalConfig(),
				Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, nil)},
				Users:        []serviceability.User{testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, status)},
			},
		}

		n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
		n.reconcile(context.Background())

		if n.UnicastService != nil {
			t.Fatalf("status %d: expected no provision", status)
		}
	}
}

func TestReconcile_ProvisionMulticast(t *testing.T) {
	devicePK := [32]byte{1}
	mcastGroupPK := [32]byte{2}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	user := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
	user.Subscribers = [][32]uint8{mcastGroupPK}

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig:    testGlobalConfig(),
			Devices:         []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, nil)},
			Users:           []serviceability.User{user},
			MulticastGroups: []serviceability.MulticastGroup{{PubKey: mcastGroupPK, MulticastIp: [4]uint8{239, 0, 0, 1}}},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.MulticastService == nil {
		t.Fatal("expected multicast service to be provisioned")
	}
	pr := n.MulticastService.ProvisionRequest()
	if pr.UserType != api.UserTypeMulticast {
		t.Fatalf("expected UserTypeMulticast, got %v", pr.UserType)
	}
	if len(pr.MulticastSubGroups) != 1 {
		t.Fatalf("expected 1 sub group, got %d", len(pr.MulticastSubGroups))
	}
	if !pr.MulticastSubGroups[0].Equal(net.IPv4(239, 0, 0, 1)) {
		t.Fatalf("expected sub group 239.0.0.1, got %v", pr.MulticastSubGroups[0])
	}
}

// TestReconcile_ProvisionMulticast_DefaultsRpAddress verifies that the
// reconciler path calls Validate() on the built ProvisionRequest so that a
// nil MulticastRpAddress is defaulted to 10.0.0.0 before the register sender
// is started.  Without the fix buildProvisionRequest returns a nil
// MulticastRpAddress, which makes RegisterSender.Start fail with
// "missing address".
func TestReconcile_ProvisionMulticast_DefaultsRpAddress(t *testing.T) {
	devicePK := [32]byte{1}
	mcastGroupPK := [32]byte{2}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	// Publisher user — has publish groups, which triggers register.Start.
	user := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
	user.Publishers = [][32]uint8{mcastGroupPK}

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig:    testGlobalConfig(),
			Devices:         []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, nil)},
			Users:           []serviceability.User{user},
			MulticastGroups: []serviceability.MulticastGroup{{PubKey: mcastGroupPK, MulticastIp: [4]uint8{239, 0, 0, 1}}},
		},
	}

	n, reg := newTestNLMWithRegisterSender(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.MulticastService == nil {
		t.Fatal("expected multicast service to be provisioned")
	}

	// The ProvisionRequest stored in the service must have a defaulted RP address.
	pr := n.MulticastService.ProvisionRequest()
	if pr.MulticastRpAddress == nil {
		t.Fatal("MulticastRpAddress is nil on reconciler path; Validate() was not called")
	}
	wantRP := net.IPv4(10, 0, 0, 0)
	if !pr.MulticastRpAddress.Equal(wantRP) {
		t.Fatalf("expected MulticastRpAddress %v, got %v", wantRP, pr.MulticastRpAddress)
	}

	// The rp passed to register.Start must also be the defaulted address.
	reg.mu.Lock()
	capturedRPs := append([]net.IP(nil), reg.capturedRPs...)
	reg.mu.Unlock()

	if len(capturedRPs) == 0 {
		t.Fatal("register.Start was never called for a publisher user")
	}
	if !capturedRPs[0].Equal(wantRP) {
		t.Fatalf("register.Start received rp=%v, want %v", capturedRPs[0], wantRP)
	}
}

func TestReconcile_RemoveMulticast(t *testing.T) {
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Users:        []serviceability.User{},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	// Pre-provision a multicast service
	provisionMulticast(t, n)

	n.reconcile(context.Background())

	if n.MulticastService != nil {
		t.Fatal("expected multicast service to be removed")
	}
}

func TestReconcile_ReProvisionOnMulticastGroupChange(t *testing.T) {
	devicePK := [32]byte{1}
	mcastGroupPK1 := [32]byte{2}
	mcastGroupPK2 := [32]byte{3}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	// Start with one subscriber group.
	user := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
	user.Subscribers = [][32]uint8{mcastGroupPK1}

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, nil)},
			Users:        []serviceability.User{user},
			MulticastGroups: []serviceability.MulticastGroup{
				{PubKey: mcastGroupPK1, MulticastIp: [4]uint8{239, 0, 0, 1}},
				{PubKey: mcastGroupPK2, MulticastIp: [4]uint8{239, 0, 0, 2}},
			},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.MulticastService == nil {
		t.Fatal("expected multicast service to be provisioned")
	}
	pr := n.MulticastService.ProvisionRequest()
	if len(pr.MulticastSubGroups) != 1 {
		t.Fatalf("expected 1 sub group after first reconcile, got %d", len(pr.MulticastSubGroups))
	}

	// Simulate a second group being added onchain (e.g. CLI subscribes to mg02).
	user.Subscribers = [][32]uint8{mcastGroupPK1, mcastGroupPK2}
	fetcher.data.Users = []serviceability.User{user}

	n.reconcile(context.Background())

	if n.MulticastService == nil {
		t.Fatal("expected multicast service to still be provisioned after re-provision")
	}
	pr = n.MulticastService.ProvisionRequest()
	if len(pr.MulticastSubGroups) != 2 {
		t.Fatalf("expected 2 sub groups after re-provision, got %d", len(pr.MulticastSubGroups))
	}
	if !pr.MulticastSubGroups[0].Equal(net.IPv4(239, 0, 0, 1)) {
		t.Fatalf("expected first sub group 239.0.0.1, got %v", pr.MulticastSubGroups[0])
	}
	if !pr.MulticastSubGroups[1].Equal(net.IPv4(239, 0, 0, 2)) {
		t.Fatalf("expected second sub group 239.0.0.2, got %v", pr.MulticastSubGroups[1])
	}
}

func TestReconcile_NoReProvisionWhenUnchanged(t *testing.T) {
	devicePK := [32]byte{1}
	mcastGroupPK := [32]byte{2}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	user := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
	user.Subscribers = [][32]uint8{mcastGroupPK}

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig:    testGlobalConfig(),
			Devices:         []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, nil)},
			Users:           []serviceability.User{user},
			MulticastGroups: []serviceability.MulticastGroup{{PubKey: mcastGroupPK, MulticastIp: [4]uint8{239, 0, 0, 1}}},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	// Capture the service pointer after first provision.
	firstService := n.MulticastService
	if firstService == nil {
		t.Fatal("expected multicast service to be provisioned")
	}

	// Reconcile again with same state — service should not be re-created.
	n.reconcile(context.Background())

	if n.MulticastService != firstService {
		t.Fatal("service was re-provisioned despite no state change")
	}
}

func TestMapUserType(t *testing.T) {
	tests := []struct {
		sdk    serviceability.UserUserType
		daemon api.UserType
	}{
		{serviceability.UserTypeIBRL, api.UserTypeIBRL},
		{serviceability.UserTypeIBRLWithAllocatedIP, api.UserTypeIBRLWithAllocatedIP},
		{serviceability.UserTypeEdgeFiltering, api.UserTypeEdgeFiltering},
		{serviceability.UserTypeMulticast, api.UserTypeMulticast},
		{serviceability.UserUserType(99), api.UserTypeUnknown},
	}

	for _, tt := range tests {
		got := mapUserType(tt.sdk)
		if got != tt.daemon {
			t.Errorf("mapUserType(%d) = %v, want %v", tt.sdk, got, tt.daemon)
		}
	}
}

func TestParseOnchainNet(t *testing.T) {
	tests := []struct {
		raw    [5]uint8
		expect string
		valid  bool
	}{
		{[5]uint8{10, 1, 0, 0, 31}, "10.1.0.0/31", true},
		{[5]uint8{10, 0, 0, 0, 24}, "10.0.0.0/24", true},
		{[5]uint8{192, 168, 1, 0, 32}, "192.168.1.0/32", true},
		{[5]uint8{0, 0, 0, 0, 33}, "", false}, // invalid prefix
	}

	for _, tt := range tests {
		got := parseOnchainNet(tt.raw)
		if tt.valid {
			if got == nil {
				t.Fatalf("expected non-nil for %v", tt.raw)
			}
			if got.String() != tt.expect {
				t.Fatalf("expected %s, got %s", tt.expect, got.String())
			}
		} else {
			if got != nil {
				t.Fatalf("expected nil for %v, got %s", tt.raw, got.String())
			}
		}
	}
}

func TestReconcile_BothUnicastAndMulticast(t *testing.T) {
	devicePK := [32]byte{1}
	mcastGroupPK := [32]byte{2}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	ibrlUser := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)
	mcastUser := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
	mcastUser.Subscribers = [][32]uint8{mcastGroupPK}

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig:    testGlobalConfig(),
			Devices:         []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, nil)},
			Users:           []serviceability.User{ibrlUser, mcastUser},
			MulticastGroups: []serviceability.MulticastGroup{{PubKey: mcastGroupPK, MulticastIp: [4]uint8{239, 0, 0, 1}}},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.UnicastService == nil {
		t.Fatal("expected unicast service to be provisioned")
	}
	if n.MulticastService == nil {
		t.Fatal("expected multicast service to be provisioned")
	}
}

func TestReconcile_PrefixesCollectedFromAllDevices(t *testing.T) {
	devicePK1 := [32]byte{1}
	devicePK2 := [32]byte{2}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices: []serviceability.Device{
				testDevice(devicePK1, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}}),
				testDevice(devicePK2, [4]uint8{5, 6, 7, 9}, [][5]uint8{{10, 1, 0, 0, 24}}),
			},
			Users: []serviceability.User{testUser([4]uint8{1, 2, 3, 4}, devicePK1, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.UnicastService == nil {
		t.Fatal("expected unicast service to be provisioned")
	}
	pr := n.UnicastService.ProvisionRequest()
	if len(pr.DoubleZeroPrefixes) != 2 {
		t.Fatalf("expected 2 prefixes, got %d", len(pr.DoubleZeroPrefixes))
	}
}

func TestReconcile_ResolveTunnelSrc(t *testing.T) {
	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()
	resolvedSrc := net.IPv4(10, 0, 0, 99).To4()

	// Use IBRLWithAllocatedIP — only this type and Multicast resolve tunnel
	// src from the routing table; regular IBRL uses clientIP directly.
	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRLWithAllocatedIP, serviceability.UserStatusActivated)},
		},
	}

	nl := &mockNetlink{
		routes: []*routing.Route{
			{Src: resolvedSrc, Dst: &net.IPNet{IP: net.IPv4(5, 6, 7, 8), Mask: net.CIDRMask(32, 32)}},
		},
	}
	n := newTestNLMWithNetlink(nl, fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.UnicastService == nil {
		t.Fatal("expected unicast service to be provisioned")
	}
	pr := n.UnicastService.ProvisionRequest()
	if !pr.TunnelSrc.Equal(resolvedSrc) {
		t.Fatalf("expected tunnel src %v (resolved), got %v", resolvedSrc, pr.TunnelSrc)
	}
}

func TestReconcile_ResolveTunnelSrcSkippedForRegularIBRL(t *testing.T) {
	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()
	resolvedSrc := net.IPv4(10, 0, 0, 99).To4()

	// Regular IBRL should NOT resolve tunnel src — it uses clientIP directly.
	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)},
		},
	}

	nl := &mockNetlink{
		routes: []*routing.Route{
			{Src: resolvedSrc, Dst: &net.IPNet{IP: net.IPv4(5, 6, 7, 8), Mask: net.CIDRMask(32, 32)}},
		},
	}
	n := newTestNLMWithNetlink(nl, fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.UnicastService == nil {
		t.Fatal("expected unicast service to be provisioned")
	}
	pr := n.UnicastService.ProvisionRequest()
	if !pr.TunnelSrc.Equal(clientIP) {
		t.Fatalf("expected tunnel src %v (clientIP, no resolution for regular IBRL), got %v", clientIP, pr.TunnelSrc)
	}
}

func TestReconcile_ResolveTunnelSrcFallback(t *testing.T) {
	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	// Use IBRLWithAllocatedIP to test the fallback path when resolution fails.
	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRLWithAllocatedIP, serviceability.UserStatusActivated)},
		},
	}

	// No routes → ResolveTunnelSrc returns error → falls back to clientIP
	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.UnicastService == nil {
		t.Fatal("expected unicast service to be provisioned")
	}
	pr := n.UnicastService.ProvisionRequest()
	if !pr.TunnelSrc.Equal(clientIP) {
		t.Fatalf("expected tunnel src %v (fallback to clientIP), got %v", clientIP, pr.TunnelSrc)
	}
}

func TestReconcile_DuplicateUnicastUsersOnlyProvisionFirst(t *testing.T) {
	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	user1 := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)
	user2 := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeEdgeFiltering, serviceability.UserStatusActivated)

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{user1, user2},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.UnicastService == nil {
		t.Fatal("expected unicast service to be provisioned")
	}
	pr := n.UnicastService.ProvisionRequest()
	if pr.UserType != api.UserTypeIBRL {
		t.Fatalf("expected UserTypeIBRL (first user), got %v", pr.UserType)
	}
}

func TestReconcile_DuplicateMulticastUsersOnlyProvisionFirst(t *testing.T) {
	devicePK := [32]byte{1}
	mcastGroupPK1 := [32]byte{2}
	mcastGroupPK2 := [32]byte{3}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	user1 := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
	user1.Subscribers = [][32]uint8{mcastGroupPK1}

	user2 := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
	user2.Subscribers = [][32]uint8{mcastGroupPK2}

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, nil)},
			Users:        []serviceability.User{user1, user2},
			MulticastGroups: []serviceability.MulticastGroup{
				{PubKey: mcastGroupPK1, MulticastIp: [4]uint8{239, 0, 0, 1}},
				{PubKey: mcastGroupPK2, MulticastIp: [4]uint8{239, 0, 0, 2}},
			},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.MulticastService == nil {
		t.Fatal("expected multicast service to be provisioned")
	}
	pr := n.MulticastService.ProvisionRequest()
	if len(pr.MulticastSubGroups) != 1 {
		t.Fatalf("expected 1 sub group from first user, got %d", len(pr.MulticastSubGroups))
	}
	if !pr.MulticastSubGroups[0].Equal(net.IPv4(239, 0, 0, 1)) {
		t.Fatalf("expected sub group 239.0.0.1, got %v", pr.MulticastSubGroups[0])
	}
}

// --- Start() lifecycle tests ---

func TestStartReconciler_ContextCancellation(t *testing.T) {
	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{GlobalConfig: testGlobalConfig()},
	}

	n := newTestNLM(fetcher,
		WithClientIP(net.IPv4(1, 2, 3, 4).To4()),
		WithPollInterval(time.Hour),
	)

	ctx, cancel := context.WithCancel(context.Background())

	done := make(chan error, 1)
	go func() { done <- n.StartReconciler(ctx) }()

	cancel()

	select {
	case err := <-done:
		if err != nil {
			t.Fatalf("expected nil error, got %v", err)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("StartReconciler did not return after context cancellation")
	}
}

func TestStartReconciler_InitialReconcileWhenEnabled(t *testing.T) {
	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)},
		},
	}

	n := newTestNLM(fetcher,
		WithClientIP(clientIP),
		WithEnabled(true),
		WithPollInterval(time.Hour),
	)

	ctx, cancel := context.WithCancel(context.Background())

	done := make(chan error, 1)
	go func() { done <- n.StartReconciler(ctx) }()

	// Give the initial reconcile time to execute
	time.Sleep(100 * time.Millisecond)
	cancel()
	_ = <-done

	if fetcher.calls < 1 {
		t.Fatal("expected at least 1 fetch call from initial reconcile")
	}
	if n.UnicastService == nil {
		t.Fatal("expected unicast service to be provisioned from initial reconcile")
	}
}

func TestStartReconciler_NoReconcileWhenDisabled(t *testing.T) {
	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{GlobalConfig: testGlobalConfig()},
	}

	n := newTestNLM(fetcher,
		WithClientIP(net.IPv4(1, 2, 3, 4).To4()),
		WithPollInterval(time.Hour),
	)
	// Default is disabled (no WithEnabled)

	ctx, cancel := context.WithCancel(context.Background())

	done := make(chan error, 1)
	go func() { done <- n.StartReconciler(ctx) }()

	time.Sleep(100 * time.Millisecond)
	cancel()
	_ = <-done

	if fetcher.calls != 0 {
		t.Fatalf("expected 0 fetch calls when disabled, got %d", fetcher.calls)
	}
}

func TestStartReconciler_EnableViaChannel(t *testing.T) {
	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)},
		},
	}

	n := newTestNLM(fetcher,
		WithClientIP(clientIP),
		WithPollInterval(time.Hour),
	)

	ctx, cancel := context.WithCancel(context.Background())

	done := make(chan error, 1)
	go func() { done <- n.StartReconciler(ctx) }()

	// Send enable signal
	n.SetEnabled(true)
	time.Sleep(100 * time.Millisecond)

	if !n.Enabled() {
		t.Fatal("expected enabled=true after SetEnabled(true)")
	}
	if fetcher.Calls() < 1 {
		t.Fatal("expected at least 1 fetch call after enable")
	}
	if !n.HasUnicastService() {
		t.Fatal("expected unicast service to be provisioned after enable")
	}

	cancel()
	_ = <-done
}

func TestStartReconciler_DisableViaChannel_TearsDown(t *testing.T) {
	devicePK := [32]byte{1}
	mcastGroupPK := [32]byte{2}

	mcastUser := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
	mcastUser.Subscribers = [][32]uint8{mcastGroupPK}

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, nil)},
			Users: []serviceability.User{
				testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated),
				mcastUser,
			},
			MulticastGroups: []serviceability.MulticastGroup{{PubKey: mcastGroupPK, MulticastIp: [4]uint8{239, 0, 0, 1}}},
		},
	}

	n := newTestNLM(fetcher,
		WithClientIP(net.IPv4(1, 2, 3, 4).To4()),
		WithEnabled(true),
		WithPollInterval(time.Hour),
	)

	ctx, cancel := context.WithCancel(context.Background())

	done := make(chan error, 1)
	go func() { done <- n.StartReconciler(ctx) }()

	// Wait for initial reconcile, then disable
	time.Sleep(100 * time.Millisecond)
	n.SetEnabled(false)
	time.Sleep(100 * time.Millisecond)

	if n.Enabled() {
		t.Fatal("expected enabled=false after SetEnabled(false)")
	}
	if n.HasUnicastService() {
		t.Fatal("expected unicast service to be removed after disable")
	}
	if n.HasMulticastService() {
		t.Fatal("expected multicast service to be removed after disable")
	}

	cancel()
	_ = <-done
}

func TestStartReconciler_TickerReconcileWhenEnabled(t *testing.T) {
	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{GlobalConfig: testGlobalConfig()},
	}

	n := newTestNLM(fetcher,
		WithClientIP(net.IPv4(1, 2, 3, 4).To4()),
		WithEnabled(true),
		WithPollInterval(50*time.Millisecond),
	)

	ctx, cancel := context.WithCancel(context.Background())

	done := make(chan error, 1)
	go func() { done <- n.StartReconciler(ctx) }()

	// Wait for initial + a few ticker reconciles
	time.Sleep(200 * time.Millisecond)
	cancel()
	_ = <-done

	// Initial + at least 1 ticker-driven reconcile
	if fetcher.calls < 2 {
		t.Fatalf("expected at least 2 fetch calls (initial + ticker), got %d", fetcher.calls)
	}
}

// --- Teardown tests ---

func TestReconcilerTeardown_RemovesBothServices(t *testing.T) {
	n := newTestNLM(&mockFetcher{data: &serviceability.ProgramData{GlobalConfig: testGlobalConfig()}})
	provisionUnicast(t, n)
	provisionMulticast(t, n)

	n.reconcilerTeardown()

	if n.UnicastService != nil {
		t.Fatal("expected unicast service to be removed")
	}
	if n.MulticastService != nil {
		t.Fatal("expected multicast service to be removed")
	}
}

func TestReconcilerTeardown_SkipsAbsentServices(t *testing.T) {
	n := newTestNLM(&mockFetcher{data: &serviceability.ProgramData{GlobalConfig: testGlobalConfig()}})

	// Should not panic or error with no services
	n.reconcilerTeardown()

	if n.UnicastService != nil {
		t.Fatal("expected no unicast service")
	}
	if n.MulticastService != nil {
		t.Fatal("expected no multicast service")
	}
}

func TestReconcilerTeardown_OnlyUnicast(t *testing.T) {
	n := newTestNLM(&mockFetcher{data: &serviceability.ProgramData{GlobalConfig: testGlobalConfig()}})
	provisionUnicast(t, n)

	n.reconcilerTeardown()

	if n.UnicastService != nil {
		t.Fatal("expected unicast service to be removed")
	}
}

func TestReconcilerTeardown_OnlyMulticast(t *testing.T) {
	n := newTestNLM(&mockFetcher{data: &serviceability.ProgramData{GlobalConfig: testGlobalConfig()}})
	provisionMulticast(t, n)

	n.reconcilerTeardown()

	if n.MulticastService != nil {
		t.Fatal("expected multicast service to be removed")
	}
}

// --- Error handling tests ---

func TestReconcile_FetchError(t *testing.T) {
	fetcher := &mockFetcher{
		err: fmt.Errorf("rpc error"),
	}

	n := newTestNLM(fetcher, WithClientIP(net.IPv4(1, 2, 3, 4).To4()), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.UnicastService != nil {
		t.Fatal("expected no provision on fetch error")
	}
}

// --- HTTP handler tests ---

func newTestNLMForHTTP(stateDir string, extra ...Option) *NetlinkManager {
	fetcher := &mockFetcher{data: &serviceability.ProgramData{GlobalConfig: testGlobalConfig()}}
	opts := append([]Option{
		WithClientIP(net.IPv4(1, 2, 3, 4).To4()),
		WithPollInterval(time.Hour),
		WithStateDir(stateDir),
	}, extra...)
	return newTestNLM(fetcher, opts...)
}

func TestServeEnable(t *testing.T) {
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir)

	req := httptest.NewRequest(http.MethodPost, "/enable", nil)
	w := httptest.NewRecorder()
	n.ServeEnable(w, req)

	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d", w.Code)
	}

	var resp map[string]string
	if err := json.Unmarshal(w.Body.Bytes(), &resp); err != nil {
		t.Fatal(err)
	}
	if resp["status"] != "ok" {
		t.Fatalf("expected status=ok, got %s", resp["status"])
	}

	// State file should be written
	data, err := os.ReadFile(filepath.Join(dir, stateFileName))
	if err != nil {
		t.Fatal(err)
	}
	if string(data) != `{"reconciler_enabled":true}` {
		t.Fatalf("unexpected state file: %s", data)
	}

	// Drain the enable signal from the channel
	select {
	case cmd := <-n.enableCh:
		if !cmd.enabled {
			t.Fatal("expected enable signal to be true")
		}
	default:
		t.Fatal("expected enable signal on channel")
	}
}

func TestServeDisable(t *testing.T) {
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir)
	n.enabled.Store(true)

	req := httptest.NewRequest(http.MethodPost, "/disable", nil)
	w := httptest.NewRecorder()
	n.ServeDisable(w, req)

	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d", w.Code)
	}

	var resp map[string]string
	if err := json.Unmarshal(w.Body.Bytes(), &resp); err != nil {
		t.Fatal(err)
	}
	if resp["status"] != "ok" {
		t.Fatalf("expected status=ok, got %s", resp["status"])
	}

	// State file should be written
	data, err := os.ReadFile(filepath.Join(dir, stateFileName))
	if err != nil {
		t.Fatal(err)
	}
	if string(data) != `{"reconciler_enabled":false}` {
		t.Fatalf("unexpected state file: %s", data)
	}

	// Drain the disable signal from the channel
	select {
	case cmd := <-n.enableCh:
		if cmd.enabled {
			t.Fatal("expected disable signal to be false")
		}
	default:
		t.Fatal("expected disable signal on channel")
	}
}

func TestServeEnable_AlreadyEnabled(t *testing.T) {
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir)
	n.enabled.Store(true)

	// Write existing enabled state
	if err := WriteState(dir, State{ReconcilerEnabled: true}); err != nil {
		t.Fatal(err)
	}

	req := httptest.NewRequest(http.MethodPost, "/enable", nil)
	w := httptest.NewRecorder()
	n.ServeEnable(w, req)

	if w.Code != http.StatusOK {
		t.Fatalf("expected 200 even when already enabled, got %d", w.Code)
	}

	// State file should still say enabled
	data, err := os.ReadFile(filepath.Join(dir, stateFileName))
	if err != nil {
		t.Fatal(err)
	}
	if string(data) != `{"reconciler_enabled":true}` {
		t.Fatalf("unexpected state file: %s", data)
	}

	// No signal should be sent since the reconciler is already enabled.
	select {
	case <-n.enableCh:
		t.Fatal("expected no signal on channel when already enabled")
	default:
	}
}

func TestServeDisable_AlreadyDisabled(t *testing.T) {
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir)
	// Default is disabled

	// Write existing disabled state
	if err := WriteState(dir, State{}); err != nil {
		t.Fatal(err)
	}

	req := httptest.NewRequest(http.MethodPost, "/disable", nil)
	w := httptest.NewRecorder()
	n.ServeDisable(w, req)

	if w.Code != http.StatusOK {
		t.Fatalf("expected 200 even when already disabled, got %d", w.Code)
	}

	data, err := os.ReadFile(filepath.Join(dir, stateFileName))
	if err != nil {
		t.Fatal(err)
	}
	if string(data) != `{"reconciler_enabled":false}` {
		t.Fatalf("unexpected state file: %s", data)
	}
}

func TestServeEnable_StateDirNotWritable(t *testing.T) {
	// Use a path that can't be created
	n := newTestNLMForHTTP("/dev/null/impossible")

	req := httptest.NewRequest(http.MethodPost, "/enable", nil)
	w := httptest.NewRecorder()
	n.ServeEnable(w, req)

	if w.Code != http.StatusInternalServerError {
		t.Fatalf("expected 500 when state dir is not writable, got %d", w.Code)
	}

	var resp map[string]string
	if err := json.Unmarshal(w.Body.Bytes(), &resp); err != nil {
		t.Fatal(err)
	}
	if resp["status"] != "error" {
		t.Fatalf("expected status=error, got %s", resp["status"])
	}
}

func TestServeV2Status_Enabled_WithServices(t *testing.T) {
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir)
	n.enabled.Store(true)
	provisionUnicast(t, n)

	req := httptest.NewRequest(http.MethodGet, "/v2/status", nil)
	w := httptest.NewRecorder()
	n.ServeV2Status(w, req)

	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d", w.Code)
	}

	var resp V2StatusResponse
	if err := json.Unmarshal(w.Body.Bytes(), &resp); err != nil {
		t.Fatal(err)
	}
	if !resp.ReconcilerEnabled {
		t.Fatal("expected reconciler_enabled=true")
	}
	if len(resp.Services) != 1 {
		t.Fatalf("expected 1 service, got %d", len(resp.Services))
	}
}

func TestServeV2Status_Disabled_NoServices(t *testing.T) {
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir)
	// Default is disabled, no services

	req := httptest.NewRequest(http.MethodGet, "/v2/status", nil)
	w := httptest.NewRecorder()
	n.ServeV2Status(w, req)

	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d", w.Code)
	}

	var resp V2StatusResponse
	if err := json.Unmarshal(w.Body.Bytes(), &resp); err != nil {
		t.Fatal(err)
	}
	if resp.ReconcilerEnabled {
		t.Fatal("expected reconciler_enabled=false")
	}
	if len(resp.Services) != 0 {
		t.Fatalf("expected 0 services, got %d", len(resp.Services))
	}
}

func TestServeV2Status_Enrichment(t *testing.T) {
	devicePK := [32]byte{1}
	exchangePK := [32]byte{2}
	tenantPK := [32]byte{3}
	mcastGroupPK := [32]byte{10}
	clientIPBytes := [4]uint8{1, 2, 3, 4}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	device := testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})
	device.ExchangePubKey = exchangePK
	device.Code = "dz1"
	device.Status = serviceability.DeviceStatusActivated

	mcastGroup := serviceability.MulticastGroup{
		PubKey:       mcastGroupPK,
		MulticastIp:  [4]uint8{239, 0, 0, 1},
		MaxBandwidth: 1_000_000_000,
		Code:         "solana-ams",
	}

	// wantSub builds the expected structured subscription for mcastGroup with
	// the given roles.
	wantSub := func(pub, sub bool) Subscription {
		return Subscription{
			Pubkey:       base58.Encode(mcastGroupPK[:]),
			Code:         "solana-ams",
			MulticastIp:  "239.0.0.1",
			MaxBandwidth: 1_000_000_000,
			Publisher:    pub,
			Subscriber:   sub,
		}
	}

	type wantService struct {
		userType      string
		currentDevice string
		metro         string
		tenant        string
		hasDzIP       bool // whether DoubleZeroIP should be non-empty
		pubGroups     []string
		subGroups     []string
		subs          []Subscription
	}

	tests := []struct {
		name  string
		users []serviceability.User
		// deviceStatus overrides the onchain device status; zero keeps it activated.
		deviceStatus serviceability.DeviceStatus
		want         []wantService
	}{
		{
			name: "ibrl_only",
			users: []serviceability.User{
				func() serviceability.User {
					u := testUser(clientIPBytes, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)
					u.TenantPubKey = tenantPK
					return u
				}(),
			},
			want: []wantService{
				{userType: "IBRL", currentDevice: "dz1", metro: "Amsterdam", tenant: "acme", hasDzIP: true, pubGroups: []string{}, subGroups: []string{}, subs: nil},
			},
		},
		{
			name: "multicast_publisher",
			users: []serviceability.User{
				func() serviceability.User {
					u := testUser(clientIPBytes, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
					u.TenantPubKey = tenantPK
					u.Publishers = [][32]byte{mcastGroupPK}
					return u
				}(),
			},
			want: []wantService{
				{userType: "Multicast", currentDevice: "dz1", metro: "Amsterdam", tenant: "acme", hasDzIP: true, pubGroups: []string{"solana-ams"}, subGroups: []string{}, subs: []Subscription{wantSub(true, false)}},
			},
		},
		{
			name: "multicast_subscriber",
			users: []serviceability.User{
				func() serviceability.User {
					u := testUser(clientIPBytes, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
					u.DzIp = [4]uint8{0, 0, 0, 0}
					u.TunnelEndpoint = [4]uint8{9, 9, 9, 9} // differs from device.PublicIp
					u.TenantPubKey = tenantPK
					u.Subscribers = [][32]byte{mcastGroupPK}
					return u
				}(),
			},
			want: []wantService{
				{userType: "Multicast", currentDevice: "dz1", metro: "Amsterdam", tenant: "acme", hasDzIP: false, pubGroups: []string{}, subGroups: []string{"solana-ams"}, subs: []Subscription{wantSub(false, true)}},
			},
		},
		{
			name: "ibrl_plus_multicast_subscriber",
			users: []serviceability.User{
				func() serviceability.User {
					u := testUser(clientIPBytes, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)
					u.TenantPubKey = tenantPK
					return u
				}(),
				func() serviceability.User {
					u := testUser(clientIPBytes, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
					u.DzIp = [4]uint8{0, 0, 0, 0}
					u.TunnelEndpoint = [4]uint8{9, 9, 9, 9}
					u.TenantPubKey = tenantPK
					u.Subscribers = [][32]byte{mcastGroupPK}
					return u
				}(),
			},
			want: []wantService{
				{userType: "IBRL", currentDevice: "dz1", metro: "Amsterdam", tenant: "acme", hasDzIP: true, pubGroups: []string{}, subGroups: []string{}, subs: nil},
				{userType: "Multicast", currentDevice: "dz1", metro: "Amsterdam", tenant: "acme", hasDzIP: false, pubGroups: []string{}, subGroups: []string{"solana-ams"}, subs: []Subscription{wantSub(false, true)}},
			},
		},
		{
			name: "ibrl_plus_multicast_publisher",
			users: []serviceability.User{
				func() serviceability.User {
					u := testUser(clientIPBytes, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)
					u.TenantPubKey = tenantPK
					return u
				}(),
				func() serviceability.User {
					u := testUser(clientIPBytes, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
					u.TenantPubKey = tenantPK
					u.Publishers = [][32]byte{mcastGroupPK}
					return u
				}(),
			},
			want: []wantService{
				{userType: "IBRL", currentDevice: "dz1", metro: "Amsterdam", tenant: "acme", hasDzIP: true, pubGroups: []string{}, subGroups: []string{}, subs: nil},
				{userType: "Multicast", currentDevice: "dz1", metro: "Amsterdam", tenant: "acme", hasDzIP: true, pubGroups: []string{"solana-ams"}, subGroups: []string{}, subs: []Subscription{wantSub(true, false)}},
			},
		},
		{
			name: "multicast_publisher_and_subscriber",
			users: []serviceability.User{
				func() serviceability.User {
					u := testUser(clientIPBytes, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
					u.TenantPubKey = tenantPK
					u.Publishers = [][32]byte{mcastGroupPK}
					u.Subscribers = [][32]byte{mcastGroupPK}
					return u
				}(),
			},
			// A user that is both publisher and subscriber of the same group
			// appears once in subscriptions with both booleans set.
			want: []wantService{
				{userType: "Multicast", currentDevice: "dz1", metro: "Amsterdam", tenant: "acme", hasDzIP: true, pubGroups: []string{"solana-ams"}, subGroups: []string{"solana-ams"}, subs: []Subscription{wantSub(true, true)}},
			},
		},
		{
			// A user on a drained device keeps its service; the status reports
			// the drain so the user can tell why traffic stopped.
			name: "ibrl_on_drained_device",
			users: []serviceability.User{
				func() serviceability.User {
					u := testUser(clientIPBytes, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)
					u.TenantPubKey = tenantPK
					return u
				}(),
			},
			deviceStatus: serviceability.DeviceStatusDrained,
			want: []wantService{
				{userType: "IBRL", currentDevice: "dz1", metro: "Amsterdam", tenant: "acme", hasDzIP: true, pubGroups: []string{}, subGroups: []string{}, subs: nil},
			},
		},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			device := device
			if tt.deviceStatus != 0 {
				device.Status = tt.deviceStatus
			}
			fetcher := &mockFetcher{
				data: &serviceability.ProgramData{
					GlobalConfig:    testGlobalConfig(),
					Devices:         []serviceability.Device{device},
					Users:           tt.users,
					MulticastGroups: []serviceability.MulticastGroup{mcastGroup},
					Exchanges: []serviceability.Exchange{
						{PubKey: exchangePK, Name: "Amsterdam"},
					},
					Tenants: []serviceability.Tenant{
						{PubKey: tenantPK, Code: "acme"},
					},
				},
			}

			dir := t.TempDir()
			n := newTestNLM(fetcher,
				WithClientIP(clientIP),
				WithPollInterval(time.Hour),
				WithStateDir(dir),
				WithEnabled(true),
				WithNetwork("testnet"),
			)

			n.reconcile(context.Background())

			req := httptest.NewRequest(http.MethodGet, "/v2/status", nil)
			w := httptest.NewRecorder()
			n.ServeV2Status(w, req)

			if w.Code != http.StatusOK {
				t.Fatalf("expected 200, got %d", w.Code)
			}

			var resp V2StatusResponse
			if err := json.Unmarshal(w.Body.Bytes(), &resp); err != nil {
				t.Fatal(err)
			}

			if resp.Network != "testnet" {
				t.Fatalf("expected network=testnet, got %s", resp.Network)
			}
			if len(resp.Services) != len(tt.want) {
				t.Fatalf("expected %d services, got %d", len(tt.want), len(resp.Services))
			}

			// Build a lookup by user type for assertions since order may vary.
			byType := make(map[string]V2ServiceStatus)
			for _, svc := range resp.Services {
				byType[svc.UserType.String()] = svc
			}

			for _, w := range tt.want {
				svc, ok := byType[w.userType]
				if !ok {
					t.Fatalf("missing service with user_type=%s", w.userType)
				}
				if svc.CurrentDevice != w.currentDevice {
					t.Errorf("[%s] expected current_device=%q, got %q", w.userType, w.currentDevice, svc.CurrentDevice)
				}
				if svc.CurrentDeviceStatus != device.Status.String() {
					t.Errorf("[%s] expected current_device_status=%q, got %q", w.userType, device.Status.String(), svc.CurrentDeviceStatus)
				}
				if svc.Metro != w.metro {
					t.Errorf("[%s] expected metro=%q, got %q", w.userType, w.metro, svc.Metro)
				}
				if svc.Tenant != w.tenant {
					t.Errorf("[%s] expected tenant=%q, got %q", w.userType, w.tenant, svc.Tenant)
				}
				gotDzIP := svc.DoubleZeroIP != nil && !svc.DoubleZeroIP.IsUnspecified()
				if gotDzIP != w.hasDzIP {
					t.Errorf("[%s] expected hasDzIP=%v, got DoubleZeroIP=%v", w.userType, w.hasDzIP, svc.DoubleZeroIP)
				}
				if !slices.Equal(svc.MulticastGroups.Publisher, w.pubGroups) {
					t.Errorf("[%s] expected pub groups %v, got %v", w.userType, w.pubGroups, svc.MulticastGroups.Publisher)
				}
				if !slices.Equal(svc.MulticastGroups.Subscriber, w.subGroups) {
					t.Errorf("[%s] expected sub groups %v, got %v", w.userType, w.subGroups, svc.MulticastGroups.Subscriber)
				}
				if !slices.Equal(svc.Subscriptions, w.subs) {
					t.Errorf("[%s] expected subscriptions %+v, got %+v", w.userType, w.subs, svc.Subscriptions)
				}
			}
		})
	}
}

func TestConnectionInfoMetric(t *testing.T) {
	devicePK := [32]byte{1}
	exchangePK := [32]byte{2}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	device := testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})
	device.ExchangePubKey = exchangePK
	device.Code = "dz1"
	device.Status = serviceability.DeviceStatusActivated

	user := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{device},
			Users:        []serviceability.User{user},
			Exchanges: []serviceability.Exchange{
				{PubKey: exchangePK, Name: "Amsterdam"},
			},
		},
	}

	latencyProvider := &mockLatencyProvider{
		results: []latency.LatencyResult{
			{
				Device:    latency.DeviceInfo{PubKey: devicePK, Code: "dz1"},
				Avg:       5_000_000,
				Loss:      1.5,
				Reachable: true,
			},
		},
	}

	dir := t.TempDir()
	n := newTestNLM(fetcher,
		WithClientIP(clientIP),
		WithPollInterval(time.Hour),
		WithStateDir(dir),
		WithEnabled(true),
		WithNetwork("testnet"),
		WithLatencyProvider(latencyProvider),
	)

	// Reset metrics to avoid cross-test pollution from promauto global state.
	metricConnectionInfo.Reset()
	metricConnectionRttNanoseconds.Reset()

	t.Run("populated_after_reconcile", func(t *testing.T) {
		n.reconcile(context.Background())

		count := testutil.CollectAndCount(metricConnectionInfo)
		if count != 1 {
			t.Fatalf("expected 1 metric series, got %d", count)
		}

		val := testutil.ToFloat64(metricConnectionInfo.WithLabelValues(
			"IBRL", "testnet", "dz1", "Amsterdam", "doublezero0", "1.2.3.4", "5.6.7.8",
		))
		if val != 1 {
			t.Fatalf("expected metric value 1, got %f", val)
		}

		rttVal := testutil.ToFloat64(metricConnectionRttNanoseconds.WithLabelValues(
			"IBRL", "testnet", "dz1", "Amsterdam",
		))
		if rttVal != 5_000_000 {
			t.Fatalf("expected RTT metric value 5000000, got %f", rttVal)
		}

		lossVal := testutil.ToFloat64(metricConnectionLossPercentage.WithLabelValues(
			"IBRL", "testnet", "dz1", "Amsterdam",
		))
		if lossVal != 1.5 {
			t.Fatalf("expected loss metric value 1.5, got %f", lossVal)
		}
	})

	t.Run("cleared_after_teardown", func(t *testing.T) {
		n.reconcilerTeardown()

		count := testutil.CollectAndCount(metricConnectionInfo)
		if count != 0 {
			t.Fatalf("expected 0 metric series after teardown, got %d", count)
		}

		rttCount := testutil.CollectAndCount(metricConnectionRttNanoseconds)
		if rttCount != 0 {
			t.Fatalf("expected 0 RTT metric series after teardown, got %d", rttCount)
		}

		lossCount := testutil.CollectAndCount(metricConnectionLossPercentage)
		if lossCount != 0 {
			t.Fatalf("expected 0 loss metric series after teardown, got %d", lossCount)
		}
	})
}

type mockLivenessManager struct {
	sessions []liveness.SessionSnapshot
	action   liveness.RouteAction
}

func (m *mockLivenessManager) GetSessions() []liveness.SessionSnapshot { return m.sessions }
func (m *mockLivenessManager) RouteAction() liveness.RouteAction       { return m.action }

func TestServeV2Status_RouteSummary(t *testing.T) {
	lm := &mockLivenessManager{
		sessions: []liveness.SessionSnapshot{{
			Route:               liveness.Route{Route: routing.Route{Src: net.IPv4(10, 0, 0, 1), Dst: &net.IPNet{IP: net.IPv4(10, 0, 0, 2), Mask: net.CIDRMask(32, 32)}}},
			State:               liveness.StateDown,
			ExpectedKernelState: liveness.KernelStateAbsent,
		}},
		action: liveness.RouteActionInbound,
	}
	for _, tc := range []struct {
		name string
		lm   LivenessManager
		want *api.RouteSummary
	}{
		{"liveness off", nil, nil},
		{"liveness on", lm, &api.RouteSummary{
			Peers:        1,
			NotInstalled: []api.RouteGroup{{State: "down", Reason: "no reply", Count: 1}},
			Action:       liveness.RouteActionInbound,
			Docs:         liveness.DocsMissingPeerRoutes,
		}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			n := newTestNLMForHTTP(t.TempDir(), WithLivenessManager(tc.lm))
			provisionUnicast(t, n)

			w := httptest.NewRecorder()
			n.ServeV2Status(w, httptest.NewRequest(http.MethodGet, "/v2/status", nil))

			var resp V2StatusResponse
			if err := json.Unmarshal(w.Body.Bytes(), &resp); err != nil {
				t.Fatal(err)
			}
			if len(resp.Services) != 1 {
				t.Fatalf("expected 1 service, got %d", len(resp.Services))
			}
			if diff := cmp.Diff(tc.want, resp.Services[0].Routes); diff != "" {
				t.Fatalf("routes mismatch (-want +got):\n%s", diff)
			}
		})
	}

	n := newTestNLMForHTTP(t.TempDir(), WithLivenessManager(lm))
	if got := n.routeSummary(&api.StatusResponse{UserType: api.UserTypeMulticast}); got != nil {
		t.Fatalf("expected no route summary for a multicast service, got %+v", got)
	}
}

func TestServeV2Status_NoFetcher(t *testing.T) {
	dir := t.TempDir()
	// Create NLM with a nil-data fetcher to verify enrichment handles missing data gracefully.
	fetcher := &mockFetcher{data: nil, err: fmt.Errorf("no data")}
	n := newTestNLM(fetcher,
		WithClientIP(net.IPv4(1, 2, 3, 4).To4()),
		WithPollInterval(time.Hour),
		WithStateDir(dir),
	)
	n.enabled.Store(true)
	provisionUnicast(t, n)

	req := httptest.NewRequest(http.MethodGet, "/v2/status", nil)
	w := httptest.NewRecorder()
	n.ServeV2Status(w, req)

	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d", w.Code)
	}

	var resp V2StatusResponse
	if err := json.Unmarshal(w.Body.Bytes(), &resp); err != nil {
		t.Fatal(err)
	}
	if len(resp.Services) != 1 {
		t.Fatalf("expected 1 service, got %d", len(resp.Services))
	}
	// Without fetcher, enriched fields should be empty.
	if resp.Services[0].CurrentDevice != "" {
		t.Fatalf("expected empty current_device without fetcher, got %s", resp.Services[0].CurrentDevice)
	}
	if resp.Services[0].CurrentDeviceStatus != "" {
		t.Fatalf("expected empty current_device_status without fetcher, got %s", resp.Services[0].CurrentDeviceStatus)
	}
}

// --- Startup migration integration tests ---

func TestStartup_UpgradeFromOldDaemon_WasConnected(t *testing.T) {
	dir := t.TempDir()
	oldPath := filepath.Join(dir, oldStateFileName)
	// Old doublezerod.json stored []*api.ProvisionRequest as a JSON array.
	// A non-empty array means the client had active tunnels.
	oldContent := `[{"user_type":"IBRL","tunnel_src":"1.2.3.4","tunnel_dst":"5.6.7.8","tunnel_net":"10.0.0.0/30","doublezero_ip":"10.0.0.1","doublezero_prefixes":["10.0.0.0/24"]}]`
	if err := os.WriteFile(oldPath, []byte(oldContent), 0644); err != nil {
		t.Fatal(err)
	}

	enabledState, err := LoadOrMigrateState(dir)
	enabled := enabledState.ReconcilerEnabled
	if err != nil {
		t.Fatal(err)
	}
	if !enabled {
		t.Fatal("migration from old file should yield enabled=true")
	}

	if _, err := os.Stat(oldPath); !os.IsNotExist(err) {
		t.Fatal("old doublezerod.json should be deleted after migration")
	}

	data, err := os.ReadFile(filepath.Join(dir, stateFileName))
	if err != nil {
		t.Fatal(err)
	}
	if string(data) != `{"reconciler_enabled":true}` {
		t.Fatalf("unexpected state file after migration: %s", data)
	}

	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()
	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)},
		},
	}

	n := newTestNLM(fetcher,
		WithClientIP(clientIP),
		WithEnabled(enabled),
		WithPollInterval(time.Hour),
		WithStateDir(dir),
	)

	ctx, cancel := context.WithCancel(context.Background())
	done := make(chan error, 1)
	go func() { done <- n.StartReconciler(ctx) }()

	time.Sleep(100 * time.Millisecond)
	cancel()
	_ = <-done

	if fetcher.calls < 1 {
		t.Fatal("expected reconciler to fetch after migration-enabled startup")
	}
	if n.UnicastService == nil {
		t.Fatal("expected unicast service to be provisioned after migration-enabled startup")
	}
	pr := n.UnicastService.ProvisionRequest()
	if pr.UserType != api.UserTypeIBRL {
		t.Fatalf("expected UserTypeIBRL, got %v", pr.UserType)
	}
}

func TestStartup_DaemonRestart_WasEnabled(t *testing.T) {
	dir := t.TempDir()
	if err := WriteState(dir, State{ReconcilerEnabled: true}); err != nil {
		t.Fatal(err)
	}

	enabledState, err := LoadOrMigrateState(dir)
	enabled := enabledState.ReconcilerEnabled
	if err != nil {
		t.Fatal(err)
	}
	if !enabled {
		t.Fatal("expected enabled=true from existing state file")
	}

	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()
	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)},
		},
	}

	n := newTestNLM(fetcher,
		WithClientIP(clientIP),
		WithEnabled(enabled),
		WithPollInterval(time.Hour),
		WithStateDir(dir),
	)

	ctx, cancel := context.WithCancel(context.Background())
	done := make(chan error, 1)
	go func() { done <- n.StartReconciler(ctx) }()

	time.Sleep(100 * time.Millisecond)
	cancel()
	_ = <-done

	if n.UnicastService == nil {
		t.Fatal("expected unicast service to be provisioned after restart with enabled state")
	}
}

func TestStartup_FreshInstall_DoesNotProvision(t *testing.T) {
	dir := t.TempDir()

	enabledState, err := LoadOrMigrateState(dir)
	enabled := enabledState.ReconcilerEnabled
	if err != nil {
		t.Fatal(err)
	}
	if enabled {
		t.Fatal("expected enabled=false for fresh install")
	}

	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()
	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)},
		},
	}

	n := newTestNLM(fetcher,
		WithClientIP(clientIP),
		WithEnabled(enabled),
		WithPollInterval(time.Hour),
		WithStateDir(dir),
	)

	ctx, cancel := context.WithCancel(context.Background())
	done := make(chan error, 1)
	go func() { done <- n.StartReconciler(ctx) }()

	time.Sleep(100 * time.Millisecond)
	cancel()
	_ = <-done

	if fetcher.calls != 0 {
		t.Fatalf("expected 0 fetch calls for fresh install (disabled), got %d", fetcher.calls)
	}
	if n.UnicastService != nil {
		t.Fatal("expected no provision for fresh install (disabled)")
	}
}

func TestStartup_DaemonRestart_WasDisabled(t *testing.T) {
	dir := t.TempDir()
	if err := WriteState(dir, State{}); err != nil {
		t.Fatal(err)
	}

	enabledState, err := LoadOrMigrateState(dir)
	enabled := enabledState.ReconcilerEnabled
	if err != nil {
		t.Fatal(err)
	}
	if enabled {
		t.Fatal("expected enabled=false")
	}

	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()
	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)},
		},
	}

	n := newTestNLM(fetcher,
		WithClientIP(clientIP),
		WithEnabled(enabled),
		WithPollInterval(time.Hour),
		WithStateDir(dir),
	)

	ctx, cancel := context.WithCancel(context.Background())
	done := make(chan error, 1)
	go func() { done <- n.StartReconciler(ctx) }()

	time.Sleep(100 * time.Millisecond)
	cancel()
	_ = <-done

	if fetcher.calls != 0 {
		t.Fatalf("expected 0 fetch calls when restarted disabled, got %d", fetcher.calls)
	}
	if n.UnicastService != nil {
		t.Fatal("expected no provision when restarted disabled")
	}
}

// --- incremental group update tests ---

func TestReconcile_IncrementalUpdateOnGroupChange(t *testing.T) {
	devicePK := [32]byte{1}
	mcastGroupPK1 := [32]byte{2}
	mcastGroupPK2 := [32]byte{3}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	// Start with one publisher group.
	user := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
	user.Publishers = [][32]uint8{mcastGroupPK1}

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, nil)},
			Users:        []serviceability.User{user},
			MulticastGroups: []serviceability.MulticastGroup{
				{PubKey: mcastGroupPK1, MulticastIp: [4]uint8{239, 0, 0, 1}},
				{PubKey: mcastGroupPK2, MulticastIp: [4]uint8{239, 0, 0, 2}},
			},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.MulticastService == nil {
		t.Fatal("expected multicast service to be provisioned")
	}
	origService := n.MulticastService

	// Add a second publisher group — only groups changed, infra is the same.
	user.Publishers = [][32]uint8{mcastGroupPK1, mcastGroupPK2}
	fetcher.mu.Lock()
	fetcher.data.Users = []serviceability.User{user}
	fetcher.mu.Unlock()

	n.reconcile(context.Background())

	// Service pointer should be preserved (not re-created).
	if n.MulticastService != origService {
		t.Fatal("expected service pointer to be preserved during incremental update")
	}

	// ProvisionRequest should reflect the updated groups.
	pr := n.MulticastService.ProvisionRequest()
	if len(pr.MulticastPubGroups) != 2 {
		t.Fatalf("expected 2 pub groups after incremental update, got %d", len(pr.MulticastPubGroups))
	}
}

func TestReconcile_FullReprovisionOnInfraChange(t *testing.T) {
	devicePK := [32]byte{1}
	mcastGroupPK := [32]byte{2}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	user := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
	user.Publishers = [][32]uint8{mcastGroupPK}

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, nil)},
			Users:        []serviceability.User{user},
			MulticastGroups: []serviceability.MulticastGroup{
				{PubKey: mcastGroupPK, MulticastIp: [4]uint8{239, 0, 0, 1}},
			},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.MulticastService == nil {
		t.Fatal("expected multicast service to be provisioned")
	}
	origService := n.MulticastService

	// Change tunnel endpoint (infra change) — should trigger full reprovision.
	user.TunnelEndpoint = [4]uint8{10, 0, 0, 99}
	fetcher.mu.Lock()
	fetcher.data.Users = []serviceability.User{user}
	fetcher.mu.Unlock()

	n.reconcile(context.Background())

	if n.MulticastService == nil {
		t.Fatal("expected multicast service to still be provisioned after reprovision")
	}
	if n.MulticastService == origService {
		t.Fatal("expected service to be re-created (full reprovision) when infra changed")
	}
}

func TestReconcile_IncrementalUpdateFallbackToReprovision(t *testing.T) {
	devicePK := [32]byte{1}
	mcastGroupPK1 := [32]byte{2}
	mcastGroupPK2 := [32]byte{3}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	// Start as subscriber only.
	user := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
	user.Subscribers = [][32]uint8{mcastGroupPK1}

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, nil)},
			Users:        []serviceability.User{user},
			MulticastGroups: []serviceability.MulticastGroup{
				{PubKey: mcastGroupPK1, MulticastIp: [4]uint8{239, 0, 0, 1}},
				{PubKey: mcastGroupPK2, MulticastIp: [4]uint8{239, 0, 0, 2}},
			},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.MulticastService == nil {
		t.Fatal("expected multicast service to be provisioned")
	}
	origService := n.MulticastService

	// Gain publisher role (subscriber → subscriber+publisher). This is a role
	// transition that UpdateGroups will reject, forcing a full reprovision.
	user.Subscribers = [][32]uint8{mcastGroupPK1}
	user.Publishers = [][32]uint8{mcastGroupPK2}
	fetcher.mu.Lock()
	fetcher.data.Users = []serviceability.User{user}
	fetcher.mu.Unlock()

	n.reconcile(context.Background())

	if n.MulticastService == nil {
		t.Fatal("expected multicast service to still be provisioned after fallback reprovision")
	}
	if n.MulticastService == origService {
		t.Fatal("expected service to be re-created (fallback to full reprovision)")
	}
	pr := n.MulticastService.ProvisionRequest()
	if len(pr.MulticastPubGroups) != 1 {
		t.Fatalf("expected 1 pub group after reprovision, got %d", len(pr.MulticastPubGroups))
	}
}

// TestReconcile_DzPrefixChangeDoesNotReprovision covers malbeclabs/infra#2117.
// DoubleZeroPrefixes is the fleet-wide union of every device's dz_prefixes, so
// a single device being added or removed must not tear down the tunnel of a
// user that never reads the field — a teardown drops the kernel multicast
// memberships of consumers that join only at startup. EdgeFiltering does read
// it (it becomes IP rules) and must still be reprovisioned.
func TestReconcile_DzPrefixChangeDoesNotReprovision(t *testing.T) {
	tests := []struct {
		name            string
		userType        serviceability.UserUserType
		multicast       bool
		wantReprovision bool
	}{
		{name: "multicast", userType: serviceability.UserTypeMulticast, multicast: true},
		{name: "ibrl", userType: serviceability.UserTypeIBRL},
		{name: "edge filtering", userType: serviceability.UserTypeEdgeFiltering, wantReprovision: true},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			devicePK := [32]byte{1}
			newDevicePK := [32]byte{2}
			mcastGroupPK := [32]byte{3}
			clientIP := net.IPv4(1, 2, 3, 4).To4()

			user := testUser([4]uint8{1, 2, 3, 4}, devicePK, tt.userType, serviceability.UserStatusActivated)
			var mcastGroups []serviceability.MulticastGroup
			if tt.multicast {
				// The multicast service requires at least one group to set up.
				user.Publishers = [][32]uint8{mcastGroupPK}
				mcastGroups = []serviceability.MulticastGroup{{PubKey: mcastGroupPK, MulticastIp: [4]uint8{239, 0, 0, 1}}}
			}

			fetcher := &mockFetcher{
				data: &serviceability.ProgramData{
					GlobalConfig:    testGlobalConfig(),
					Devices:         []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
					Users:           []serviceability.User{user},
					MulticastGroups: mcastGroups,
				},
			}

			nl := &mockNetlink{}
			n := newTestNLMWithNetlink(nl, fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
			n.reconcile(context.Background())

			service := func() Provisioner {
				if tt.multicast {
					return n.MulticastService
				}
				return n.UnicastService
			}
			origService := service()
			if origService == nil {
				t.Fatal("expected service to be provisioned")
			}

			// A new device joins the fleet carrying its own dz prefix. Nothing
			// about this user's own device or tunnel changed.
			fetcher.mu.Lock()
			fetcher.data.Devices = append(fetcher.data.Devices,
				testDevice(newDevicePK, [4]uint8{5, 6, 7, 9}, [][5]uint8{{10, 1, 0, 0, 24}}))
			fetcher.mu.Unlock()

			n.reconcile(context.Background())

			if service() == nil {
				t.Fatal("expected service to still be provisioned")
			}

			if tt.wantReprovision {
				if service() == origService {
					t.Fatal("expected EdgeFiltering service to be re-created so its IP rules track the new prefix")
				}
				if nl.tunnelDeletes != 1 {
					t.Fatalf("expected 1 tunnel delete for EdgeFiltering reprovision, got %d", nl.tunnelDeletes)
				}
				pr := service().ProvisionRequest()
				if len(pr.DoubleZeroPrefixes) != 2 {
					t.Fatalf("expected 2 prefixes after reprovision, got %d", len(pr.DoubleZeroPrefixes))
				}
				return
			}

			if service() != origService {
				t.Fatal("expected service to be preserved when only the fleet-wide prefix set changed")
			}
			if nl.tunnelDeletes != 0 {
				t.Fatalf("expected no tunnel teardown, got %d tunnel deletes", nl.tunnelDeletes)
			}
		})
	}
}

// TestReconcile_IncrementalUpdateWithConcurrentDzPrefixChange is the realistic
// shape of malbeclabs/infra#2117: a device add lands in the same reconcile as a
// group change. The group update must still be applied incrementally rather
// than escalating to a full reprovision.
func TestReconcile_IncrementalUpdateWithConcurrentDzPrefixChange(t *testing.T) {
	devicePK := [32]byte{1}
	newDevicePK := [32]byte{2}
	mcastGroupPK1 := [32]byte{3}
	mcastGroupPK2 := [32]byte{4}
	clientIP := net.IPv4(1, 2, 3, 4).To4()

	user := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
	user.Publishers = [][32]uint8{mcastGroupPK1}

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{user},
			MulticastGroups: []serviceability.MulticastGroup{
				{PubKey: mcastGroupPK1, MulticastIp: [4]uint8{239, 0, 0, 1}},
				{PubKey: mcastGroupPK2, MulticastIp: [4]uint8{239, 0, 0, 2}},
			},
		},
	}

	nl := &mockNetlink{}
	n := newTestNLMWithNetlink(nl, fetcher, WithClientIP(clientIP), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.MulticastService == nil {
		t.Fatal("expected multicast service to be provisioned")
	}
	origService := n.MulticastService

	user.Publishers = [][32]uint8{mcastGroupPK1, mcastGroupPK2}
	fetcher.mu.Lock()
	fetcher.data.Users = []serviceability.User{user}
	fetcher.data.Devices = append(fetcher.data.Devices,
		testDevice(newDevicePK, [4]uint8{5, 6, 7, 9}, [][5]uint8{{10, 1, 0, 0, 24}}))
	fetcher.mu.Unlock()

	n.reconcile(context.Background())

	if n.MulticastService != origService {
		t.Fatal("expected service pointer to be preserved during incremental update")
	}
	if nl.tunnelDeletes != 0 {
		t.Fatalf("expected no tunnel teardown, got %d tunnel deletes", nl.tunnelDeletes)
	}
	pr := n.MulticastService.ProvisionRequest()
	if len(pr.MulticastPubGroups) != 2 {
		t.Fatalf("expected 2 pub groups after incremental update, got %d", len(pr.MulticastPubGroups))
	}
}

// --- helpers to pre-provision services ---

func provisionUnicast(t *testing.T, n *NetlinkManager) {
	t.Helper()
	pr := api.ProvisionRequest{
		UserType:           api.UserTypeIBRL,
		TunnelSrc:          net.IPv4(1, 1, 1, 1),
		TunnelDst:          net.IPv4(2, 2, 2, 2),
		TunnelNet:          &net.IPNet{IP: net.IPv4(169, 254, 0, 0), Mask: net.CIDRMask(31, 32)},
		DoubleZeroIP:       net.IPv4(10, 0, 0, 1),
		DoubleZeroPrefixes: []*net.IPNet{{IP: net.IPv4(10, 0, 0, 0), Mask: net.CIDRMask(24, 32)}},
	}
	if err := n.Provision(pr); err != nil {
		t.Fatalf("failed to pre-provision unicast: %v", err)
	}
}

func provisionMulticast(t *testing.T, n *NetlinkManager) {
	t.Helper()
	pr := api.ProvisionRequest{
		UserType:           api.UserTypeMulticast,
		TunnelSrc:          net.IPv4(1, 1, 1, 1),
		TunnelDst:          net.IPv4(2, 2, 2, 2),
		TunnelNet:          &net.IPNet{IP: net.IPv4(169, 254, 0, 0), Mask: net.CIDRMask(31, 32)},
		DoubleZeroIP:       net.IPv4(10, 0, 0, 1),
		DoubleZeroPrefixes: []*net.IPNet{{IP: net.IPv4(10, 0, 0, 0), Mask: net.CIDRMask(24, 32)}},
		MulticastSubGroups: []net.IP{net.IPv4(239, 0, 0, 1)},
	}
	if err := n.Provision(pr); err != nil {
		t.Fatalf("failed to pre-provision multicast: %v", err)
	}
}

// --- client IP pinning (POST /enable with a client_ip body) ---

// withAssignedIPs makes isLocallyAssigned report exactly ips for the duration of a test, so
// the handler's validation can be exercised without depending on this machine's interfaces.
func withAssignedIPs(t *testing.T, ips ...string) {
	t.Helper()
	prev := isLocallyAssigned
	isLocallyAssigned = func(ip net.IP) (bool, error) {
		return slices.Contains(ips, ip.String()), nil
	}
	t.Cleanup(func() { isLocallyAssigned = prev })
}

// readState reads the persisted reconciler state written by the enable/disable handlers.
func readState(t *testing.T, dir string) State {
	t.Helper()
	data, err := os.ReadFile(filepath.Join(dir, stateFileName))
	if err != nil {
		t.Fatalf("reading state file: %v", err)
	}
	var s State
	if err := json.Unmarshal(data, &s); err != nil {
		t.Fatalf("parsing state file: %v", err)
	}
	return s
}

func TestServeEnable_PinsClientIP(t *testing.T) {
	withAssignedIPs(t, "5.6.7.8")
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir)

	req := httptest.NewRequest(http.MethodPost, "/enable", strings.NewReader(`{"client_ip":"5.6.7.8"}`))
	w := httptest.NewRecorder()
	n.ServeEnable(w, req)

	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", w.Code, w.Body.String())
	}
	if got := n.ClientIP().String(); got != "5.6.7.8" {
		t.Fatalf("expected client IP 5.6.7.8, got %s", got)
	}
	if st := readState(t, dir); !st.ReconcilerEnabled || st.ClientIP != "5.6.7.8" {
		t.Fatalf("expected the pin persisted, got %+v", st)
	}
}

// A body-less enable is what every pre-pin client sends; it must still work and must leave
// the discovered address alone.
func TestServeEnable_NoBodyLeavesClientIPAlone(t *testing.T) {
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir)

	req := httptest.NewRequest(http.MethodPost, "/enable", nil)
	w := httptest.NewRecorder()
	n.ServeEnable(w, req)

	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", w.Code, w.Body.String())
	}
	if got := n.ClientIP().String(); got != "1.2.3.4" {
		t.Fatalf("expected the discovered IP 1.2.3.4 to survive, got %s", got)
	}
	if st := readState(t, dir); st.ClientIP != "" {
		t.Fatalf("expected no pin persisted, got %q", st.ClientIP)
	}
}

// A rejected address must leave both the daemon and the state file untouched.
func TestServeEnable_InvalidClientIPChangesNothing(t *testing.T) {
	for _, body := range []string{`{"client_ip":"not-an-ip"}`, `{"client_ip":"::1"}`} {
		dir := t.TempDir()
		n := newTestNLMForHTTP(dir)

		req := httptest.NewRequest(http.MethodPost, "/enable", strings.NewReader(body))
		w := httptest.NewRecorder()
		n.ServeEnable(w, req)

		if w.Code != http.StatusBadRequest {
			t.Fatalf("body %s: expected 400, got %d: %s", body, w.Code, w.Body.String())
		}
		if got := n.ClientIP().String(); got != "1.2.3.4" {
			t.Fatalf("body %s: expected client IP unchanged, got %s", body, got)
		}
		if _, err := os.ReadFile(filepath.Join(dir, stateFileName)); !os.IsNotExist(err) {
			t.Fatalf("body %s: expected no state file written, got err %v", body, err)
		}
		if n.Enabled() {
			t.Fatalf("body %s: expected the reconciler to stay disabled", body)
		}
	}
}

// A disable turns the reconciler off and nothing else. The pin is host configuration, and
// dropping it from disk while the running daemon kept using it is what would make the next
// restart tear the tunnel down.
func TestServeDisable_KeepsPin(t *testing.T) {
	withAssignedIPs(t, "5.6.7.8")
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir)

	enableReq := httptest.NewRequest(http.MethodPost, "/enable", strings.NewReader(`{"client_ip":"5.6.7.8"}`))
	n.ServeEnable(httptest.NewRecorder(), enableReq)

	w := httptest.NewRecorder()
	n.ServeDisable(w, httptest.NewRequest(http.MethodPost, "/disable", nil))
	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", w.Code, w.Body.String())
	}
	if st := readState(t, dir); st.ReconcilerEnabled || st.ClientIP != "5.6.7.8" {
		t.Fatalf("expected the reconciler disabled and the pin kept, got %+v", st)
	}
}

// The regression: an ordinary `connect` (or `doublezero enable`) sends no client_ip, and
// must not blank the pin the daemon is still using. Persisting the request instead of the
// pin in effect left the daemon and the state file disagreeing, which showed up only at the
// next restart — discovery took over and the tunnel went away.
func TestServeEnable_NoBodyKeepsPersistedPin(t *testing.T) {
	withAssignedIPs(t, "5.6.7.8")
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir)

	n.ServeEnable(httptest.NewRecorder(), httptest.NewRequest(http.MethodPost, "/enable", strings.NewReader(`{"client_ip":"5.6.7.8"}`)))

	w := httptest.NewRecorder()
	n.ServeEnable(w, httptest.NewRequest(http.MethodPost, "/enable", nil))
	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", w.Code, w.Body.String())
	}
	if got := n.ClientIP().String(); got != "5.6.7.8" {
		t.Fatalf("expected the pinned address still in use, got %s", got)
	}
	if st := readState(t, dir); st.ClientIP != "5.6.7.8" {
		t.Fatalf("expected the pin preserved on disk, got %q", st.ClientIP)
	}
}

// The full cycle an operator runs: pin, disconnect, reconnect without the flag. The address
// in use and the one on disk have to agree at every step, so that a restart at any point
// resumes on the same address.
func TestServeEnable_PinSurvivesDisableEnableCycle(t *testing.T) {
	withAssignedIPs(t, "5.6.7.8")
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir)

	n.ServeEnable(httptest.NewRecorder(), httptest.NewRequest(http.MethodPost, "/enable", strings.NewReader(`{"client_ip":"5.6.7.8"}`)))
	n.ServeDisable(httptest.NewRecorder(), httptest.NewRequest(http.MethodPost, "/disable", nil))
	n.ServeEnable(httptest.NewRecorder(), httptest.NewRequest(http.MethodPost, "/enable", nil))

	if got := n.ClientIP().String(); got != "5.6.7.8" {
		t.Fatalf("expected the pinned address still in use, got %s", got)
	}
	st := readState(t, dir)
	if !st.ReconcilerEnabled || st.ClientIP != "5.6.7.8" {
		t.Fatalf("expected enabled with the pin intact, got %+v", st)
	}
	if got := n.PinnedClientIP(); got != st.ClientIP {
		t.Fatalf("daemon pin %q disagrees with the state file %q", got, st.ClientIP)
	}
}

// A pin restored from disk is the pin in effect, so a body-less enable from a fresh daemon
// preserves it rather than blanking a file it never read back.
func TestServeEnable_NoBodyKeepsRestoredPin(t *testing.T) {
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir, WithPinnedClientIP("5.6.7.8"))

	w := httptest.NewRecorder()
	n.ServeEnable(w, httptest.NewRequest(http.MethodPost, "/enable", nil))
	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", w.Code, w.Body.String())
	}
	if st := readState(t, dir); st.ClientIP != "5.6.7.8" {
		t.Fatalf("expected the restored pin preserved, got %q", st.ClientIP)
	}
}

// Pinning on an already-enabled daemon is the `connect --client-ip` case: SetEnabled alone
// would swallow it because the enabled state is unchanged.
func TestSetReconcilerState_DeliversPinWhenAlreadyEnabled(t *testing.T) {
	n := newTestNLMForHTTP(t.TempDir())
	n.enabled.Store(true)

	n.SetReconcilerState(true, net.IPv4(5, 6, 7, 8).To4())

	if got := n.ClientIP().String(); got != "5.6.7.8" {
		t.Fatalf("expected the pin applied synchronously, got %s", got)
	}

	select {
	case cmd := <-n.enableCh:
		if !cmd.enabled {
			t.Fatal("expected the command to keep the reconciler enabled")
		}
		if !cmd.clientIPChanged {
			t.Fatal("expected the command to flag the client IP change")
		}
	default:
		t.Fatal("expected a command on the channel")
	}
}

// Without a pin, an unchanged enabled state stays a no-op.
func TestSetReconcilerState_NoOpWithoutPin(t *testing.T) {
	n := newTestNLMForHTTP(t.TempDir())
	n.enabled.Store(true)

	n.SetReconcilerState(true, nil)

	select {
	case cmd := <-n.enableCh:
		t.Fatalf("expected no command, got %+v", cmd)
	default:
	}
}

func TestState_ClientIPRoundTrip(t *testing.T) {
	dir := t.TempDir()
	if err := WriteState(dir, State{ReconcilerEnabled: true, ClientIP: "5.6.7.8"}); err != nil {
		t.Fatalf("WriteState: %v", err)
	}
	st, err := LoadOrMigrateState(dir)
	if err != nil {
		t.Fatalf("LoadOrMigrateState: %v", err)
	}
	if !st.ReconcilerEnabled || st.ClientIP != "5.6.7.8" {
		t.Fatalf("expected the pin to round-trip, got %+v", st)
	}
}

// An address the host does not hold cannot become the tunnel source, so the daemon refuses it
// even though the CLI is supposed to have checked first.
func TestServeEnable_RejectsClientIPNotOnThisHost(t *testing.T) {
	withAssignedIPs(t, "1.2.3.4")
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir)

	req := httptest.NewRequest(http.MethodPost, "/enable", strings.NewReader(`{"client_ip":"5.6.7.8"}`))
	w := httptest.NewRecorder()
	n.ServeEnable(w, req)

	if w.Code != http.StatusBadRequest {
		t.Fatalf("expected 400, got %d: %s", w.Code, w.Body.String())
	}
	if got := n.ClientIP().String(); got != "1.2.3.4" {
		t.Fatalf("expected client IP unchanged, got %s", got)
	}
	if _, err := os.ReadFile(filepath.Join(dir, stateFileName)); !os.IsNotExist(err) {
		t.Fatalf("expected no state file written, got err %v", err)
	}
	if n.Enabled() {
		t.Fatal("expected the reconciler to stay disabled")
	}
}

// A private address can be genuinely held by this host and still be useless as a pin: no
// Activated user can exist at one, because create_ibrl_user rejects a non-global client_ip. Accepting
// it would tear down the host's services, persist, and survive every restart.
func TestServeEnable_RejectsNonGlobalClientIP(t *testing.T) {
	withAssignedIPs(t, "1.2.3.4", "192.168.1.50")
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir)

	req := httptest.NewRequest(http.MethodPost, "/enable", strings.NewReader(`{"client_ip":"192.168.1.50"}`))
	w := httptest.NewRecorder()
	n.ServeEnable(w, req)

	if w.Code != http.StatusBadRequest {
		t.Fatalf("expected 400, got %d: %s", w.Code, w.Body.String())
	}
	if !strings.Contains(w.Body.String(), "globally routable") {
		t.Fatalf("expected the reason to name routability, got %s", w.Body.String())
	}
	if got := n.ClientIP().String(); got != "1.2.3.4" {
		t.Fatalf("expected client IP unchanged, got %s", got)
	}
	if _, err := os.ReadFile(filepath.Join(dir, stateFileName)); !os.IsNotExist(err) {
		t.Fatalf("expected no state file written, got err %v", err)
	}
	if n.Enabled() {
		t.Fatal("expected the reconciler to stay disabled")
	}
}

// Enumeration failing is not the same as the address being absent: the daemon cannot verify,
// so it refuses rather than provisioning against an unverified address.
func TestServeEnable_EnumerationFailureIsFatal(t *testing.T) {
	prev := isLocallyAssigned
	isLocallyAssigned = func(net.IP) (bool, error) { return false, fmt.Errorf("netlink unavailable") }
	t.Cleanup(func() { isLocallyAssigned = prev })

	n := newTestNLMForHTTP(t.TempDir())
	req := httptest.NewRequest(http.MethodPost, "/enable", strings.NewReader(`{"client_ip":"5.6.7.8"}`))
	w := httptest.NewRecorder()
	n.ServeEnable(w, req)

	if w.Code != http.StatusInternalServerError {
		t.Fatalf("expected 500, got %d: %s", w.Code, w.Body.String())
	}
}

// The daemon's own -client-ip flag outranks a pin at startup, so a pin that differs from it
// would work until the next restart and then be replaced silently, leaving the host on an
// address no onchain user matches. Refused up front instead, naming the flag, because editing
// the unit file is the only way out and nothing else would say so.
func TestServeEnable_RefusesPinConflictingWithClientIPFlag(t *testing.T) {
	withAssignedIPs(t, "5.6.7.8", "9.10.11.12")
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir, WithClientIPFlag("9.10.11.12"))

	req := httptest.NewRequest(http.MethodPost, "/enable", strings.NewReader(`{"client_ip":"5.6.7.8"}`))
	w := httptest.NewRecorder()
	n.ServeEnable(w, req)

	if w.Code != http.StatusConflict {
		t.Fatalf("expected 409, got %d: %s", w.Code, w.Body.String())
	}
	if !strings.Contains(w.Body.String(), "-client-ip 9.10.11.12") {
		t.Fatalf("expected the reason to name the flag and its address, got %s", w.Body.String())
	}
	if got := n.ClientIP().String(); got != "1.2.3.4" {
		t.Fatalf("expected client IP unchanged, got %s", got)
	}
	if _, err := os.ReadFile(filepath.Join(dir, stateFileName)); !os.IsNotExist(err) {
		t.Fatalf("expected no state file written, got err %v", err)
	}
	if n.Enabled() {
		t.Fatal("expected the reconciler to stay disabled")
	}
}

// Pinning the address the flag already names is not a conflict: it asks for what the host is
// going to do anyway, and refusing it would fail a `connect --client-ip` that is correct.
func TestServeEnable_AcceptsPinMatchingClientIPFlag(t *testing.T) {
	withAssignedIPs(t, "9.10.11.12")
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir, WithClientIPFlag("9.10.11.12"))

	req := httptest.NewRequest(http.MethodPost, "/enable", strings.NewReader(`{"client_ip":"9.10.11.12"}`))
	w := httptest.NewRecorder()
	n.ServeEnable(w, req)

	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", w.Code, w.Body.String())
	}
	if got := n.ClientIP().String(); got != "9.10.11.12" {
		t.Fatalf("expected the pin adopted, got %s", got)
	}
	if st := readState(t, dir); st.ClientIP != "9.10.11.12" {
		t.Fatalf("expected the pin persisted, got %+v", st)
	}
}

// A unit file can spell the flag's address in a form net.IP canonicalizes differently — the
// IPv4-in-IPv6 form is the one that reaches here, since DiscoverClientIP refuses the spellings
// net.ParseIP rejects outright. Comparing the raw string would 409 a pin naming the very
// address the flag already carries, and send the operator off to edit systemd for nothing.
func TestServeEnable_FlagConflictComparesAddressesNotStrings(t *testing.T) {
	withAssignedIPs(t, "9.10.11.12")
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir, WithClientIPFlag("::ffff:9.10.11.12"))

	req := httptest.NewRequest(http.MethodPost, "/enable", strings.NewReader(`{"client_ip":"9.10.11.12"}`))
	w := httptest.NewRecorder()
	n.ServeEnable(w, req)

	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", w.Code, w.Body.String())
	}
	if got := n.ClientIP().String(); got != "9.10.11.12" {
		t.Fatalf("expected the pin adopted, got %s", got)
	}
}

// The flag constrains pins, not the body-less enable every pre-pin client sends.
func TestServeEnable_NoBodyUnaffectedByClientIPFlag(t *testing.T) {
	dir := t.TempDir()
	n := newTestNLMForHTTP(dir, WithClientIPFlag("9.10.11.12"))

	w := httptest.NewRecorder()
	n.ServeEnable(w, httptest.NewRequest(http.MethodPost, "/enable", nil))

	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", w.Code, w.Body.String())
	}
	if st := readState(t, dir); !st.ReconcilerEnabled || st.ClientIP != "" {
		t.Fatalf("expected enabled with no pin, got %+v", st)
	}
}

// A body-less enable must not be subjected to the assignment check: the daemon's own
// discovered address is not a caller-supplied claim, and on a NAT'd host it is legitimately
// not on any local interface.
func TestServeEnable_NoBodySkipsAssignmentCheck(t *testing.T) {
	called := false
	prev := isLocallyAssigned
	isLocallyAssigned = func(net.IP) (bool, error) { called = true; return false, nil }
	t.Cleanup(func() { isLocallyAssigned = prev })

	n := newTestNLMForHTTP(t.TempDir())
	w := httptest.NewRecorder()
	n.ServeEnable(w, httptest.NewRequest(http.MethodPost, "/enable", nil))

	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", w.Code, w.Body.String())
	}
	if called {
		t.Fatal("expected no assignment check for a body-less enable")
	}
}

func TestIsLocallyAssigned(t *testing.T) {
	// Loopback is assigned and up on every host this runs on.
	ok, err := IsLocallyAssigned(net.IPv4(127, 0, 0, 1))
	if err != nil {
		t.Fatalf("IsLocallyAssigned(127.0.0.1): %v", err)
	}
	if !ok {
		t.Fatal("expected 127.0.0.1 to be reported as locally assigned")
	}

	// A routable address no host legitimately holds on an interface.
	ok, err = IsLocallyAssigned(net.IPv4(8, 8, 8, 8))
	if err != nil {
		t.Fatalf("IsLocallyAssigned(8.8.8.8): %v", err)
	}
	if ok {
		t.Fatal("expected 8.8.8.8 not to be reported as locally assigned")
	}
}

func TestReconcile_SkipsForeignOwnedUser(t *testing.T) {
	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()
	localOwner := [32]byte{10}
	foreignOwner := [32]byte{20}

	foreignUnicast := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)
	foreignUnicast.Owner = foreignOwner
	foreignMulticast := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeMulticast, serviceability.UserStatusActivated)
	foreignMulticast.Owner = foreignOwner

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{foreignUnicast, foreignMulticast},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPinnedOwner(base58.Encode(localOwner[:])), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.UnicastService != nil {
		t.Fatal("expected no unicast service for foreign-owned user")
	}
	if n.MulticastService != nil {
		t.Fatal("expected no multicast service for foreign-owned user")
	}
}

func TestReconcile_AdoptsMatchingOwnerUser(t *testing.T) {
	devicePK := [32]byte{1}
	clientIP := net.IPv4(1, 2, 3, 4).To4()
	localOwner := [32]byte{10}
	foreignOwner := [32]byte{20}

	foreignUser := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)
	foreignUser.Owner = foreignOwner
	ownUser := testUser([4]uint8{1, 2, 3, 4}, devicePK, serviceability.UserTypeIBRL, serviceability.UserStatusActivated)
	ownUser.Owner = localOwner

	fetcher := &mockFetcher{
		data: &serviceability.ProgramData{
			GlobalConfig: testGlobalConfig(),
			Devices:      []serviceability.Device{testDevice(devicePK, [4]uint8{5, 6, 7, 8}, [][5]uint8{{10, 0, 0, 0, 24}})},
			Users:        []serviceability.User{foreignUser, ownUser},
		},
	}

	n := newTestNLM(fetcher, WithClientIP(clientIP), WithPinnedOwner(base58.Encode(localOwner[:])), WithPollInterval(time.Second))
	n.reconcile(context.Background())

	if n.UnicastService == nil {
		t.Fatal("expected unicast service to be provisioned for matching-owner user")
	}
}

func TestServeEnable_PinsAndPersistsOwner(t *testing.T) {
	dir := t.TempDir()
	ownerBytes := [32]byte{42}
	ownerB58 := base58.Encode(ownerBytes[:])

	n := newTestNLMForHTTP(dir)

	// Invalid owner must be rejected with 400.
	wBad := httptest.NewRecorder()
	n.ServeEnable(wBad, httptest.NewRequest(http.MethodPost, "/enable", strings.NewReader(`{"owner":"not-valid-base58-0OIl"}`)))
	if wBad.Code != http.StatusBadRequest {
		t.Fatalf("expected 400 for invalid owner, got %d: %s", wBad.Code, wBad.Body.String())
	}

	// Valid owner is pinned and persisted.
	w := httptest.NewRecorder()
	n.ServeEnable(w, httptest.NewRequest(http.MethodPost, "/enable", strings.NewReader(fmt.Sprintf(`{"owner":%q}`, ownerB58))))
	if w.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", w.Code, w.Body.String())
	}
	if got := n.PinnedOwner(); got != ownerB58 {
		t.Fatalf("expected pinned owner %q, got %q", ownerB58, got)
	}
	if st := readState(t, dir); st.Owner != ownerB58 || !st.ReconcilerEnabled {
		t.Fatalf("unexpected persisted state: %+v", st)
	}

	// Disable preserves the pinned owner.
	wDis := httptest.NewRecorder()
	n.ServeDisable(wDis, httptest.NewRequest(http.MethodPost, "/disable", nil))
	if wDis.Code != http.StatusOK {
		t.Fatalf("expected 200 on disable, got %d", wDis.Code)
	}
	if st := readState(t, dir); st.Owner != ownerB58 || st.ReconcilerEnabled {
		t.Fatalf("expected owner preserved across disable, got %+v", st)
	}
}
