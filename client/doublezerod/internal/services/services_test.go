package services_test

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"log/slog"
	"net"
	"syscall"
	"testing"
	"time"

	"github.com/google/go-cmp/cmp"
	"github.com/jwhited/corebgp"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/api"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/bgp"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/multicast"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/pim"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/routing"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/services"
	"golang.org/x/sys/unix"
)

// Provisioner mirrors the manager.Provisioner interface so we can test
// services without importing the manager package (which calls
// NewMulticastService with the old arity while Task 5 is pending).
type Provisioner interface {
	Setup(*api.ProvisionRequest) error
	Teardown() error
	Status() (*api.StatusResponse, error)
	ProvisionRequest() *api.ProvisionRequest
}

// createTestService constructs the appropriate service for the given user type,
// replacing manager.CreateService so that the test package does not import
// manager (which currently fails to compile because it calls NewMulticastService
// with the old arity — that is fixed in Task 5).
func createTestService(u api.UserType, bgp services.BGPReaderWriter, nl routing.Netlinker, p services.PIMWriter, hb services.HeartbeatWriter) (Provisioner, error) {
	switch u {
	case api.UserTypeIBRL:
		return services.NewIBRLService(bgp, nl), nil
	case api.UserTypeIBRLWithAllocatedIP:
		return services.NewIBRLServiceWithAllocatedAddress(bgp, nl), nil
	case api.UserTypeEdgeFiltering:
		return services.NewEdgeFilteringService(bgp, nl), nil
	case api.UserTypeMulticast:
		return services.NewMulticastService(bgp, nl, p, hb, &mockRegister{}), nil
	default:
		return nil, fmt.Errorf("unsupported user type: %s", u)
	}
}

type MockBgpServer struct {
	deletedPeer net.IP
	addPeer     *bgp.PeerConfig
}

func (m *MockBgpServer) Serve(lis []net.Listener) error { return nil }
func (m *MockBgpServer) AddPeer(p *bgp.PeerConfig, nlri []bgp.NLRI) error {
	m.addPeer = p
	return nil
}

func (m *MockBgpServer) DeletePeer(ip net.IP) error {
	m.deletedPeer = ip
	return nil
}
func (m *MockBgpServer) GetPeerStatus(net.IP) bgp.Session { return bgp.Session{} }
func (m *MockBgpServer) Close()                           {}
func (m *MockBgpServer) GetPeers() []corebgp.PeerConfig   { return []corebgp.PeerConfig{} }

type MockNetlink struct {
	routes        []*routing.Route
	routesAdded   []*routing.Route
	routesRemoved []*routing.Route
	tunAdded      *routing.Tunnel
	tunRemoved    *routing.Tunnel
	tunAddrAdded  []MockTunAddr
	tunUp         bool
	ruleAdded     []*routing.IPRule
	ruleRemoved   []*routing.IPRule
	rpFilter      map[string]int
	groOff        []string
	greDropped    []string
	tunAddErr     error
	groErr        error
	greDropErr    error
	callLog       []string
}

type MockTunAddr struct {
	IP    string
	Scope int
}

func (m *MockNetlink) TunnelAdd(t *routing.Tunnel) error {
	m.tunAdded = t
	return m.tunAddErr
}

func (m *MockNetlink) TunnelDown(t *routing.Tunnel) error {
	m.callLog = append(m.callLog, "TunnelDown")
	return nil
}

func (m *MockNetlink) TunnelDelete(n *routing.Tunnel) error {
	m.callLog = append(m.callLog, "TunnelDelete")
	m.tunRemoved = n
	return nil
}

func (m *MockNetlink) TunnelAddrAdd(t *routing.Tunnel, ip string, scope int) error {
	m.tunAddrAdded = append(m.tunAddrAdded, MockTunAddr{IP: ip, Scope: scope})
	return nil
}

func (m *MockNetlink) TunnelUp(t *routing.Tunnel) error {
	m.callLog = append(m.callLog, "TunnelUp")
	m.tunUp = true
	return nil
}

func (m *MockNetlink) RouteAdd(r *routing.Route) error {
	m.routesAdded = append(m.routesAdded, r)
	return nil
}

func (m *MockNetlink) RouteDelete(n *routing.Route) error {
	m.callLog = append(m.callLog, "RouteDelete")
	m.routesRemoved = append(m.routesRemoved, n)
	return nil
}

func (m *MockNetlink) RouteGet(net.IP) ([]*routing.Route, error) {
	return m.routes, nil
}

func (m *MockNetlink) RuleAdd(r *routing.IPRule) error {
	m.ruleAdded = append(m.ruleAdded, r)
	return nil
}

func (m *MockNetlink) RuleDel(n *routing.IPRule) error {
	m.callLog = append(m.callLog, "RuleDel")
	m.ruleRemoved = append(m.ruleRemoved, n)
	return nil
}

func (m *MockNetlink) RouteByProtocol(protocol int) ([]*routing.Route, error) {
	return m.routes, nil
}

func (m *MockNetlink) LinkSetRPFilter(ifname string, mode int) error {
	if m.rpFilter == nil {
		m.rpFilter = map[string]int{}
	}
	m.rpFilter[ifname] = mode
	return nil
}

func (m *MockNetlink) LinkDisableGRO(ifname string) error {
	m.callLog = append(m.callLog, "LinkDisableGRO")
	m.groOff = append(m.groOff, ifname)
	return m.groErr
}

func (m *MockNetlink) LinkDropGRE(ifname string) error {
	m.callLog = append(m.callLog, "LinkDropGRE")
	m.greDropped = append(m.greDropped, ifname)
	return m.greDropErr
}

type MockPIMServer struct{}

func (m *MockPIMServer) Start(conn pim.RawConner, iface string, tunnelAddr net.IP, group []net.IP) error {
	return nil
}

func (m *MockPIMServer) UpdateGroups(groups []net.IP) error {
	return nil
}

func (m *MockPIMServer) Close() error {
	return nil
}

type MockHeartbeatSender struct {
	started bool
	closed  bool
	iface   string
	srcIP   net.IP
	groups  []net.IP
	ttl     int
}

func (m *MockHeartbeatSender) Start(iface string, srcIP net.IP, groups []net.IP, ttl int, interval time.Duration) error {
	m.started = true
	m.iface = iface
	m.srcIP = srcIP
	m.groups = groups
	m.ttl = ttl
	return nil
}

