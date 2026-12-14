package controller

import (
	"errors"
	"fmt"
	"net"
	"net/netip"
	"regexp"
	"strings"

	"github.com/malbeclabs/doublezero/controlplane/controller/config"
	"github.com/malbeclabs/doublezero/smartcontract/sdk/go/serviceability"
)

// linkStatusUnknown is a controller-local sentinel for the in-memory
// Interface.LinkStatus field when an interface is not mapped to an
// activated/soft-drained/hard-drained link. It is intentionally outside
// the range of onchain LinkStatus discriminants (0–8) and never written
// to chain.
const linkStatusUnknown serviceability.LinkStatus = 255

type InterfaceType uint8

const (
	InterfaceTypeUnknown InterfaceType = iota
	InterfaceTypeLoopback
	InterfaceTypePhysical
)

// Role-based interface MTU. Mirrors the onchain constants in
// smartcontract/programs/doublezero-serviceability/src/state/interface.rs
// (LINK_MTU / INTERFACE_MTU / CYOA_DIA_INTERFACE_MTU). The controller
// computes the rendered MTU from interface role instead of trusting the
// onchain Interface.Mtu / Link.Mtu values, so the rendered config remains
// correct even for V1 interfaces that deserialize with Mtu = 0.
const (
	InterfaceMtu        uint16 = 9000
	CyoaDiaInterfaceMtu uint16 = 1500
)

func mtuForInterface(isCYOA, isDIA bool) uint16 {
	if isCYOA || isDIA {
		return CyoaDiaInterfaceMtu
	}
	return InterfaceMtu
}

type LoopbackType uint8

const (
	LoopbackTypeUnknown LoopbackType = iota
	LoopbackTypeVpnv4
	LoopbackTypeIpv4
	LoopbackTypePimRpAddr
	LoopbackTypeReserved
)

type Interface struct {
	Name                 string
	VlanId               uint16
	Ip                   netip.Prefix
	NodeSegmentIdx       uint16
	Mtu                  uint16
	IsSubInterface       bool
	IsSubInterfaceParent bool
	InterfaceType        InterfaceType
	LoopbackType         LoopbackType
	Metric               uint32
	IsLink               bool
	LinkStatus           serviceability.LinkStatus
	IsCYOA               bool
	IsDIA                bool
	// RFC-18: set when the interface is an activated link with topology assignments
	LinkTopologies []string // topology names (resolved from link.link_topologies pubkeys)
	UnicastDrained bool
	PubKey         string // base58-encoded link pubkey (set when IsLink is true)
	// RFC-18: flex-algo node-segment data for VPNv4 loopback interfaces
	FlexAlgoNodeSegments []FlexAlgoNodeSegmentModel
}

// toInterface validates onchain data for a serviceability interface and converts it to a controller interface.
func toInterface(iface serviceability.Interface) (Interface, error) {
	if iface.Name == "" {
		return Interface{}, errors.New("serviceability interface cannot be nil")
	}

	addr := netip.AddrFrom4([4]byte(iface.IpNet[:4]))
	prefixLen := int(iface.IpNet[4])
	prefix := netip.PrefixFrom(addr, prefixLen)

	if !prefix.IsValid() {
		return Interface{}, fmt.Errorf("invalid IP prefix assigned to interface")
	}

	// onchain data uses [5]byte so 0/0 is an unallocated address
	if prefix == netip.MustParsePrefix("0.0.0.0/0") {
		prefix = netip.Prefix{}
	}
	_, subIntf := isSubInterface(iface.Name)

	var ifType InterfaceType = InterfaceTypeUnknown
	switch iface.InterfaceType {
	case serviceability.InterfaceTypeLoopback:
		ifType = InterfaceTypeLoopback
	case serviceability.InterfaceTypePhysical:
		ifType = InterfaceTypePhysical
	}

	var loopbackType LoopbackType = LoopbackTypeUnknown
	switch iface.LoopbackType {
	case serviceability.LoopbackTypeVpnv4:
		loopbackType = LoopbackTypeVpnv4
	case serviceability.LoopbackTypeIpv4:
		loopbackType = LoopbackTypeIpv4
	}

	if loopbackType != LoopbackTypeVpnv4 && iface.NodeSegmentIdx != 0 {
		return Interface{}, fmt.Errorf("node segment cannot be defined on non-vpnv4 loopbacks")
	}

	out := Interface{
		Name:                 iface.Name,
		VlanId:               iface.VlanId,
		Ip:                   prefix,
		NodeSegmentIdx:       iface.NodeSegmentIdx,
		IsSubInterface:       subIntf,
		IsSubInterfaceParent: false,
		InterfaceType:        ifType,
		LoopbackType:         loopbackType,
		IsLink:               false,
		IsCYOA:               iface.InterfaceCYOA != serviceability.InterfaceCYOANone,
		IsDIA:                iface.InterfaceDIA != serviceability.InterfaceDIANone,
	}
	if ifType == InterfaceTypePhysical {
		out.Mtu = mtuForInterface(out.IsCYOA, out.IsDIA)
	}
	return out, nil
}

