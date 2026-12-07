package controller

import (
	"net"
	"net/netip"
	"os"
	"strings"
	"testing"

	"github.com/google/go-cmp/cmp"
	"github.com/malbeclabs/doublezero/controlplane/controller/config"
	"github.com/malbeclabs/doublezero/smartcontract/sdk/go/serviceability"
)

func TestRenderGNMIManagementProvider(t *testing.T) {
	data := templateData{
		Strings:                  StringsHelper{},
		MulticastGroupBlock:      "239.0.0.0/24",
		TelemetryTWAMPListenPort: 862,
		LocalASN:                 65342,
		UnicastVrfs:              []uint16{1},
		Device: &Device{
			PublicIP:        net.IP{7, 7, 7, 7},
			Vpn4vLoopbackIP: net.IP{14, 14, 14, 14},
			IsisNet:         "49.0000.0e0e.0e0e.0000.00",
			ExchangeCode:    "tst",
			BgpCommunity:    10050,
			Interfaces:      []Interface{},
		},
	}

	got, err := renderConfig(data)
	if err != nil {
		t.Fatalf("renderConfig() error: %v", err)
	}

	want := `management api gnmi
   provider eos-native
!`
	if count := strings.Count(got, "management api gnmi"); count != 1 {
		t.Fatalf("rendered %d gNMI management blocks; want 1\nconfig:\n%s", count, got)
	}
	if !strings.Contains(got, want) {
		t.Fatalf("rendered config missing gNMI provider block %q\nconfig:\n%s", want, got)
	}
	for _, forbidden := range []string{
		"   85 permit tcp any any eq 57400",
		"transport grpc",
		"port 57400",
		"listen-addresses",
	} {
		if strings.Contains(got, forbidden) {
			t.Fatalf("rendered remote gNMI server config %q; want only local eos-native provider\nconfig:\n%s", forbidden, got)
		}
	}
}

func TestRenderConfigRejectsControlCharsInDeviceFields(t *testing.T) {
	newData := func(mutate func(*templateData)) templateData {
		data := templateData{
			Strings:                  StringsHelper{},
			MulticastGroupBlock:      "239.0.0.0/24",
			TelemetryTWAMPListenPort: 862,
			LocalASN:                 65342,
			UnicastVrfs:              []uint16{1},
			Device: &Device{
				PublicIP:              net.IP{7, 7, 7, 7},
				Vpn4vLoopbackIP:       net.IP{14, 14, 14, 14},
				Vpn4vLoopbackIntfName: "Loopback255",
				Ipv4LoopbackIntfName:  "Loopback256",
				IsisNet:               "49.0000.0e0e.0e0e.0000.00",
				ExchangeCode:          "tst",
				BgpCommunity:          10050,
				Interfaces:            []Interface{},
				MgmtVrf:               "mgmt",
			},
		}
		mutate(&data)
		return data
	}

	if _, err := renderConfig(newData(func(*templateData) {})); err != nil {
		t.Fatalf("renderConfig() with valid device fields: %v", err)
	}

	tests := []struct {
		name      string
		wantField string // substring the error must name
		mutate    func(*templateData)
	}{
		{
			name:      "newline in mgmt_vrf",
			wantField: "mgmt_vrf",
			mutate:    func(d *templateData) { d.Device.MgmtVrf = "mgmt\nbad" },
		},
		{
			name:      "carriage return in mgmt_vrf",
			wantField: "mgmt_vrf",
			mutate:    func(d *templateData) { d.Device.MgmtVrf = "mgmt\rbad" },
		},
		{
			name:      "space in mgmt_vrf",
			wantField: "mgmt_vrf",
			mutate:    func(d *templateData) { d.Device.MgmtVrf = "default bad" },
		},
		{
			name:      "newline in exchange code",
			wantField: "exchange code",
			mutate:    func(d *templateData) { d.Device.ExchangeCode = "tst\nbad" },
		},
		{
			name:      "space in isis net",
			wantField: "isis net",
			mutate:    func(d *templateData) { d.Device.IsisNet = "49.0000 bad" },
		},
		{
			name:      "newline in vpnv4 loopback interface name",
			wantField: "vpnv4 loopback interface name",
			mutate:    func(d *templateData) { d.Device.Vpn4vLoopbackIntfName = "Loopback255\nbad" },
		},
		{
			name:      "newline in ipv4 loopback interface name",
			wantField: "ipv4 loopback interface name",
			mutate:    func(d *templateData) { d.Device.Ipv4LoopbackIntfName = "Loopback256\nbad" },
		},
		{
			name:      "newline in interface name",
			wantField: "interface name",
			mutate:    func(d *templateData) { d.Device.Interfaces = []Interface{{Name: "Ethernet1\nbad"}} },
		},
		{
			name:      "newline in interface link topology",
			wantField: "interface link topology",
			mutate: func(d *templateData) {
				d.Device.Interfaces = []Interface{{Name: "Ethernet1", LinkTopologies: []string{"topo\nbad"}}}
			},
		},
		{
			name:      "newline in flex-algo topology name",
			wantField: "flex-algo topology name",
			mutate: func(d *templateData) {
				d.Device.Interfaces = []Interface{{Name: "Ethernet1", FlexAlgoNodeSegments: []FlexAlgoNodeSegmentModel{{TopologyName: "topo\nbad"}}}}
			},
		},
		{
			name:      "newline in ipv4 bgp peer name",
			wantField: "ipv4 bgp peer name",
			mutate: func(d *templateData) {
				d.Ipv4BgpPeers = []BgpPeer{{PeerIP: net.IP{1, 2, 3, 4}, PeerName: "peer\nbad"}}
			},
		},
		{
			name:      "newline in vpnv4 bgp peer name",
			wantField: "vpnv4 bgp peer name",
			mutate: func(d *templateData) {
				d.Vpnv4BgpPeers = []BgpPeer{{PeerIP: net.IP{1, 2, 3, 4}, PeerName: "peer\nbad"}}
			},
		},
		{
			name:      "newline in topology name",
			wantField: "topology name",
			mutate: func(d *templateData) {
				d.AllTopologies = []TopologyModel{{Name: "topo\nbad"}}
			},
		},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got, err := renderConfig(newData(tt.mutate))
			if err == nil {
				t.Fatalf("renderConfig() accepted field with control characters\nconfig:\n%s", got)
			}
			if !strings.Contains(err.Error(), tt.wantField) {
				t.Fatalf("error %q does not name field %q", err, tt.wantField)
			}
		})
	}
}