func (m *MockHeartbeatSender) UpdateGroups(groups []net.IP) error {
	m.closed = true
	m.started = true
	m.groups = groups
	return nil
}

func (m *MockHeartbeatSender) Close() error {
	m.closed = true
	return nil
}

type mockRegister struct {
	started bool
	iface   string
	rp      net.IP
	groups  []net.IP
	dport   int
	closed  bool
	updated [][]net.IP
}

func (m *mockRegister) Start(iface string, srcOverlay, innerSrc net.IP, groups []net.IP, rp net.IP, dport int, payload []byte, interval time.Duration) error {
	m.started = true
	m.iface = iface
	m.rp = rp
	m.groups = groups
	m.dport = dport
	return nil
}

func (m *mockRegister) UpdateGroups(groups []net.IP) error {
	m.updated = append(m.updated, groups)
	return nil
}

func (m *mockRegister) Close() error {
	m.closed = true
	return nil
}

func TestServices(t *testing.T) {
	tests := []struct {
		name                string
		provisioningRequest *api.ProvisionRequest
		userType            api.UserType
		expectError         bool
		wantRulesAdded      []*routing.IPRule
		wantRulesRemoved    []*routing.IPRule
		wantRoutesAdded     []*routing.Route
		wantRoutesRemoved   []*routing.Route
		wantTunAddrAdded    []MockTunAddr
		wantTunAdded        *routing.Tunnel
		wantTunUp           bool
		wantTunRemoved      *routing.Tunnel
		wantRPFilter        map[string]int
		wantPeerConfig      *bgp.PeerConfig
		wantPeerRemoved     net.IP
	}{
		{
			name: "provision_ibrl",
			provisioningRequest: &api.ProvisionRequest{
				UserType:  api.UserTypeIBRL,
				TunnelSrc: net.IPv4(192, 168, 1, 1),
				TunnelDst: net.IPv4(192, 168, 1, 2),
				TunnelNet: &net.IPNet{
					IP:   net.IPv4(169, 254, 0, 0),
					Mask: net.CIDRMask(31, 32),
				},
				DoubleZeroIP:       net.IPv4(192, 168, 1, 1),
				DoubleZeroPrefixes: []*net.IPNet{},
				BgpLocalAsn:        65000,
				BgpRemoteAsn:       65001,
			},
			userType:    api.UserTypeIBRL,
			expectError: false,
			wantTunAdded: &routing.Tunnel{
				Name:           "doublezero0",
				EncapType:      routing.GRE,
				LocalUnderlay:  net.IPv4(192, 168, 1, 1),
				RemoteUnderlay: net.IPv4(192, 168, 1, 2),
				LocalOverlay:   net.IPv4(169, 254, 0, 1),
				RemoteOverlay:  net.IPv4(169, 254, 0, 0),
				MTU:            routing.GREMTU,
			},
			wantTunAddrAdded: []MockTunAddr{{IP: "169.254.0.1/31", Scope: syscall.RT_SCOPE_LINK}},
			wantTunUp:        true,
			wantRPFilter:     map[string]int{"doublezero0": routing.RPFilterLoose},
			wantRulesAdded:   nil,
			wantRoutesAdded:  nil,
			wantPeerConfig: &bgp.PeerConfig{
				LocalAddress:         net.IPv4(169, 254, 0, 1),
				RemoteAddress:        net.IPv4(169, 254, 0, 0),
				LocalAs:              65000,
				RemoteAs:             65001,
				RouteSrc:             net.IPv4(192, 168, 1, 1),
				RouteTable:           syscall.RT_TABLE_MAIN,
				NoUninstall:          false,
				Interface:            "doublezero0",
				AllowLivenessEnabled: true,
			},
			wantTunRemoved: &routing.Tunnel{
				Name:           "doublezero0",
				EncapType:      routing.GRE,
				LocalUnderlay:  net.IPv4(192, 168, 1, 1),
				RemoteUnderlay: net.IPv4(192, 168, 1, 2),
				LocalOverlay:   net.IPv4(169, 254, 0, 1),
				RemoteOverlay:  net.IPv4(169, 254, 0, 0),
				MTU:            routing.GREMTU,
			},
			wantPeerRemoved: net.IP{169, 254, 0, 0},
		},
		{
			name: "provision_ibrl_with_allocated_ip",
			provisioningRequest: &api.ProvisionRequest{
				UserType:  api.UserTypeIBRLWithAllocatedIP,
				TunnelSrc: net.IPv4(192, 168, 1, 0),
				TunnelDst: net.IPv4(192, 168, 1, 1),
				TunnelNet: &net.IPNet{
					IP:   net.IPv4(169, 254, 0, 0),
					Mask: net.CIDRMask(31, 32),
				},
				DoubleZeroIP:       net.IPv4(192, 168, 1, 0),
				DoubleZeroPrefixes: []*net.IPNet{},
				BgpLocalAsn:        65000,
				BgpRemoteAsn:       65001,
			},
			userType:    api.UserTypeIBRLWithAllocatedIP,
			expectError: false,
			wantTunAdded: &routing.Tunnel{
				Name:           "doublezero0",
				EncapType:      routing.GRE,
				LocalUnderlay:  net.IPv4(192, 168, 1, 0),
				RemoteUnderlay: net.IPv4(192, 168, 1, 1),
				LocalOverlay:   net.IPv4(169, 254, 0, 1),
				RemoteOverlay:  net.IPv4(169, 254, 0, 0),
				MTU:            routing.GREMTU,
			},
			wantTunAddrAdded: []MockTunAddr{{IP: "169.254.0.1/31", Scope: syscall.RT_SCOPE_LINK}, {IP: "192.168.1.0/32", Scope: syscall.RT_SCOPE_UNIVERSE}},
			wantTunUp:        true,
			wantRPFilter:     map[string]int{"doublezero0": routing.RPFilterLoose},
			wantRulesAdded:   nil,
			wantRoutesAdded:  nil,
			wantPeerConfig: &bgp.PeerConfig{
				LocalAddress:         net.IPv4(169, 254, 0, 1),
				RemoteAddress:        net.IPv4(169, 254, 0, 0),
				LocalAs:              65000,
				RemoteAs:             65001,
				RouteSrc:             net.IPv4(192, 168, 1, 0),
				RouteTable:           syscall.RT_TABLE_MAIN,
				NoUninstall:          true,
				Interface:            "doublezero0",
				AllowLivenessEnabled: true,
			},
			wantTunRemoved: &routing.Tunnel{
				Name:           "doublezero0",
				EncapType:      routing.GRE,
				LocalUnderlay:  net.IPv4(192, 168, 1, 0),
				RemoteUnderlay: net.IPv4(192, 168, 1, 1),
				LocalOverlay:   net.IPv4(169, 254, 0, 1),
				RemoteOverlay:  net.IPv4(169, 254, 0, 0),
				MTU:            routing.GREMTU,
			},
			wantPeerRemoved: net.IP{169, 254, 0, 0},
		},
		{
			name: "provision_edge_filtering",
			provisioningRequest: &api.ProvisionRequest{
				UserType:  api.UserTypeEdgeFiltering,
				TunnelSrc: net.IPv4(1, 1, 1, 1),
				TunnelDst: net.IPv4(2, 2, 2, 2),
				TunnelNet: &net.IPNet{
					IP:   net.IPv4(169, 254, 0, 0),
					Mask: net.IPMask{255, 255, 255, 254},
				},
				DoubleZeroIP: net.IPv4(7, 7, 7, 7),
				DoubleZeroPrefixes: []*net.IPNet{
					{IP: net.IP{7, 0, 0, 0}, Mask: net.IPMask{255, 0, 0, 0}},
				},
				BgpLocalAsn:  65000,
				BgpRemoteAsn: 65001,
			},
			userType:    api.UserTypeEdgeFiltering,
			expectError: false,
			wantTunAdded: &routing.Tunnel{
				Name:           "doublezero0",
				EncapType:      routing.GRE,
				LocalUnderlay:  net.IPv4(1, 1, 1, 1),
				RemoteUnderlay: net.IPv4(2, 2, 2, 2),
				LocalOverlay:   net.IPv4(169, 254, 0, 1),
				RemoteOverlay:  net.IPv4(169, 254, 0, 0),
				MTU:            routing.GREMTU,
			},
			wantTunAddrAdded: []MockTunAddr{{IP: "169.254.0.1/31", Scope: syscall.RT_SCOPE_LINK}, {IP: "7.7.7.7/32", Scope: syscall.RT_SCOPE_UNIVERSE}},
			wantTunUp:        true,
			wantRulesAdded: []*routing.IPRule{
				{
					Priority: 100,
					Table:    routing.DzTableSpecific,
					SrcNet:   &net.IPNet{IP: net.IPv4(0, 0, 0, 0), Mask: []byte{0, 0, 0, 0}},
					DstNet:   &net.IPNet{IP: net.IPv4(7, 0, 0, 0), Mask: []byte{255, 0, 0, 0}},
				},
				{
					Priority: 101,
					Table:    101,
					SrcNet:   &net.IPNet{IP: net.IPv4(7, 0, 0, 0), Mask: []byte{255, 0, 0, 0}},
					DstNet:   &net.IPNet{IP: net.IPv4(0, 0, 0, 0), Mask: []byte{0, 0, 0, 0}},
				},
			},
			wantRoutesAdded: []*routing.Route{
				{
					Table:    101,
					Dst:      &net.IPNet{IP: net.IP{0, 0, 0, 0}, Mask: net.IPMask{0, 0, 0, 0}},
					Src:      net.IP{7, 7, 7, 7},
					NextHop:  net.IP{169, 254, 0, 0},
					Protocol: unix.RT_CLASS_UNSPEC,
				},
			},
			wantPeerConfig: &bgp.PeerConfig{
				LocalAddress:  net.IPv4(169, 254, 0, 1),
				RemoteAddress: net.IPv4(169, 254, 0, 0),
				LocalAs:       65000,
				RemoteAs:      65001,
				RouteSrc:      net.IPv4(7, 7, 7, 7),
				RouteTable:    100, // ?
				NoUninstall:   false,
			},
			wantTunRemoved: &routing.Tunnel{
				Name:           "doublezero0",
				EncapType:      routing.GRE,
				LocalUnderlay:  net.IPv4(1, 1, 1, 1),
				RemoteUnderlay: net.IPv4(2, 2, 2, 2),
				LocalOverlay:   net.IPv4(169, 254, 0, 1),
				RemoteOverlay:  net.IPv4(169, 254, 0, 0),
				MTU:            routing.GREMTU,
			},
			wantPeerRemoved: net.IP{169, 254, 0, 0},
			wantRulesRemoved: []*routing.IPRule{
				{
					Priority: 100,
					Table:    routing.DzTableSpecific,
					SrcNet:   &net.IPNet{IP: net.IPv4(0, 0, 0, 0), Mask: []byte{0, 0, 0, 0}},
					DstNet:   &net.IPNet{IP: net.IPv4(7, 0, 0, 0), Mask: []byte{255, 0, 0, 0}},
				},
				{
					Priority: 101,
					Table:    101,
					SrcNet:   &net.IPNet{IP: net.IPv4(7, 0, 0, 0), Mask: []byte{255, 0, 0, 0}},
					DstNet:   &net.IPNet{IP: net.IPv4(0, 0, 0, 0), Mask: []byte{0, 0, 0, 0}},
				},
			},
			wantRoutesRemoved: []*routing.Route{
				{
					Table:    101,
					Dst:      &net.IPNet{IP: net.IP{0, 0, 0, 0}, Mask: net.IPMask{0, 0, 0, 0}},
					Src:      net.IP{7, 7, 7, 7},
					NextHop:  net.IP{169, 254, 0, 0},
					Protocol: unix.RT_CLASS_UNSPEC,
				},
			},
		},
		{
			name: "provision_multicast_subscriber",
			provisioningRequest: &api.ProvisionRequest{
				UserType:           api.UserTypeMulticast,
				TunnelSrc:          net.IPv4(1, 1, 1, 1),
				TunnelDst:          net.IPv4(2, 2, 2, 2),
				MulticastSubGroups: []net.IP{{239, 0, 0, 1}},
				TunnelNet: &net.IPNet{
					IP:   net.IPv4(169, 254, 0, 0),
					Mask: net.IPMask{255, 255, 255, 254},
				},
				DoubleZeroIP:       net.IPv4(7, 7, 7, 7),
				DoubleZeroPrefixes: []*net.IPNet{},
				BgpLocalAsn:        65000,
				BgpRemoteAsn:       65001,
			},
			userType:    api.UserTypeMulticast,
			expectError: false,
			wantTunAdded: &routing.Tunnel{
				Name:           "doublezero1",
				EncapType:      routing.GRE,
				LocalUnderlay:  net.IPv4(1, 1, 1, 1),
				RemoteUnderlay: net.IPv4(2, 2, 2, 2),
				LocalOverlay:   net.IPv4(169, 254, 0, 1),
				RemoteOverlay:  net.IPv4(169, 254, 0, 0),
				MTU:            routing.GREMTU,
			},
			wantTunAddrAdded: []MockTunAddr{{IP: "169.254.0.1/31", Scope: syscall.RT_SCOPE_LINK}},
			wantTunUp:        true,
			wantRulesAdded:   nil,
			wantRoutesAdded: []*routing.Route{
				{
					Table:    syscall.RT_TABLE_MAIN,
					Dst:      &net.IPNet{IP: net.IP{239, 0, 0, 1}, Mask: net.IPMask{255, 255, 255, 255}},
					NextHop:  net.IP{169, 254, 0, 0},
					Src:      nil,
					Protocol: unix.RTPROT_STATIC,
				}},
			wantPeerConfig: &bgp.PeerConfig{
				LocalAddress:  net.IPv4(169, 254, 0, 1),
				RemoteAddress: net.IPv4(169, 254, 0, 0),
				LocalAs:       65000,
				RemoteAs:      65001,
				NoInstall:     true,
			},
			wantTunRemoved: &routing.Tunnel{
				Name:           "doublezero1",
				EncapType:      routing.GRE,
				LocalUnderlay:  net.IPv4(1, 1, 1, 1),
				RemoteUnderlay: net.IPv4(2, 2, 2, 2),
				LocalOverlay:   net.IPv4(169, 254, 0, 1),
				RemoteOverlay:  net.IPv4(169, 254, 0, 0),
				MTU:            routing.GREMTU,
			},
			wantPeerRemoved: net.IP{169, 254, 0, 0},
		},
		{
			name: "provision_multicast_publisher_and_subscriber",
			provisioningRequest: &api.ProvisionRequest{
				UserType:           api.UserTypeMulticast,
				TunnelSrc:          net.IPv4(1, 1, 1, 1),
				TunnelDst:          net.IPv4(2, 2, 2, 2),
				MulticastPubGroups: []net.IP{{239, 0, 0, 1}},
				MulticastSubGroups: []net.IP{{239, 0, 0, 2}},
				TunnelNet: &net.IPNet{
					IP:   net.IPv4(169, 254, 0, 0),
					Mask: net.IPMask{255, 255, 255, 254},
				},
				DoubleZeroIP:       net.IPv4(7, 7, 7, 7),
				DoubleZeroPrefixes: []*net.IPNet{},
				BgpLocalAsn:        65000,
				BgpRemoteAsn:       65001,
			},
			userType:    api.UserTypeMulticast,
			expectError: false,
			wantTunAdded: &routing.Tunnel{
				Name:           "doublezero1",
				EncapType:      routing.GRE,
				LocalUnderlay:  net.IPv4(1, 1, 1, 1),
				RemoteUnderlay: net.IPv4(2, 2, 2, 2),
				LocalOverlay:   net.IPv4(169, 254, 0, 1),
				RemoteOverlay:  net.IPv4(169, 254, 0, 0),
				MTU:            routing.GREMTU,
			},
			wantTunAddrAdded: []MockTunAddr{{IP: "169.254.0.1/31", Scope: syscall.RT_SCOPE_LINK}, {IP: "7.7.7.7/32", Scope: syscall.RT_SCOPE_UNIVERSE}},
			wantTunUp:        true,
			wantRulesAdded:   nil,
			wantRoutesAdded: []*routing.Route{
				{
					Table:    syscall.RT_TABLE_MAIN,
					Dst:      &net.IPNet{IP: net.IP{239, 0, 0, 1}, Mask: net.IPMask{255, 255, 255, 255}},
					NextHop:  net.IP{169, 254, 0, 0},
					Src:      net.IP{7, 7, 7, 7},
					Protocol: unix.RTPROT_STATIC,
				},
				{
					Table:    syscall.RT_TABLE_MAIN,
					Dst:      &net.IPNet{IP: net.IP{239, 0, 0, 2}, Mask: net.IPMask{255, 255, 255, 255}},
					NextHop:  net.IP{169, 254, 0, 0},
					Src:      nil,
					Protocol: unix.RTPROT_STATIC,
				},
			},
			wantPeerConfig: &bgp.PeerConfig{
				LocalAddress:  net.IPv4(169, 254, 0, 1),
				RemoteAddress: net.IPv4(169, 254, 0, 0),
				LocalAs:       65000,
				RemoteAs:      65001,
				NoInstall:     true,
			},
			wantTunRemoved: &routing.Tunnel{
				Name:           "doublezero1",
				EncapType:      routing.GRE,
				LocalUnderlay:  net.IPv4(1, 1, 1, 1),
				RemoteUnderlay: net.IPv4(2, 2, 2, 2),
				LocalOverlay:   net.IPv4(169, 254, 0, 1),
				RemoteOverlay:  net.IPv4(169, 254, 0, 0),
				MTU:            routing.GREMTU,
			},
			wantPeerRemoved: net.IP{169, 254, 0, 0},
		},
		{
			name: "provision_multicast_publisher_and_subscriber_same_group",
			provisioningRequest: &api.ProvisionRequest{
				UserType:           api.UserTypeMulticast,
				TunnelSrc:          net.IPv4(1, 1, 1, 1),
				TunnelDst:          net.IPv4(2, 2, 2, 2),
				MulticastPubGroups: []net.IP{{239, 0, 0, 1}},
				MulticastSubGroups: []net.IP{{239, 0, 0, 1}},
				TunnelNet: &net.IPNet{
					IP:   net.IPv4(169, 254, 0, 0),
					Mask: net.IPMask{255, 255, 255, 254},
				},
				DoubleZeroIP:       net.IPv4(7, 7, 7, 7),
				DoubleZeroPrefixes: []*net.IPNet{},
				BgpLocalAsn:        65000,
				BgpRemoteAsn:       65001,
			},
			userType:    api.UserTypeMulticast,
			expectError: false,
			wantTunAdded: &routing.Tunnel{
				Name:           "doublezero1",
				EncapType:      routing.GRE,
				LocalUnderlay:  net.IPv4(1, 1, 1, 1),
				RemoteUnderlay: net.IPv4(2, 2, 2, 2),
				LocalOverlay:   net.IPv4(169, 254, 0, 1),
				RemoteOverlay:  net.IPv4(169, 254, 0, 0),
				MTU:            routing.GREMTU,
			},
			wantTunAddrAdded: []MockTunAddr{{IP: "169.254.0.1/31", Scope: syscall.RT_SCOPE_LINK}, {IP: "7.7.7.7/32", Scope: syscall.RT_SCOPE_UNIVERSE}},
			wantTunUp:        true,
			wantRulesAdded:   nil,
			// Only one route — the publisher route with Src set. The subscriber
			// skips the duplicate group because it's already routed by the publisher.
			wantRoutesAdded: []*routing.Route{
				{
					Table:    syscall.RT_TABLE_MAIN,
					Dst:      &net.IPNet{IP: net.IP{239, 0, 0, 1}, Mask: net.IPMask{255, 255, 255, 255}},
					NextHop:  net.IP{169, 254, 0, 0},
					Src:      net.IP{7, 7, 7, 7},
					Protocol: unix.RTPROT_STATIC,
				},
			},
			wantPeerConfig: &bgp.PeerConfig{
				LocalAddress:  net.IPv4(169, 254, 0, 1),
				RemoteAddress: net.IPv4(169, 254, 0, 0),
				LocalAs:       65000,
				RemoteAs:      65001,
				NoInstall:     true,
			},
			wantTunRemoved: &routing.Tunnel{
				Name:           "doublezero1",
				EncapType:      routing.GRE,
				LocalUnderlay:  net.IPv4(1, 1, 1, 1),
				RemoteUnderlay: net.IPv4(2, 2, 2, 2),
				LocalOverlay:   net.IPv4(169, 254, 0, 1),
				RemoteOverlay:  net.IPv4(169, 254, 0, 0),
				MTU:            routing.GREMTU,
			},
			wantPeerRemoved: net.IP{169, 254, 0, 0},
		},
		{
			name: "provision_multicast_publisher",
			provisioningRequest: &api.ProvisionRequest{
				UserType:           api.UserTypeMulticast,
				TunnelSrc:          net.IPv4(1, 1, 1, 1),
				TunnelDst:          net.IPv4(2, 2, 2, 2),
				MulticastPubGroups: []net.IP{{239, 0, 0, 1}},
				TunnelNet: &net.IPNet{
					IP:   net.IPv4(169, 254, 0, 0),
					Mask: net.IPMask{255, 255, 255, 254},
				},
				DoubleZeroIP:       net.IPv4(7, 7, 7, 7),
				DoubleZeroPrefixes: []*net.IPNet{},
				BgpLocalAsn:        65000,
				BgpRemoteAsn:       65001,
			},
			userType:    api.UserTypeMulticast,
			expectError: false,
			wantTunAdded: &routing.Tunnel{
				Name:           "doublezero1",
				EncapType:      routing.GRE,
				LocalUnderlay:  net.IPv4(1, 1, 1, 1),
				RemoteUnderlay: net.IPv4(2, 2, 2, 2),
				LocalOverlay:   net.IPv4(169, 254, 0, 1),
				RemoteOverlay:  net.IPv4(169, 254, 0, 0),
				MTU:            routing.GREMTU,
			},
			wantTunAddrAdded: []MockTunAddr{{IP: "169.254.0.1/31", Scope: syscall.RT_SCOPE_LINK}, {IP: "7.7.7.7/32", Scope: syscall.RT_SCOPE_UNIVERSE}},
			wantTunUp:        true,
			wantRulesAdded:   nil,
			wantRoutesAdded: []*routing.Route{
				{
					Table:    syscall.RT_TABLE_MAIN,
					Dst:      &net.IPNet{IP: net.IP{239, 0, 0, 1}, Mask: net.IPMask{255, 255, 255, 255}},
					NextHop:  net.IP{169, 254, 0, 0},
					Src:      net.IP{7, 7, 7, 7},
					Protocol: unix.RTPROT_STATIC,
				},
			},
			wantPeerConfig: &bgp.PeerConfig{
				LocalAddress:  net.IPv4(169, 254, 0, 1),
				RemoteAddress: net.IPv4(169, 254, 0, 0),
				LocalAs:       65000,
				RemoteAs:      65001,
				NoInstall:     true,
			},
			wantTunRemoved: &routing.Tunnel{
				Name:           "doublezero1",
				EncapType:      routing.GRE,
				LocalUnderlay:  net.IPv4(1, 1, 1, 1),
				RemoteUnderlay: net.IPv4(2, 2, 2, 2),
				LocalOverlay:   net.IPv4(169, 254, 0, 1),
				RemoteOverlay:  net.IPv4(169, 254, 0, 0),
				MTU:            routing.GREMTU,
			},
			wantPeerRemoved: net.IP{169, 254, 0, 0},
		},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			mockBgp := &MockBgpServer{}
			mockNetlink := &MockNetlink{}
			mockPim := &MockPIMServer{}
			mockHeartbeat := &MockHeartbeatSender{}

			svc, err := createTestService(tt.userType, mockBgp, mockNetlink, mockPim, mockHeartbeat)
			if err != nil {
				t.Fatalf("failed to create service: %v", err)
			}
			if err = svc.Setup(tt.provisioningRequest); err != nil {
				if !tt.expectError {
					t.Fatalf("unexpected error: %v", err)
				}
			}
			if tt.expectError {
				t.Fatal("expected error but got none")
			}

			t.Run("check_tunnel_added", func(t *testing.T) {
				if diff := cmp.Diff(mockNetlink.tunAdded, tt.wantTunAdded); diff != "" {
					t.Errorf("unexpected tunnel added (-want +got):\n%s", diff)
				}
			})

			t.Run("check_tunnel_addresses_added", func(t *testing.T) {
				if diff := cmp.Diff(mockNetlink.tunAddrAdded, tt.wantTunAddrAdded); diff != "" {
					t.Errorf("unexpected tunnel address added (-want +got):\n%s", diff)
				}
			})
			t.Run("check_tunnel_up", func(t *testing.T) {
				if mockNetlink.tunUp != tt.wantTunUp {
					t.Errorf("unexpected tunnel up status: got %t, want %t", mockNetlink.tunUp, tt.wantTunUp)
				}
			})

			t.Run("check_rp_filter", func(t *testing.T) {
				if diff := cmp.Diff(tt.wantRPFilter, mockNetlink.rpFilter); diff != "" {
					t.Errorf("unexpected rp_filter (-want +got):\n%s", diff)
				}
			})

			t.Run("check_gro_off_and_gre_dropped", func(t *testing.T) {
				want := []string{tt.wantTunAdded.Name}
				if diff := cmp.Diff(want, mockNetlink.groOff); diff != "" {
					t.Errorf("unexpected GRO off calls (-want +got):\n%s", diff)
				}
				if diff := cmp.Diff(want, mockNetlink.greDropped); diff != "" {
					t.Errorf("unexpected GRE drop calls (-want +got):\n%s", diff)
				}
			})

			t.Run("check_rules_added", func(t *testing.T) {
				if diff := cmp.Diff(mockNetlink.ruleAdded, tt.wantRulesAdded); diff != "" {
					t.Errorf("unexpected rules added (-want +got):\n%s", diff)
				}
			})
			t.Run("check_routes_added", func(t *testing.T) {
				if diff := cmp.Diff(tt.wantRoutesAdded, mockNetlink.routesAdded); diff != "" {
					t.Errorf("unexpected routes added (-want +got):\n%s", diff)
				}
			})

			t.Run("check_peer_added", func(t *testing.T) {
				if diff := cmp.Diff(mockBgp.addPeer, tt.wantPeerConfig); diff != "" {
					t.Errorf("unexpected peer added (-want +got):\n%s", diff)
				}
			})

			if err = svc.Teardown(); err != nil {
				t.Fatalf("unexpected error during teardown: %v", err)
			}

			t.Run("check_peer_delete", func(t *testing.T) {
				if diff := cmp.Diff(mockBgp.deletedPeer, tt.wantPeerRemoved); diff != "" {
					t.Errorf("unexpected peer removed (-want +got):\n%s", diff)
				}
			})

			t.Run("check_tunnel_removed", func(t *testing.T) {
				if diff := cmp.Diff(mockNetlink.tunRemoved, tt.wantTunRemoved); diff != "" {
					t.Errorf("unexpected tunnel removed (-want +got):\n%s", diff)
				}
			})
			t.Run("check_routes_removed", func(t *testing.T) {
				if diff := cmp.Diff(mockNetlink.routesRemoved, tt.wantRoutesRemoved); diff != "" {
					t.Errorf("unexpected routes removed (-want +got):\n%s", diff)
				}
			})
			t.Run("check_rules_removed", func(t *testing.T) {
				if diff := cmp.Diff(mockNetlink.ruleRemoved, tt.wantRulesRemoved); diff != "" {
					t.Errorf("unexpected rules removed (-want +got):\n%s", diff)
				}
			})
		})
	}
}