func (i Interface) IsLoopback() bool {
	return i.InterfaceType == InterfaceTypeLoopback
}

func (i Interface) IsPhysical() bool {
	return i.InterfaceType == InterfaceTypePhysical
}

func (i Interface) IsVpnv4Loopback() bool {
	return i.IsLoopback() && i.LoopbackType == LoopbackTypeVpnv4
}

func (i Interface) IsIpv4Loopback() bool {
	return i.IsLoopback() && i.LoopbackType == LoopbackTypeIpv4
}

func (i Interface) GetParent() (Interface, error) {
	if !i.IsSubInterface {
		return Interface{}, fmt.Errorf("interface %s is not a sub-interface", i.Name)
	}
	parentName, ok := isSubInterface(i.Name)
	if !ok {
		return Interface{}, fmt.Errorf("interface %s is not a valid sub-interface", i.Name)
	}
	return Interface{
		Name:                 parentName,
		IsSubInterface:       false,
		IsSubInterfaceParent: true,
		InterfaceType:        i.InterfaceType,
		LoopbackType:         i.LoopbackType,
	}, nil
}

func (i Interface) IsVlanInterface() bool {
	return strings.HasPrefix(i.Name, "Vlan")
}

// isSubInterface determines whether an interface is considered a subinterface by the name.
// Switch1/1/1.100 is an example of a subinterface, where Switch1/1/1 is the parent interface.
func isSubInterface(name string) (parent string, ok bool) {
	re := regexp.MustCompile(`^(.+)\.(\d+)$`)
	matches := re.FindStringSubmatch(name)
	if len(matches) == 3 {
		return matches[1], true
	}
	return "", false
}

type Device struct {
	PubKey                string
	PublicIP              net.IP
	Vpn4vLoopbackIP       net.IP
	Ipv4LoopbackIP        net.IP
	Tunnels               []*Tunnel
	TunnelSlots           int
	Vpn4vLoopbackIntfName string
	Ipv4LoopbackIntfName  string
	Interfaces            []Interface
	MgmtVrf               string
	IsisNet               string
	DevicePathologies     []string
	BgpCommunity          uint16
	ExchangeCode          string
	Status                serviceability.DeviceStatus
	// Additional fields for metric labels
	Code            string
	ContributorCode string
	LocationCode    string
}

func NewDevice(ip net.IP, publicKey string, tunnelSlots int) *Device {
	tunnels := make([]*Tunnel, 0, tunnelSlots)
	devicePathologies := []string{}
	for i := 0; i < tunnelSlots; i++ {
		id := config.StartUserTunnelNum + i
		tunnel := &Tunnel{
			Id:        id,
			Allocated: false,
		}
		tunnels = append(tunnels, tunnel)
	}
	return &Device{
		PublicIP:          ip,
		PubKey:            publicKey,
		Tunnels:           tunnels,
		TunnelSlots:       tunnelSlots,
		DevicePathologies: devicePathologies,
	}
}

// VrfRouterID returns the BGP router-id for the device's unicast VRFs. It is the
// public IP, or the VPNv4 loopback when the device has no public IP (a transit
// device stores 0.0.0.0, which is not a valid router-id).
func (d *Device) VrfRouterID() net.IP {
	if d.PublicIP == nil || d.PublicIP.IsUnspecified() {
		return d.Vpn4vLoopbackIP
	}
	return d.PublicIP
}