func TestRenderConfig(t *testing.T) {
	tests := []struct {
		Name        string
		Description string
		Data        templateData
		Want        string
	}{
		{
			Name:        "render_unicast_tunnels_successfully",
			Description: "render config for a set of unicast tunnels",
			Data: templateData{
				Strings:                  StringsHelper{},
				MulticastGroupBlock:      "239.0.0.0/24",
				TelemetryTWAMPListenPort: 862,
				LocalASN:                 65342,
				UnicastVrfs:              []uint16{1},
				Device: &Device{
					PublicIP:              net.IP{7, 7, 7, 7},
					Vpn4vLoopbackIP:       net.IP{14, 14, 14, 14},
					Vpn4vLoopbackIntfName: "Loopback255",
					Interfaces:            []Interface{},
					IsisNet:               "49.0000.0e0e.0e0e.0000.00",
					ExchangeCode:          "tst",
					BgpCommunity:          10050,
					Tunnels: []*Tunnel{
						{
							Id:            500,
							UnderlaySrcIP: net.IP{1, 1, 1, 1},
							UnderlayDstIP: net.IP{2, 2, 2, 2},
							OverlaySrcIP:  net.IP{169, 254, 0, 0},
							OverlayDstIP:  net.IP{169, 254, 0, 1},
							DzIp:          net.IP{100, 0, 0, 0},
							Allocated:     true,
							VrfId:         1,
							MetroRouting:  true,
						},
						{
							Id:            501,
							UnderlaySrcIP: net.IP{3, 3, 3, 3},
							UnderlayDstIP: net.IP{4, 4, 4, 4},
							OverlaySrcIP:  net.IP{169, 254, 0, 2},
							OverlayDstIP:  net.IP{169, 254, 0, 3},
							DzIp:          net.IP{100, 0, 0, 1},
							Allocated:     true,
							VrfId:         1,
							MetroRouting:  true,
						},
						{
							Id:            502,
							UnderlaySrcIP: net.IP{5, 5, 5, 5},
							UnderlayDstIP: net.IP{6, 6, 6, 6},
							OverlaySrcIP:  net.IP{169, 254, 0, 4},
							OverlayDstIP:  net.IP{169, 254, 0, 5},
							DzIp:          net.IP{100, 0, 0, 2},
							Allocated:     true,
							VrfId:         1,
							MetroRouting:  true,
						},
					},
				},
				UnknownBgpPeers: nil,
			},
			Want: "fixtures/unicast.tunnel.tmpl",
		},
		{
			Name:        "render_peer_removal_successful",
			Description: "render config for removal of unknown peers successfully",
			Data: templateData{
				Strings:                  StringsHelper{},
				MulticastGroupBlock:      "239.0.0.0/24",
				TelemetryTWAMPListenPort: 862,
				LocalASN:                 21682,
				UnicastVrfs:              []uint16{1, 2},
				Device: &Device{
					Interfaces:            []Interface{},
					PublicIP:              net.IP{7, 7, 7, 7},
					Vpn4vLoopbackIP:       net.IP{14, 14, 14, 14},
					Vpn4vLoopbackIntfName: "Loopback255",
					IsisNet:               "49.0000.0e0e.0e0e.0000.00",
					ExchangeCode:          "tst",
					BgpCommunity:          10050,
					Tunnels: []*Tunnel{
						{
							Id:            500,
							UnderlaySrcIP: net.IP{1, 1, 1, 1},
							UnderlayDstIP: net.IP{2, 2, 2, 2},
							OverlaySrcIP:  net.IP{169, 254, 0, 0},
							OverlayDstIP:  net.IP{169, 254, 0, 1},
							DzIp:          net.IP{100, 0, 0, 0},
							Allocated:     true,
							VrfId:         1,
							MetroRouting:  true,
						},
						{
							Id:            501,
							UnderlaySrcIP: net.IP{3, 3, 3, 3},
							UnderlayDstIP: net.IP{4, 4, 4, 4},
							OverlaySrcIP:  net.IP{169, 254, 0, 2},
							OverlayDstIP:  net.IP{169, 254, 0, 3},
							DzIp:          net.IP{100, 0, 0, 1},
							Allocated:     true,
							VrfId:         2,
							MetroRouting:  true,
						},
						{
							Id:            502,
							UnderlaySrcIP: net.IP{5, 5, 5, 5},
							UnderlayDstIP: net.IP{6, 6, 6, 6},
							OverlaySrcIP:  net.IP{169, 254, 0, 4},
							OverlayDstIP:  net.IP{169, 254, 0, 5},
							DzIp:          net.IP{100, 0, 0, 2},
							Allocated:     true,
							VrfId:         2,
							MetroRouting:  true,
						},
					},
				},
				UnknownBgpPeers: []net.IP{
					{169, 254, 0, 7},
				},
			},
			Want: "fixtures/unknown.peer.removal.tmpl",
		},
		{
			Name:        "render_multicast_tunnel_successfully",
			Description: "render config for a multicast tunnel",
			Data: templateData{
				Strings:                  StringsHelper{},
				MulticastGroupBlock:      "239.0.0.0/24",
				TelemetryTWAMPListenPort: 862,
				LocalASN:                 65342,
				UnicastVrfs:              []uint16{1},
				Device: &Device{
					Interfaces:            []Interface{},
					PublicIP:              net.IP{7, 7, 7, 7},
					Vpn4vLoopbackIP:       net.IP{14, 14, 14, 14},
					Vpn4vLoopbackIntfName: "Loopback255",
					IsisNet:               "49.0000.0e0e.0e0e.0000.00",
					ExchangeCode:          "tst",
					BgpCommunity:          10050,
					Tunnels: []*Tunnel{
						{
							Id:            500,
							UnderlaySrcIP: net.IP{1, 1, 1, 1},
							UnderlayDstIP: net.IP{2, 2, 2, 2},
							OverlaySrcIP:  net.IP{169, 254, 0, 0},
							OverlayDstIP:  net.IP{169, 254, 0, 1},
							DzIp:          net.IP{100, 0, 0, 0},
							Allocated:     true,
							IsMulticast:   true,
							MulticastBoundaryList: []net.IP{
								{239, 0, 0, 1},
								{239, 0, 0, 2},
							},
							MulticastSubscribers: []net.IP{
								{239, 0, 0, 1},
								{239, 0, 0, 2},
							},
							MulticastPublishers: []net.IP{},
						},
						{
							Id:            501,
							UnderlaySrcIP: net.IP{3, 3, 3, 3},
							UnderlayDstIP: net.IP{4, 4, 4, 4},
							OverlaySrcIP:  net.IP{169, 254, 0, 2},
							OverlayDstIP:  net.IP{169, 254, 0, 3},
							DzIp:          net.IP{100, 0, 0, 1},
							Allocated:     true,
							IsMulticast:   true,
							MulticastBoundaryList: []net.IP{
								{239, 0, 0, 3},
								{239, 0, 0, 4},
							},
							MulticastSubscribers: []net.IP{},
							MulticastPublishers: []net.IP{
								{239, 0, 0, 3},
								{239, 0, 0, 4},
							},
						},
						{
							Id:            502,
							UnderlaySrcIP: net.IP{5, 5, 5, 5},
							UnderlayDstIP: net.IP{6, 6, 6, 6},
							OverlaySrcIP:  net.IP{169, 254, 0, 4},
							OverlayDstIP:  net.IP{169, 254, 0, 5},
							DzIp:          net.IP{100, 0, 0, 2},
							Allocated:     true,
							IsMulticast:   true,
							MulticastBoundaryList: []net.IP{
								{239, 0, 0, 5},
								{239, 0, 0, 6},
							},
							MulticastSubscribers: []net.IP{
								{239, 0, 0, 5},
								{239, 0, 0, 6},
							},
							MulticastPublishers: []net.IP{
								{239, 0, 0, 5},
								{239, 0, 0, 6},
							},
						},
						// A bare multicast user (no roles yet) must get the subscriber ACL and
						// announce nothing, not fall through to the publisher config.
						{
							Id:                    503,
							UnderlaySrcIP:         net.IP{8, 8, 8, 8},
							UnderlayDstIP:         net.IP{9, 9, 9, 9},
							OverlaySrcIP:          net.IP{169, 254, 0, 6},
							OverlayDstIP:          net.IP{169, 254, 0, 7},
							DzIp:                  net.IP{100, 0, 0, 3},
							Allocated:             true,
							IsMulticast:           true,
							MulticastBoundaryList: []net.IP{},
							MulticastSubscribers:  []net.IP{},
							MulticastPublishers:   []net.IP{},
						},
					},
				},
				UnknownBgpPeers: []net.IP{},
			},
			Want: "fixtures/multicast.tunnel.tmpl",
		},
		{
			Name:        "render_mixed_tunnels_successfully",
			Description: "render config for a mix of unicast and multicast tunnels",
			Data: templateData{
				Strings:                  StringsHelper{},
				MulticastGroupBlock:      "239.0.0.0/24",
				TelemetryTWAMPListenPort: 862,
				LocalASN:                 65342,
				UnicastVrfs:              []uint16{1},
				Device: &Device{
					Interfaces:            []Interface{},
					PublicIP:              net.IP{7, 7, 7, 7},
					Vpn4vLoopbackIP:       net.IP{14, 14, 14, 14},
					Vpn4vLoopbackIntfName: "Loopback255",
					IsisNet:               "49.0000.0e0e.0e0e.0000.00",
					ExchangeCode:          "tst",
					BgpCommunity:          10050,
					Tunnels: []*Tunnel{
						{
							Id:            500,
							UnderlaySrcIP: net.IP{1, 1, 1, 1},
							UnderlayDstIP: net.IP{2, 2, 2, 2},
							OverlaySrcIP:  net.IP{169, 254, 0, 0},
							OverlayDstIP:  net.IP{169, 254, 0, 1},
							DzIp:          net.IP{100, 0, 0, 0},
							Allocated:     true,
							IsMulticast:   true,
							MulticastBoundaryList: []net.IP{
								{239, 0, 0, 1},
								{239, 0, 0, 2},
							},
							MulticastSubscribers: []net.IP{
								{239, 0, 0, 1},
								{239, 0, 0, 2},
							},
							MulticastPublishers: []net.IP{},
						},
						{
							Id:            501,
							UnderlaySrcIP: net.IP{3, 3, 3, 3},
							UnderlayDstIP: net.IP{4, 4, 4, 4},
							OverlaySrcIP:  net.IP{169, 254, 0, 2},
							OverlayDstIP:  net.IP{169, 254, 0, 3},
							DzIp:          net.IP{100, 0, 0, 1},
							Allocated:     true,
							VrfId:         1,
							MetroRouting:  true,
						},
						{
							Id:            502,
							UnderlaySrcIP: net.IP{5, 5, 5, 5},
							UnderlayDstIP: net.IP{6, 6, 6, 6},
							OverlaySrcIP:  net.IP{169, 254, 0, 4},
							OverlayDstIP:  net.IP{169, 254, 0, 5},
							DzIp:          net.IP{100, 0, 0, 2},
							Allocated:     true,
							IsMulticast:   true,
							MulticastBoundaryList: []net.IP{
								{239, 0, 0, 3},
								{239, 0, 0, 4},
								{239, 0, 0, 5},
								{239, 0, 0, 6},
							},
							MulticastSubscribers: []net.IP{
								{239, 0, 0, 3},
								{239, 0, 0, 4},
							},
							MulticastPublishers: []net.IP{
								{239, 0, 0, 5},
								{239, 0, 0, 6},
							},
						},
						{
							Id:            503,
							UnderlaySrcIP: net.IP{7, 7, 7, 7},
							UnderlayDstIP: net.IP{8, 8, 8, 8},
							OverlaySrcIP:  net.IP{169, 254, 0, 6},
							OverlayDstIP:  net.IP{169, 254, 0, 7},
							DzIp:          net.IP{100, 0, 0, 3},
							Allocated:     true,
							IsMulticast:   true,
							MulticastBoundaryList: []net.IP{
								{239, 0, 0, 5},
								{239, 0, 0, 6},
							},
							MulticastSubscribers: []net.IP{},
							MulticastPublishers: []net.IP{
								{239, 0, 0, 5},
								{239, 0, 0, 6},
							},
						},
					},
				},
				UnknownBgpPeers: []net.IP{},
			},
			Want: "fixtures/mixed.tunnel.tmpl",
		},
		{
			Name:        "render_nohardware_tunnels_successfully",
			Description: "render config for a mix of unicast and multicast tunnels with no hardware option",
			Data: templateData{
				Strings:                  StringsHelper{},
				NoHardware:               true,
				MulticastGroupBlock:      "239.0.0.0/24",
				TelemetryTWAMPListenPort: 862,
				LocalASN:                 65342,
				UnicastVrfs:              []uint16{1},
				Device: &Device{
					Interfaces:            []Interface{},
					PublicIP:              net.IP{7, 7, 7, 7},
					Vpn4vLoopbackIP:       net.IP{14, 14, 14, 14},
					Vpn4vLoopbackIntfName: "Loopback255",
					IsisNet:               "49.0000.0e0e.0e0e.0000.00",
					ExchangeCode:          "tst",
					BgpCommunity:          10050,
					Tunnels: []*Tunnel{
						{
							Id:            500,
							UnderlaySrcIP: net.IP{1, 1, 1, 1},
							UnderlayDstIP: net.IP{2, 2, 2, 2},
							OverlaySrcIP:  net.IP{169, 254, 0, 0},
							OverlayDstIP:  net.IP{169, 254, 0, 1},
							DzIp:          net.IP{100, 0, 0, 0},
							Allocated:     true,
							IsMulticast:   true,
							MulticastBoundaryList: []net.IP{
								{239, 0, 0, 1},
								{239, 0, 0, 2},
							},
							MulticastSubscribers: []net.IP{
								{239, 0, 0, 1},
								{239, 0, 0, 2},
							},
							MulticastPublishers: []net.IP{},
						},
						{
							Id:            501,
							UnderlaySrcIP: net.IP{3, 3, 3, 3},
							UnderlayDstIP: net.IP{4, 4, 4, 4},
							OverlaySrcIP:  net.IP{169, 254, 0, 2},
							OverlayDstIP:  net.IP{169, 254, 0, 3},
							DzIp:          net.IP{100, 0, 0, 1},
							Allocated:     true,
							VrfId:         1,
							MetroRouting:  true,
						},
						{
							Id:            502,
							UnderlaySrcIP: net.IP{5, 5, 5, 5},
							UnderlayDstIP: net.IP{6, 6, 6, 6},
							OverlaySrcIP:  net.IP{169, 254, 0, 4},
							OverlayDstIP:  net.IP{169, 254, 0, 5},
							DzIp:          net.IP{100, 0, 0, 2},
							Allocated:     true,
							IsMulticast:   true,
							MulticastBoundaryList: []net.IP{
								{239, 0, 0, 3},
								{239, 0, 0, 4},
								{239, 0, 0, 5},
								{239, 0, 0, 6},
							},
							MulticastSubscribers: []net.IP{
								{239, 0, 0, 3},
								{239, 0, 0, 4},
							},
							MulticastPublishers: []net.IP{
								{239, 0, 0, 5},
								{239, 0, 0, 6},
							},
						},
						{
							Id:            503,
							UnderlaySrcIP: net.IP{7, 7, 7, 7},
							UnderlayDstIP: net.IP{8, 8, 8, 8},
							OverlaySrcIP:  net.IP{169, 254, 0, 6},
							OverlayDstIP:  net.IP{169, 254, 0, 7},
							DzIp:          net.IP{100, 0, 0, 3},
							Allocated:     true,
							IsMulticast:   true,
							MulticastBoundaryList: []net.IP{
								{239, 0, 0, 5},
								{239, 0, 0, 6},
							},
							MulticastSubscribers: []net.IP{},
							MulticastPublishers: []net.IP{
								{239, 0, 0, 5},
								{239, 0, 0, 6},
							},
						},
					},
				},
				UnknownBgpPeers: []net.IP{},
			},
			Want: "fixtures/nohardware.tunnel.tmpl",
		},
		{
			Name:        "render_interfaces_successfully",
			Description: "render config for a set of interfaces",
			Data: templateData{
				Strings:                  StringsHelper{},
				MulticastGroupBlock:      "239.0.0.0/24",
				TelemetryTWAMPListenPort: 862,
				LocalASN:                 65342,
				UnicastVrfs:              []uint16{1},
				Device: &Device{
					PublicIP:              net.IP{7, 7, 7, 7},
					Vpn4vLoopbackIP:       net.IP{14, 14, 14, 14},
					Vpn4vLoopbackIntfName: "Loopback255",
					IsisNet:               "49.0000.0e0e.0e0e.0000.00",
					Ipv4LoopbackIP:        net.IP{13, 13, 13, 13},
					ExchangeCode:          "tst",
					BgpCommunity:          10050,
					Interfaces: []Interface{
						{
							Name:           "Loopback255",
							Ip:             netip.MustParsePrefix("172.31.1.255/32"),
							NodeSegmentIdx: 101,
							InterfaceType:  InterfaceTypeLoopback,
							LoopbackType:   LoopbackTypeVpnv4,
						},
						{
							Name:          "Loopback256",
							Ip:            netip.MustParsePrefix("172.29.1.255/32"),
							InterfaceType: InterfaceTypeLoopback,
							LoopbackType:  LoopbackTypeIpv4,
						},
						{
							Name:          "Switch1/1/1",
							Ip:            netip.MustParsePrefix("172.16.0.0/31"),
							Mtu:           9000,
							InterfaceType: InterfaceTypePhysical,
							Metric:        40000,
							IsLink:        true,
							LinkStatus:    serviceability.LinkStatusActivated,
						},
						{
							Name:                 "Switch1/1/2",
							Mtu:                  9000,
							IsSubInterfaceParent: true,
							InterfaceType:        InterfaceTypePhysical,
						},
						{
							Name:           "Switch1/1/2.100",
							Ip:             netip.MustParsePrefix("172.16.0.2/31"),
							VlanId:         100,
							Mtu:            9000,
							IsSubInterface: true,
							InterfaceType:  InterfaceTypePhysical,
							Metric:         0,
							IsLink:         true, // No metric w/ IsLink true should not render isis config
						},
						{
							Name:           "Switch1/1/2.200",
							Ip:             netip.MustParsePrefix("172.16.0.6/31"),
							VlanId:         200,
							Mtu:            9000,
							IsSubInterface: true,
							InterfaceType:  InterfaceTypePhysical,
							Metric:         40000, // Metric w/ IsLink false should not render isis config
							IsLink:         false,
						},
						{
							Name:           "Switch1/1/2.300",
							Ip:             netip.MustParsePrefix("172.16.0.8/31"),
							VlanId:         300,
							Mtu:            9000,
							IsSubInterface: true,
							InterfaceType:  InterfaceTypePhysical,
							Metric:         40000,
							IsLink:         true,
							LinkStatus:     serviceability.LinkStatusActivated,
						},
						{
							Name:          "Vlan4001",
							Ip:            netip.MustParsePrefix("172.16.0.4/31"),
							Mtu:           9000,
							InterfaceType: InterfaceTypePhysical,
							Metric:        10000,
							IsLink:        true,
							LinkStatus:    serviceability.LinkStatusActivated,
						},
						{
							Name:          "Switch1/1/3",
							Ip:            netip.MustParsePrefix("172.16.0.10/31"),
							Mtu:           9000,
							InterfaceType: InterfaceTypePhysical,
							Metric:        1000000,
							IsLink:        true,
							LinkStatus:    serviceability.LinkStatusSoftDrained,
						},
						{
							Name:          "Switch1/1/4",
							Ip:            netip.MustParsePrefix("172.16.0.12/31"),
							Mtu:           9000,
							InterfaceType: InterfaceTypePhysical,
							Metric:        30000,
							IsLink:        true,
							LinkStatus:    serviceability.LinkStatusHardDrained,
						},
						{
							Name:          "Switch1/1/5",
							Ip:            netip.MustParsePrefix("172.16.0.14/31"),
							Mtu:           1500,
							InterfaceType: InterfaceTypePhysical,
							Metric:        20000,
							IsLink:        true,
							LinkStatus:    serviceability.LinkStatusActivated,
							IsCYOA:        true,
						},
						{
							Name:          "Switch1/1/6",
							Ip:            netip.MustParsePrefix("172.16.0.16/31"),
							Mtu:           1500,
							InterfaceType: InterfaceTypePhysical,
							Metric:        25000,
							IsLink:        true,
							LinkStatus:    serviceability.LinkStatusActivated,
							IsDIA:         true,
						},
					},
				},
				UnknownBgpPeers: []net.IP{},
			},
			Want: "fixtures/interfaces.txt",
		},
		{
			Name:        "render_base_config_successfully",
			Description: "render base device config without tunnels",
			Data: templateData{
				Strings:                  StringsHelper{},
				MulticastGroupBlock:      "239.0.0.0/24",
				TelemetryTWAMPListenPort: 862,
				LocalASN:                 65342,
				UnicastVrfs:              []uint16{1},
				Device: &Device{
					PublicIP:        net.IP{7, 7, 7, 7},
					Vpn4vLoopbackIP: net.IP{14, 14, 14, 14},
					IsisNet:         "49.0000.0e0e.0e0e.0000.00",
					Ipv4LoopbackIP:  net.IP{13, 13, 13, 13},
					ExchangeCode:    "tst",
					BgpCommunity:    10050,
					Interfaces: []Interface{
						{
							Name:           "Loopback255",
							InterfaceType:  InterfaceTypeLoopback,
							LoopbackType:   LoopbackTypeVpnv4,
							Ip:             netip.MustParsePrefix("14.14.14.14/32"),
							NodeSegmentIdx: 15,
						},
						{
							Name:          "Ethernet1/1",
							InterfaceType: InterfaceTypePhysical,
							Ip:            netip.MustParsePrefix("172.16.0.2/31"),
							Mtu:           9000,
							Metric:        40000,
							IsLink:        true,
						},
						{
							Name:          "Ethernet1/2",
							InterfaceType: InterfaceTypePhysical,
							Ip:            netip.MustParsePrefix("172.16.0.4/31"),
							Mtu:           9000,
						},
					},
					Vpn4vLoopbackIntfName: "Loopback255",
					Ipv4LoopbackIntfName:  "Loopback256",
				},
				Vpnv4BgpPeers: []BgpPeer{
					{
						PeerIP:   net.IP{15, 15, 15, 15},
						PeerName: "remote-dzd",
					},
				},
				Ipv4BgpPeers: []BgpPeer{
					{
						PeerIP:   net.IP{12, 12, 12, 12},
						PeerName: "remote-dzd",
					},
				},
			},
			Want: "fixtures/base.config.txt",
		},
		{
			Name:        "render_drained_device_config_successfully",
			Description: "render config for a drained device with BGP, MSDP, and ISIS shutdown",
			Data: templateData{
				Strings:                  StringsHelper{},
				MulticastGroupBlock:      "239.0.0.0/24",
				TelemetryTWAMPListenPort: 862,
				LocalASN:                 65342,
				UnicastVrfs:              []uint16{1},
				Device: &Device{
					PublicIP:        net.IP{7, 7, 7, 7},
					Vpn4vLoopbackIP: net.IP{14, 14, 14, 14},
					IsisNet:         "49.0000.0e0e.0e0e.0000.00",
					Ipv4LoopbackIP:  net.IP{13, 13, 13, 13},
					ExchangeCode:    "tst",
					BgpCommunity:    10050,
					Status:          serviceability.DeviceStatusDrained,
					Interfaces: []Interface{
						{
							Name:           "Loopback255",
							InterfaceType:  InterfaceTypeLoopback,
							LoopbackType:   LoopbackTypeVpnv4,
							Ip:             netip.MustParsePrefix("14.14.14.14/32"),
							NodeSegmentIdx: 15,
						},
						{
							Name:          "Ethernet1/1",
							InterfaceType: InterfaceTypePhysical,
							Ip:            netip.MustParsePrefix("172.16.0.2/31"),
							Mtu:           9000,
							Metric:        40000,
							IsLink:        true,
						},
						{
							Name:          "Ethernet1/2",
							InterfaceType: InterfaceTypePhysical,
							Ip:            netip.MustParsePrefix("172.16.0.4/31"),
							Mtu:           9000,
						},
					},
					Vpn4vLoopbackIntfName: "Loopback255",
					Ipv4LoopbackIntfName:  "Loopback256",
				},
				Vpnv4BgpPeers: []BgpPeer{
					{
						PeerIP:   net.IP{15, 15, 15, 15},
						PeerName: "remote-dzd",
					},
				},
				Ipv4BgpPeers: []BgpPeer{
					{
						PeerIP:   net.IP{12, 12, 12, 12},
						PeerName: "remote-dzd",
					},
				},
			},
			Want: "fixtures/base.config.drained.txt",
		},
		{
			Name:        "render_multi_vrf_tunnels_successfully",
			Description: "render config for unicast tunnels across multiple VRFs",
			Data: templateData{
				Strings:                  StringsHelper{},
				MulticastGroupBlock:      "239.0.0.0/24",
				TelemetryTWAMPListenPort: 862,
				LocalASN:                 65342,
				UnicastVrfs:              []uint16{1, 2},
				Device: &Device{
					PublicIP:              net.IP{7, 7, 7, 7},
					Vpn4vLoopbackIP:       net.IP{14, 14, 14, 14},
					Vpn4vLoopbackIntfName: "Loopback255",
					Interfaces:            []Interface{},
					IsisNet:               "49.0000.0e0e.0e0e.0000.00",
					ExchangeCode:          "tst",
					BgpCommunity:          10050,
					Tunnels: []*Tunnel{
						{
							Id:            500,
							UnderlaySrcIP: net.IP{1, 1, 1, 1},
							UnderlayDstIP: net.IP{2, 2, 2, 2},
							OverlaySrcIP:  net.IP{169, 254, 0, 0},
							OverlayDstIP:  net.IP{169, 254, 0, 1},
							DzIp:          net.IP{100, 0, 0, 0},
							Allocated:     true,
							VrfId:         1,
							MetroRouting:  true,
						},
						{
							Id:            501,
							UnderlaySrcIP: net.IP{3, 3, 3, 3},
							UnderlayDstIP: net.IP{4, 4, 4, 4},
							OverlaySrcIP:  net.IP{169, 254, 0, 2},
							OverlayDstIP:  net.IP{169, 254, 0, 3},
							DzIp:          net.IP{100, 0, 0, 1},
							Allocated:     true,
							VrfId:         2,
							MetroRouting:  true,
						},
					},
				},
				UnknownBgpPeers: nil,
			},
			Want: "fixtures/multi.vrf.tunnel.tmpl",
		},
		{
			Name:        "render_metro_routing_disabled_tunnels_successfully",
			Description: "render config for unicast tunnels with metro routing disabled",
			Data: templateData{
				Strings:                  StringsHelper{},
				MulticastGroupBlock:      "239.0.0.0/24",
				TelemetryTWAMPListenPort: 862,
				LocalASN:                 65342,
				UnicastVrfs:              []uint16{1},
				Device: &Device{
					PublicIP:              net.IP{7, 7, 7, 7},
					Vpn4vLoopbackIP:       net.IP{14, 14, 14, 14},
					Vpn4vLoopbackIntfName: "Loopback255",
					Interfaces:            []Interface{},
					IsisNet:               "49.0000.0e0e.0e0e.0000.00",
					ExchangeCode:          "tst",
					BgpCommunity:          10050,
					Tunnels: []*Tunnel{
						{
							Id:            500,
							UnderlaySrcIP: net.IP{1, 1, 1, 1},
							UnderlayDstIP: net.IP{2, 2, 2, 2},
							OverlaySrcIP:  net.IP{169, 254, 0, 0},
							OverlayDstIP:  net.IP{169, 254, 0, 1},
							DzIp:          net.IP{100, 0, 0, 0},
							Allocated:     true,
							VrfId:         1,
							MetroRouting:  false,
						},
						{
							Id:            501,
							UnderlaySrcIP: net.IP{3, 3, 3, 3},
							UnderlayDstIP: net.IP{4, 4, 4, 4},
							OverlaySrcIP:  net.IP{169, 254, 0, 2},
							OverlayDstIP:  net.IP{169, 254, 0, 3},
							DzIp:          net.IP{100, 0, 0, 1},
							Allocated:     true,
							VrfId:         1,
							MetroRouting:  false,
						},
					},
				},
				UnknownBgpPeers: nil,
			},
			Want: "fixtures/metro.routing.disabled.tunnel.tmpl",
		},
		{
			Name:        "render_multi_vrf_mixed_metro_routing_successfully",
			Description: "render config for unicast tunnels across VRFs with mixed metro routing settings",
			Data: templateData{
				Strings:                  StringsHelper{},
				MulticastGroupBlock:      "239.0.0.0/24",
				TelemetryTWAMPListenPort: 862,
				LocalASN:                 65342,
				UnicastVrfs:              []uint16{1, 2},
				Device: &Device{
					PublicIP:              net.IP{7, 7, 7, 7},
					Vpn4vLoopbackIP:       net.IP{14, 14, 14, 14},
					Vpn4vLoopbackIntfName: "Loopback255",
					Interfaces:            []Interface{},
					IsisNet:               "49.0000.0e0e.0e0e.0000.00",
					ExchangeCode:          "tst",
					BgpCommunity:          10050,
					Tunnels: []*Tunnel{
						{
							Id:            500,
							UnderlaySrcIP: net.IP{1, 1, 1, 1},
							UnderlayDstIP: net.IP{2, 2, 2, 2},
							OverlaySrcIP:  net.IP{169, 254, 0, 0},
							OverlayDstIP:  net.IP{169, 254, 0, 1},
							DzIp:          net.IP{100, 0, 0, 0},
							Allocated:     true,
							VrfId:         1,
							MetroRouting:  true,
						},
						{
							Id:            501,
							UnderlaySrcIP: net.IP{3, 3, 3, 3},
							UnderlayDstIP: net.IP{4, 4, 4, 4},
							OverlaySrcIP:  net.IP{169, 254, 0, 2},
							OverlayDstIP:  net.IP{169, 254, 0, 3},
							DzIp:          net.IP{100, 0, 0, 1},
							Allocated:     true,
							VrfId:         2,
							MetroRouting:  false,
						},
					},
				},
				UnknownBgpPeers: nil,
			},
			Want: "fixtures/multi.vrf.mixed.metro.routing.tunnel.tmpl",
		},
		{
			Name:        "render_flex_algo_enabled_successfully",
			Description: "render config with flex-algo enabled: interface admin-groups, node-segments, router TE block, BGP color stamping",
			Data: templateData{
				Strings:                  StringsHelper{},
				MulticastGroupBlock:      "239.0.0.0/24",
				TelemetryTWAMPListenPort: 862,
				LocalASN:                 65342,
				UnicastVrfs:              []uint16{1},
				Config: func() *FeaturesConfig {
					cfg := &FeaturesConfig{}
					cfg.Features.FlexAlgo.Enabled = true
					cfg.Features.FlexAlgo.CommunityStamping.All = true
					return cfg
				}(),
				AllTopologies: []TopologyModel{
					{
						Name:           "unicast-default",
						AdminGroupBit:  1,
						FlexAlgoNumber: 129,
						Color:          2,
						ConstraintStr:  "include-any",
					},
				},
				Device: &Device{
					PubKey:                "4uQeVj5tqViQh7yWWGStvkEG1Zmhx6uasJtWCJziofM",
					PublicIP:              net.IP{7, 7, 7, 7},
					Vpn4vLoopbackIP:       net.IP{14, 14, 14, 14},
					Vpn4vLoopbackIntfName: "Loopback255",
					IsisNet:               "49.0000.0e0e.0e0e.0000.00",
					ExchangeCode:          "tst",
					BgpCommunity:          10050,
					Interfaces: []Interface{
						{
							Name:           "Ethernet1/1",
							Ip:             netip.MustParsePrefix("172.16.0.2/31"),
							Mtu:            9000,
							InterfaceType:  InterfaceTypePhysical,
							Metric:         40000,
							IsLink:         true,
							LinkStatus:     serviceability.LinkStatusActivated,
							LinkTopologies: []string{"unicast-default"},
						},
						{
							Name:           "Loopback255",
							Ip:             netip.MustParsePrefix("14.14.14.14/32"),
							NodeSegmentIdx: 100,
							InterfaceType:  InterfaceTypeLoopback,
							LoopbackType:   LoopbackTypeVpnv4,
							FlexAlgoNodeSegments: []FlexAlgoNodeSegmentModel{
								{NodeSegmentIdx: 200, TopologyName: "unicast-default"},
							},
						},
					},
					Tunnels: []*Tunnel{
						{
							Id:                   500,
							UnderlaySrcIP:        net.IP{1, 1, 1, 1},
							UnderlayDstIP:        net.IP{2, 2, 2, 2},
							OverlaySrcIP:         net.IP{169, 254, 0, 0},
							OverlayDstIP:         net.IP{169, 254, 0, 1},
							DzIp:                 net.IP{100, 0, 0, 0},
							Allocated:            true,
							VrfId:                1,
							MetroRouting:         true,
							TenantPubKey:         "g35TxFqwMx95vCk63fTxGTHb6ei4W24qg5t2x6xD3cT",
							TenantTopologyColors: "color 2",
						},
					},
				},
			},
			Want: "fixtures/base.config.flex-algo.txt",
		},
		{
			Name:        "render_flex_algo_disabled_cleanup_successfully",
			Description: "render config with flex-algo disabled but topologies present: cleanup commands emitted, no TE config",
			Data: templateData{
				Strings:                  StringsHelper{},
				MulticastGroupBlock:      "239.0.0.0/24",
				TelemetryTWAMPListenPort: 862,
				LocalASN:                 65342,
				UnicastVrfs:              []uint16{1},
				Config:                   &FeaturesConfig{},
				AllTopologies: []TopologyModel{
					{
						Name:           "unicast-default",
						AdminGroupBit:  0,
						FlexAlgoNumber: 128,
						Color:          1,
						ConstraintStr:  "include-any",
					},
				},
				Device: &Device{
					PublicIP:              net.IP{7, 7, 7, 7},
					Vpn4vLoopbackIP:       net.IP{14, 14, 14, 14},
					Vpn4vLoopbackIntfName: "Loopback255",
					IsisNet:               "49.0000.0e0e.0e0e.0000.00",
					ExchangeCode:          "tst",
					BgpCommunity:          10050,
					Interfaces: []Interface{
						{
							Name:           "Ethernet1/1",
							Ip:             netip.MustParsePrefix("172.16.0.2/31"),
							Mtu:            9000,
							InterfaceType:  InterfaceTypePhysical,
							Metric:         40000,
							IsLink:         true,
							LinkStatus:     serviceability.LinkStatusActivated,
							LinkTopologies: []string{"unicast-default"},
						},
						{
							Name:           "Loopback255",
							Ip:             netip.MustParsePrefix("14.14.14.14/32"),
							NodeSegmentIdx: 100,
							InterfaceType:  InterfaceTypeLoopback,
							LoopbackType:   LoopbackTypeVpnv4,
							FlexAlgoNodeSegments: []FlexAlgoNodeSegmentModel{
								{NodeSegmentIdx: 200, TopologyName: "unicast-default"},
							},
						},
					},
					Tunnels: []*Tunnel{
						{
							Id:                   500,
							UnderlaySrcIP:        net.IP{1, 1, 1, 1},
							UnderlayDstIP:        net.IP{2, 2, 2, 2},
							OverlaySrcIP:         net.IP{169, 254, 0, 0},
							OverlayDstIP:         net.IP{169, 254, 0, 1},
							DzIp:                 net.IP{100, 0, 0, 0},
							Allocated:            true,
							VrfId:                1,
							MetroRouting:         true,
							TenantPubKey:         "g35TxFqwMx95vCk63fTxGTHb6ei4W24qg5t2x6xD3cT",
							TenantTopologyColors: "color 1",
						},
					},
				},
			},
			Want: "fixtures/base.config.flex-algo-disabled.txt",
		},
	}

	for _, test := range tests {
		t.Run(test.Name, func(t *testing.T) {
			got, err := renderConfig(test.Data)
			if err != nil {
				t.Fatalf("error rendering template: %v", err)
			}
			var want []byte
			if strings.HasSuffix(test.Want, ".tmpl") {
				templateData := map[string]int{
					"StartTunnel": config.StartUserTunnelNum,
					"EndTunnel":   config.StartUserTunnelNum + config.DefaultMaxUserTunnelSlots - 1,
				}
				rendered, err := renderTemplateFile(test.Want, templateData)
				if err != nil {
					t.Fatalf("error rendering test fixture %s: %v", test.Want, err)
				}
				want = []byte(rendered)
			} else {
				var err error
				want, err = os.ReadFile(test.Want)
				if err != nil {
					t.Fatalf("error reading test fixture %s: %v", test.Want, err)
				}
			}
			if diff := cmp.Diff(string(want), got); diff != "" {
				t.Errorf("renderTunnels mismatch in fixture %s (-want +got):\n%s", test.Want, diff)
			}
		})
	}
}