type logRecord struct {
	Level  string `json:"level"`
	Msg    string `json:"msg"`
	Tunnel string `json:"tunnel"`
	Error  string `json:"error"`
}

// The tunnel must come up even when GRO or the GRE drop cannot be set.
func TestServices_TunnelSettingsAreBestEffort(t *testing.T) {
	tests := []struct {
		name     string
		nl       *MockNetlink
		wantLogs []logRecord
	}{
		{
			name:     "gro_fails",
			nl:       &MockNetlink{groErr: errors.New("gro")},
			wantLogs: []logRecord{{Level: "WARN", Msg: "tunnel: could not turn off GRO", Tunnel: "doublezero0", Error: "gro"}},
		},
		{
			name:     "gre_drop_fails",
			nl:       &MockNetlink{greDropErr: errors.New("gre")},
			wantLogs: []logRecord{{Level: "WARN", Msg: "tunnel: could not add filter to drop received GRE", Tunnel: "doublezero0", Error: "gre"}},
		},
		{
			name:     "tunnel_exists",
			nl:       &MockNetlink{tunAddErr: routing.ErrTunnelExists},
			wantLogs: []logRecord{{Level: "ERROR", Msg: "tunnel: tunnel already exists", Tunnel: "doublezero0"}},
		},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			var logs bytes.Buffer
			prev := slog.Default()
			slog.SetDefault(slog.New(slog.NewJSONHandler(&logs, &slog.HandlerOptions{Level: slog.LevelWarn})))
			t.Cleanup(func() { slog.SetDefault(prev) })

			svc := services.NewIBRLService(&MockBgpServer{}, tt.nl)
			err := svc.Setup(&api.ProvisionRequest{
				UserType:     api.UserTypeIBRL,
				TunnelSrc:    net.IPv4(192, 168, 1, 1),
				TunnelDst:    net.IPv4(192, 168, 1, 2),
				TunnelNet:    &net.IPNet{IP: net.IPv4(169, 254, 0, 0), Mask: net.CIDRMask(31, 32)},
				DoubleZeroIP: net.IPv4(192, 168, 1, 1),
				BgpLocalAsn:  65000,
				BgpRemoteAsn: 65001,
			})
			if err != nil {
				t.Fatalf("unexpected error: %v", err)
			}
			if diff := cmp.Diff([]string{"LinkDisableGRO", "LinkDropGRE", "TunnelUp"}, tt.nl.callLog); diff != "" {
				t.Errorf("unexpected calls (-want +got):\n%s", diff)
			}
			if diff := cmp.Diff([]string{"doublezero0"}, tt.nl.groOff); diff != "" {
				t.Errorf("unexpected GRO off calls (-want +got):\n%s", diff)
			}
			if diff := cmp.Diff([]string{"doublezero0"}, tt.nl.greDropped); diff != "" {
				t.Errorf("unexpected GRE drop calls (-want +got):\n%s", diff)
			}

			var gotLogs []logRecord
			dec := json.NewDecoder(&logs)
			for dec.More() {
				var r logRecord
				if err := dec.Decode(&r); err != nil {
					t.Fatalf("decode log: %v", err)
				}
				gotLogs = append(gotLogs, r)
			}
			if diff := cmp.Diff(tt.wantLogs, gotLogs); diff != "" {
				t.Errorf("unexpected warning logs (-want +got):\n%s", diff)
			}
		})
	}
}