func (d *Device) findTunnel(id int) *Tunnel {
	for _, tunnel := range d.Tunnels {
		if tunnel.Id == id {
			return tunnel
		}
	}
	return nil
}

type Tunnel struct {
	Id                    int
	UnderlaySrcIP         net.IP
	UnderlayDstIP         net.IP
	OverlaySrcIP          net.IP // This needs to be derived based on the tunnel net
	OverlayDstIP          net.IP // This needs to be derived based on the tunnel net
	DzIp                  net.IP
	PubKey                string
	Allocated             bool
	IsMulticast           bool
	VrfId                 uint16
	MetroRouting          bool
	MulticastBoundaryList []net.IP
	MulticastSubscribers  []net.IP
	MulticastPublishers   []net.IP
	// RFC-18: tenant identification and topology color stamping
	TenantPubKey         string
	TenantTopologyColors string // e.g. "color 1" or "color 1 color 3", empty if flex-algo disabled
}

// bgpMartianNets contains the standard BGP martian prefixes — addresses that
// should never appear in BGP routing tables and must not be rendered into
// device config as user DZ IPs.
var bgpMartianNets = func() []*net.IPNet {
	cidrs := []string{
		"0.0.0.0/8",      // "this" network (RFC 1122)
		"10.0.0.0/8",     // private (RFC 1918)
		"100.64.0.0/10",  // shared address space (RFC 6598)
		"127.0.0.0/8",    // loopback (RFC 1122)
		"169.254.0.0/16", // link-local (RFC 3927)
		"172.16.0.0/12",  // private (RFC 1918)
		"192.0.2.0/24",   // documentation TEST-NET-1 (RFC 5737)
		"192.168.0.0/16", // private (RFC 1918)
		// 198.18.0.0/15 — benchmarking (RFC 2544) — allowed for DZ use
		"198.51.100.0/24", // documentation TEST-NET-2 (RFC 5737)
		"203.0.113.0/24",  // documentation TEST-NET-3 (RFC 5737)
		"224.0.0.0/4",     // multicast (RFC 5771)
		"240.0.0.0/4",     // reserved (RFC 1112)
	}
	nets := make([]*net.IPNet, 0, len(cidrs))
	for _, cidr := range cidrs {
		_, n, _ := net.ParseCIDR(cidr)
		nets = append(nets, n)
	}
	return nets
}()

// isBgpMartian returns true if ip falls within any standard BGP martian prefix.
func isBgpMartian(ip net.IP) bool {
	for _, n := range bgpMartianNets {
		if n.Contains(ip) {
			return true
		}
	}
	return false
}

type BgpPeer struct {
	PeerIP   net.IP
	PeerName string
}

type StringsHelper struct{}

func (StringsHelper) ToUpper(s string) string {
	return strings.ToUpper(s)
}

func (StringsHelper) Join(sep string, parts []string) string {
	return strings.Join(parts, sep)
}

func (StringsHelper) ToUpperEach(parts []string) []string {
	result := make([]string, len(parts))
	for i, s := range parts {
		result[i] = strings.ToUpper(s)
	}
	return result
}

type templateData struct {
	Device                   *Device
	Vpnv4BgpPeers            []BgpPeer
	Ipv4BgpPeers             []BgpPeer
	UnknownBgpPeers          []net.IP
	MulticastGroupBlock      string
	NoHardware               bool
	TelemetryTWAMPListenPort int
	LocalASN                 uint32
	UnicastVrfs              []uint16
	Strings                  StringsHelper
	AllTopologies            []TopologyModel
	Config                   *FeaturesConfig // nil when no features config is loaded
}

// FlexAlgoEnabled returns true if a features config is loaded and flex_algo.enabled is set.
func (d templateData) FlexAlgoEnabled() bool {
	return d.Config != nil && d.Config.Features.FlexAlgo.Enabled
}

// TopologyModel holds pre-computed topology data for template rendering.
type TopologyModel struct {
	Name           string
	AdminGroupBit  uint8
	FlexAlgoNumber uint8
	Color          int    // AdminGroupBit + 1
	ConstraintStr  string // "include-any" or "exclude"
}

// FlexAlgoNodeSegmentModel holds pre-computed flex-algo node-segment data for template rendering.
type FlexAlgoNodeSegmentModel struct {
	NodeSegmentIdx uint16
	TopologyName   string
}