// A transit device has no public IP (0.0.0.0). Its unicast VRFs must take the
// VPNv4 loopback as router-id instead of the invalid 0.0.0.0.
func TestRenderConfigVrfRouterIDWithoutPublicIP(t *testing.T) {
	for _, tc := range []struct {
		name     string
		publicIP net.IP
		want     string
	}{
		{name: "public_ip", publicIP: net.IP{7, 7, 7, 7}, want: "7.7.7.7"},
		{name: "unspecified_public_ip", publicIP: net.IPv4zero.To4(), want: "14.14.14.14"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			data := templateData{
				Strings:                  StringsHelper{},
				MulticastGroupBlock:      "239.0.0.0/24",
				TelemetryTWAMPListenPort: 862,
				LocalASN:                 65342,
				UnicastVrfs:              []uint16{1, 2},
				Device: &Device{
					PublicIP:        tc.publicIP,
					Vpn4vLoopbackIP: net.IP{14, 14, 14, 14},
					IsisNet:         "49.0000.0e0e.0e0e.0000.00",
					ExchangeCode:    "tst",
					BgpCommunity:    10050,
					Interfaces:      []Interface{},
				},
			}

			got, err := renderConfig(data)
			if err != nil {
				t.Fatalf("renderConfig() error: %v", err)
			}
			for _, vrf := range []string{"1", "2"} {
				want := "   vrf vrf" + vrf + "\n" +
					"      rd 65342:" + vrf + "\n" +
					"      route-target import vpn-ipv4 65342:" + vrf + "\n" +
					"      route-target export vpn-ipv4 65342:" + vrf + "\n" +
					"      router-id " + tc.want + "\n"
				if !strings.Contains(got, want) {
					t.Fatalf("rendered config missing %q\nconfig:\n%s", want, got)
				}
			}
			if strings.Contains(got, "router-id 0.0.0.0") {
				t.Fatalf("rendered router-id 0.0.0.0\nconfig:\n%s", got)
			}
		})
	}
}