func TestMulticastService_UpdateGroups_AddPubGroup(t *testing.T) {
	mockBgp := &MockBgpServer{}
	mockNetlink := &MockNetlink{}
	mockPim := &MockPIMServer{}
	mockHeartbeat := &MockHeartbeatSender{}

	svc := services.NewMulticastService(mockBgp, mockNetlink, mockPim, mockHeartbeat, &mockRegister{})

	pr := &api.ProvisionRequest{
		UserType:           api.UserTypeMulticast,
		TunnelSrc:          net.IPv4(1, 1, 1, 1),
		TunnelDst:          net.IPv4(2, 2, 2, 2),
		MulticastPubGroups: []net.IP{{239, 0, 0, 1}},
		TunnelNet: &net.IPNet{
			IP:   net.IPv4(169, 254, 0, 0),
			Mask: net.IPMask{255, 255, 255, 254},
		},
		DoubleZeroIP:       net.IPv4(7, 7, 7, 7),
		DoubleZeroPrefixes: []*net.IPNet{},
		BgpLocalAsn:        65000,
		BgpRemoteAsn:       65001,
	}
	if err := svc.Setup(pr); err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	// Reset mock state after setup
	mockNetlink.routesAdded = nil
	mockNetlink.routesRemoved = nil
	mockHeartbeat.started = false
	mockHeartbeat.closed = false

	// Add a second pub group
	newPR := &api.ProvisionRequest{
		UserType:           api.UserTypeMulticast,
		TunnelSrc:          net.IPv4(1, 1, 1, 1),
		TunnelDst:          net.IPv4(2, 2, 2, 2),
		MulticastPubGroups: []net.IP{{239, 0, 0, 1}, {239, 0, 0, 3}},
		TunnelNet: &net.IPNet{
			IP:   net.IPv4(169, 254, 0, 0),
			Mask: net.IPMask{255, 255, 255, 254},
		},
		DoubleZeroIP:       net.IPv4(7, 7, 7, 7),
		DoubleZeroPrefixes: []*net.IPNet{},
		BgpLocalAsn:        65000,
		BgpRemoteAsn:       65001,
	}

	if err := svc.UpdateGroups(newPR); err != nil {
		t.Fatalf("UpdateGroups failed: %v", err)
	}

	// Verify route was added for the new group with Src set
	if len(mockNetlink.routesAdded) != 1 {
		t.Fatalf("expected 1 route added, got %d", len(mockNetlink.routesAdded))
	}
	addedRoute := mockNetlink.routesAdded[0]
	if !addedRoute.Dst.IP.Equal(net.IP{239, 0, 0, 3}) {
		t.Fatalf("expected route dst 239.0.0.3, got %v", addedRoute.Dst.IP)
	}
	if !addedRoute.Src.Equal(net.IPv4(7, 7, 7, 7)) {
		t.Fatalf("expected route src 7.7.7.7, got %v", addedRoute.Src)
	}

	// Heartbeat should have been restarted
	if !mockHeartbeat.closed {
		t.Fatal("expected heartbeat to be closed during restart")
	}
	if !mockHeartbeat.started {
		t.Fatal("expected heartbeat to be restarted")
	}
	if len(mockHeartbeat.groups) != 2 {
		t.Fatalf("expected heartbeat restarted with 2 groups, got %d", len(mockHeartbeat.groups))
	}

	// ProvisionRequest should be updated
	updatedPR := svc.ProvisionRequest()
	if len(updatedPR.MulticastPubGroups) != 2 {
		t.Fatalf("expected 2 pub groups after update, got %d", len(updatedPR.MulticastPubGroups))
	}
}

func TestMulticastService_UpdateGroups_RemovePubGroup(t *testing.T) {
	mockBgp := &MockBgpServer{}
	mockNetlink := &MockNetlink{}
	mockPim := &MockPIMServer{}
	mockHeartbeat := &MockHeartbeatSender{}

	svc := services.NewMulticastService(mockBgp, mockNetlink, mockPim, mockHeartbeat, &mockRegister{})

	pr := &api.ProvisionRequest{
		UserType:           api.UserTypeMulticast,
		TunnelSrc:          net.IPv4(1, 1, 1, 1),
		TunnelDst:          net.IPv4(2, 2, 2, 2),
		MulticastPubGroups: []net.IP{{239, 0, 0, 1}, {239, 0, 0, 2}},
		TunnelNet: &net.IPNet{
			IP:   net.IPv4(169, 254, 0, 0),
			Mask: net.IPMask{255, 255, 255, 254},
		},
		DoubleZeroIP:       net.IPv4(7, 7, 7, 7),
		DoubleZeroPrefixes: []*net.IPNet{},
		BgpLocalAsn:        65000,
		BgpRemoteAsn:       65001,
	}
	if err := svc.Setup(pr); err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	mockNetlink.routesAdded = nil
	mockNetlink.routesRemoved = nil

	// Remove one pub group
	newPR := &api.ProvisionRequest{
		UserType:           api.UserTypeMulticast,
		TunnelSrc:          net.IPv4(1, 1, 1, 1),
		TunnelDst:          net.IPv4(2, 2, 2, 2),
		MulticastPubGroups: []net.IP{{239, 0, 0, 1}},
		TunnelNet: &net.IPNet{
			IP:   net.IPv4(169, 254, 0, 0),
			Mask: net.IPMask{255, 255, 255, 254},
		},
		DoubleZeroIP:       net.IPv4(7, 7, 7, 7),
		DoubleZeroPrefixes: []*net.IPNet{},
		BgpLocalAsn:        65000,
		BgpRemoteAsn:       65001,
	}

	if err := svc.UpdateGroups(newPR); err != nil {
		t.Fatalf("UpdateGroups failed: %v", err)
	}

	// Verify route was removed
	if len(mockNetlink.routesRemoved) != 1 {
		t.Fatalf("expected 1 route removed, got %d", len(mockNetlink.routesRemoved))
	}
	if !mockNetlink.routesRemoved[0].Dst.IP.Equal(net.IP{239, 0, 0, 2}) {
		t.Fatalf("expected removed route dst 239.0.0.2, got %v", mockNetlink.routesRemoved[0].Dst.IP)
	}
}

func TestMulticastService_UpdateGroups_PublisherRoleTransition(t *testing.T) {
	mockBgp := &MockBgpServer{}
	mockNetlink := &MockNetlink{}
	mockPim := &MockPIMServer{}
	mockHeartbeat := &MockHeartbeatSender{}

	svc := services.NewMulticastService(mockBgp, mockNetlink, mockPim, mockHeartbeat, &mockRegister{})

	// Start as subscriber only
	pr := &api.ProvisionRequest{
		UserType:           api.UserTypeMulticast,
		TunnelSrc:          net.IPv4(1, 1, 1, 1),
		TunnelDst:          net.IPv4(2, 2, 2, 2),
		MulticastSubGroups: []net.IP{{239, 0, 0, 1}},
		TunnelNet: &net.IPNet{
			IP:   net.IPv4(169, 254, 0, 0),
			Mask: net.IPMask{255, 255, 255, 254},
		},
		DoubleZeroIP:       net.IPv4(7, 7, 7, 7),
		DoubleZeroPrefixes: []*net.IPNet{},
		BgpLocalAsn:        65000,
		BgpRemoteAsn:       65001,
	}
	if err := svc.Setup(pr); err != nil {
		t.Fatalf("unexpected error: %v", err)
	}

	// Try to gain publisher role — should fail
	newPR := &api.ProvisionRequest{
		UserType:           api.UserTypeMulticast,
		TunnelSrc:          net.IPv4(1, 1, 1, 1),
		TunnelDst:          net.IPv4(2, 2, 2, 2),
		MulticastPubGroups: []net.IP{{239, 0, 0, 2}},
		MulticastSubGroups: []net.IP{{239, 0, 0, 1}},
		TunnelNet: &net.IPNet{
			IP:   net.IPv4(169, 254, 0, 0),
			Mask: net.IPMask{255, 255, 255, 254},
		},
		DoubleZeroIP:       net.IPv4(7, 7, 7, 7),
		DoubleZeroPrefixes: []*net.IPNet{},
		BgpLocalAsn:        65000,
		BgpRemoteAsn:       65001,
	}

	err := svc.UpdateGroups(newPR)
	if err == nil {
		t.Fatal("expected error for publisher role transition, got nil")
	}
}

func TestMulticastService_DoubleTeardown(t *testing.T) {
	mockBgp := &MockBgpServer{}
	mockNetlink := &MockNetlink{}
	mockPim := &MockPIMServer{}
	mockHeartbeat := &MockHeartbeatSender{}

	svc := services.NewMulticastService(mockBgp, mockNetlink, mockPim, mockHeartbeat, &mockRegister{})

	pr := &api.ProvisionRequest{
		UserType:           api.UserTypeMulticast,
		TunnelSrc:          net.IPv4(1, 1, 1, 1),
		TunnelDst:          net.IPv4(2, 2, 2, 2),
		MulticastPubGroups: []net.IP{{239, 0, 0, 1}},
		TunnelNet: &net.IPNet{
			IP:   net.IPv4(169, 254, 0, 0),
			Mask: net.IPMask{255, 255, 255, 254},
		},
		DoubleZeroIP:       net.IPv4(7, 7, 7, 7),
		DoubleZeroPrefixes: []*net.IPNet{},
		BgpLocalAsn:        65000,
		BgpRemoteAsn:       65001,
	}

	if err := svc.Setup(pr); err != nil {
		t.Fatalf("unexpected error: %v", err)
	}

	// First teardown should succeed.
	if err := svc.Teardown(); err != nil {
		t.Fatalf("first Teardown() returned error: %v", err)
	}

	// Second teardown must not panic (e.g. double close of heartbeat channel).
	if err := svc.Teardown(); err != nil {
		t.Fatalf("second Teardown() returned error: %v", err)
	}
}

func TestMulticastSetupStartsRegisterForPublisher(t *testing.T) {
	reg := &mockRegister{}
	svc := services.NewMulticastService(&MockBgpServer{}, &MockNetlink{}, &MockPIMServer{}, &MockHeartbeatSender{}, reg)

	p := &api.ProvisionRequest{
		UserType:           api.UserTypeMulticast,
		TunnelSrc:          net.IPv4(1, 1, 1, 1),
		TunnelDst:          net.IPv4(2, 2, 2, 2),
		MulticastPubGroups: []net.IP{net.IPv4(233, 84, 178, 5)},
		MulticastRpAddress: net.IPv4(10, 0, 0, 0),
		TunnelNet: &net.IPNet{
			IP:   net.IPv4(169, 254, 0, 0),
			Mask: net.IPMask{255, 255, 255, 254},
		},
		DoubleZeroIP:       net.IPv4(7, 7, 7, 7),
		DoubleZeroPrefixes: []*net.IPNet{},
		BgpLocalAsn:        65000,
		BgpRemoteAsn:       65001,
	}
	_ = p.Validate()
	if err := svc.Setup(p); err != nil {
		t.Fatalf("Setup: %v", err)
	}
	if !reg.started {
		t.Fatal("register beacon was not started for a publisher")
	}
	if !reg.rp.Equal(net.IPv4(10, 0, 0, 0)) {
		t.Fatalf("register rp = %v, want 10.0.0.0", reg.rp)
	}
	if reg.dport != multicast.HeartbeatPort {
		t.Fatalf("register dport = %d, want %d", reg.dport, multicast.HeartbeatPort)
	}
	if len(reg.groups) != len(p.MulticastPubGroups) {
		t.Fatalf("register groups len = %d, want %d", len(reg.groups), len(p.MulticastPubGroups))
	}
	for i := range reg.groups {
		if !reg.groups[i].Equal(p.MulticastPubGroups[i]) {
			t.Fatalf("register group[%d] = %v, want %v", i, reg.groups[i], p.MulticastPubGroups[i])
		}
	}
}
