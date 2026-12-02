package bgp

import (
	"context"
	"fmt"
	"log/slog"
	"net"
	"net/netip"
	"sync"
	"sync/atomic"
	"time"

	"github.com/jwhited/corebgp"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/routing"
	gobgp "github.com/osrg/gobgp/v4/pkg/packet/bgp"
	"golang.org/x/sys/unix"
)

type Plugin struct {
	AdvertisedNLRI    []NLRI
	PeerStatusChan    chan SessionEvent
	RouteSrc          net.IP
	RouteTable        int // kernel routing table to target for writing/removing
	NoInstall         bool
	RouteReaderWriter RouteReaderWriter

	// These fields are used to track the initial establishment of the BGP session.
	startedAt              time.Time
	initialallyEstablished atomic.Bool
	currentlyEstablished   atomic.Bool // for timeout, reset on close

	// peerAddr is stored so the timeout goroutine can emit events
	peerAddr net.IP

	// mu protects the critical section between OnEstablished and emitTimeoutStatus
	// to prevent a TOCTOU race where the timeout fires just as the session establishes.
	mu sync.Mutex

	cancelTimeout context.CancelFunc

	tcpConnected atomic.Bool // set when GetCapabilities is called

	// deleted is set when the peer is intentionally deleted via DeletePeer().
	// This distinguishes intentional deletion from network connectivity issues.
	deleted atomic.Bool
}

const (
	BGPSessionTimeout = 30 * time.Second
)

func NewBgpPlugin(
	advertised []NLRI,
	routeSrc net.IP,
	routeTable int,
	peerStatus chan SessionEvent,
	noInstall bool,
	routeReaderWriter RouteReaderWriter) *Plugin {
	return &Plugin{
		AdvertisedNLRI:    advertised,
		RouteSrc:          routeSrc,
		RouteTable:        routeTable,
		PeerStatusChan:    peerStatus,
		NoInstall:         noInstall,
		RouteReaderWriter: routeReaderWriter,
		startedAt:         time.Now(),
	}
}

func (p *Plugin) GetCapabilities(peer corebgp.PeerConfig) []corebgp.Capability {
	p.tcpConnected.Store(true)
	caps := make([]corebgp.Capability, 0)
	caps = append(caps, corebgp.NewMPExtensionsCapability(corebgp.AFI_IPV4, corebgp.SAFI_UNICAST))
	p.peerAddr = net.ParseIP(peer.RemoteAddress.String())
	p.PeerStatusChan <- SessionEvent{
		PeerAddr: net.ParseIP(peer.RemoteAddress.String()),
		Session:  Session{SessionStatus: SessionStatusPending, LastSessionUpdate: time.Now().Unix()},
	}
	return caps
}

func (p *Plugin) startSessionTimeout() {
	if p.cancelTimeout != nil {
		p.cancelTimeout()
	}
	ctx, cancel := context.WithCancel(context.Background())
	p.cancelTimeout = cancel
	go func() {
		select {
		case <-ctx.Done():
			return
		case <-time.After(BGPSessionTimeout):
			p.emitTimeoutStatus()
		}
	}()
}

// emitTimeoutStatus checks the current session state and emits the appropriate
// timeout status (Failed or Unreachable)
func (p *Plugin) emitTimeoutStatus() bool {
	p.mu.Lock()
	defer p.mu.Unlock()

	// Don't emit status for deleted peers
	if p.deleted.Load() {
		return false
	}
	if p.currentlyEstablished.Load() {
		return false
	}

	var status SessionStatus
	if !p.tcpConnected.Load() {
		status = SessionStatusUnreachable
		slog.Warn("bgp: network unreachable - TCP connection never established", "peer", p.peerAddr)
	} else {
		status = SessionStatusFailed
		slog.Warn("bgp: session failed - BGP handshake incomplete", "peer", p.peerAddr)
	}

	p.PeerStatusChan <- SessionEvent{
		PeerAddr: p.peerAddr,
		Session:  Session{SessionStatus: status, LastSessionUpdate: time.Now().Unix()},
	}
	MetricSessionStatus.Set(0)
	return true
}

func (p *Plugin) OnOpenMessage(peer corebgp.PeerConfig, routerID netip.Addr, capabilities []corebgp.Capability) *corebgp.Notification {
	slog.Info("bgp: peer initializing", "peer", peer.RemoteAddress)
	p.PeerStatusChan <- SessionEvent{
		PeerAddr: net.ParseIP(peer.RemoteAddress.String()),
		Session:  Session{SessionStatus: SessionStatusInitializing, LastSessionUpdate: time.Now().Unix()},
	}
	MetricSessionStatus.Set(0)
	return nil
}

func (p *Plugin) OnEstablished(peer corebgp.PeerConfig, writer corebgp.UpdateMessageWriter) corebgp.UpdateMessageHandler {
	// Set established flag under lock BEFORE canceling timeout to prevent race
	// with emitTimeoutStatus. This ensures that if the timeout goroutine has
	// already escaped the select and is about to emit, it will see the flag.
	p.mu.Lock()
	p.currentlyEstablished.Store(true)
	p.mu.Unlock()

	if p.cancelTimeout != nil {
		p.cancelTimeout()
	}

	if p.initialallyEstablished.CompareAndSwap(false, true) {
		// If this is the first time we've established the session, record the duration.
		// If the session is closed and then re-established within the lifetime of the same BGP plugin,
		// we don't want to record the duration again since we have no starting time to compare to for
		// those instances.
		duration := time.Since(p.startedAt)
		MetricSessionEstablishedDuration.WithLabelValues(peer.RemoteAddress.String()).Observe(duration.Seconds())
		slog.Info("bgp: peer established", "duration", duration.String(), "peer", peer.RemoteAddress)
	} else {
		slog.Info("bgp: peer re-established", "peer", peer.RemoteAddress)
	}
	for _, nlri := range p.AdvertisedNLRI {
		update, err := p.buildUpdate(nlri)
		if err != nil {
			slog.Error("bgp: error building update message", "error", err)
			continue
		}
		// TODO: check if the generated update is malformed
		if err := writer.WriteUpdate(update); err != nil {
			slog.Error("bgp: error writing update to peer", "peer", peer.RemoteAddress, "error", err)
		}
	}
	p.PeerStatusChan <- SessionEvent{
		PeerAddr: net.ParseIP(peer.RemoteAddress.String()),
		Session:  Session{SessionStatus: SessionStatusUp, LastSessionUpdate: time.Now().Unix()},
	}
	MetricSessionStatus.Set(1)
	return p.handleUpdate
}

func (p *Plugin) OnClose(peer corebgp.PeerConfig) {
	if p.cancelTimeout != nil {
		p.cancelTimeout()
	}

	p.currentlyEstablished.Store(false)

	slog.Info("bgp: peer closed", "peer", peer.RemoteAddress)
	p.PeerStatusChan <- SessionEvent{
		PeerAddr: net.ParseIP(peer.RemoteAddress.String()),
		Session:  Session{SessionStatus: SessionStatusDown, LastSessionUpdate: time.Now().Unix()},
	}
	// If NoInstall is set, this peer never installed routes into the kernel,
	// so there is nothing to clean up.
	if !p.NoInstall {
		peerGw := peer.RemoteAddress.AsSlice()
		slog.Info("bgp: flushing routes for peer", "peer", peer.RemoteAddress)

		// Stop the route reconciler restoring routes via the peer before the
		// flush: routes already gone from the kernel get no RouteDelete below,
		// and forgetting after the listing would let a reconcile tick in between
		// reinstall one toward a peer that is down.
		routing.ForgetRoutesVia(p.RouteReaderWriter, net.IP(peerGw))

		protocol := unix.RTPROT_BGP // 186
		routes, err := p.RouteReaderWriter.RouteByProtocol(protocol)
		if err != nil {
			slog.Error("routes: error getting routes by protocol on peer close", "protocol", protocol, "error", err)
		}
		for _, route := range routes {
			if !route.NextHop.Equal(net.IP(peerGw)) {
				continue
			}
			if err := p.RouteReaderWriter.RouteDelete(route); err != nil {
				slog.Error("routes: error deleting route on peer close", "route", route.String(), "error", err)
				continue
			}
		}
	}

	MetricSessionStatus.Set(0)

	// Only start a new timeout if the peer was not intentionally deleted.
	// If deleted, corebgp won't retry and we don't need timeout tracking.
	if !p.deleted.Load() {
		p.startSessionTimeout()
	}
}

// MarkDeleted marks the plugin as intentionally deleted. This prevents
// OnClose from starting a new session timeout for a peer that won't reconnect.
// It also cancels any in-flight timeout that may have been started from a
// prior network disconnect.
func (p *Plugin) MarkDeleted() {
	p.deleted.Store(true)
	if p.cancelTimeout != nil {
		p.cancelTimeout()
	}
}

func (p *Plugin) handleUpdate(peer corebgp.PeerConfig, u []byte) *corebgp.Notification {
	startTime := time.Now()
	defer func() {
		MetricHandleUpdateDuration.Observe(time.Since(startTime).Seconds())
	}()

	if p.NoInstall {
		return nil
	}
	update := gobgp.BGPUpdate{}
	if err := update.DecodeFromBytes(u); err != nil {
		// TODO: send back notification message
		slog.Error("bgp: error decoding update message", "remote address", peer.RemoteAddress, "error", err)
		return nil
	}
	var nexthop net.IP
	slog.Info("bgp: processing update", "peer", peer.RemoteAddress, "withdrawals", len(update.WithdrawnRoutes), "nlri", len(update.NLRI))
	for _, withdrawn := range update.WithdrawnRoutes {
		prefix, ok := withdrawn.NLRI.(*gobgp.IPAddrPrefix)
		if !ok {
			slog.Error("bgp: unexpected withdrawn route type", "remote address", peer.RemoteAddress, "route", withdrawn.String())
			continue
		}
		slog.Info("bgp: got withdraw for prefix", "route", prefix.String(), "next_hop", peer.RemoteAddress.String())
		// Nexthop is not included on a withdraw so we need to use the peer address upstream when writing to netlink.
		// If we don't include a nexthop/gw to netlink, and there are multiple routes, the kernel will remove
		// the first it finds.

		route := &routing.Route{Src: p.RouteSrc, Dst: prefixToIPNet(prefix.Prefix), Table: p.RouteTable, NextHop: peer.RemoteAddress.AsSlice()}
		slog.Info("routes: removing route from table", "table", p.RouteTable, "dz route", route.String())
		err := p.RouteReaderWriter.RouteDelete(route)
		if err != nil {
			slog.Error("routes: error removing route from table", "table", p.RouteTable, "error", err, "route", route.String())
		}
	}

	for _, attr := range update.PathAttributes {
		switch attr.GetType() {
		case gobgp.BGP_ATTR_TYPE_NEXT_HOP:

			// AsSlice returns nil for the zero Addr, so a missing value still leaves nexthop nil.
			nexthop = attr.(*gobgp.PathAttributeNextHop).Value.AsSlice()
			if nexthop == nil {
				slog.Info("bgp: no nexthop found in update message")
			}
		}
	}

	for _, n := range update.NLRI {
		prefix, ok := n.NLRI.(*gobgp.IPAddrPrefix)
		if !ok {
			slog.Error("bgp: unexpected nlri type", "remote address", peer.RemoteAddress, "nlri", n.String())
			continue
		}
		// If we get a prefix, we should write it to the kernel RIB
		slog.Info("bgp: got nlri prefix", "prefix", prefix.String(), "nexthop", nexthop.String())
		route := &routing.Route{
			Src:      p.RouteSrc,
			Dst:      prefixToIPNet(prefix.Prefix),
			Table:    p.RouteTable,
			NextHop:  nexthop,
			Protocol: unix.RTPROT_BGP}
		slog.Info("routes: writing route", "table", p.RouteTable, "dz route", route.String())
		if err := p.RouteReaderWriter.RouteAdd(route); err != nil {
			slog.Error("routes: error writing route", "table", p.RouteTable, "error", err, "route", route.String())
		}
	}
	return nil
}

// prefixToIPNet converts an IPv4 prefix decoded by gobgp into the 4-byte
// net.IPNet form that the routing package writes to netlink.
func prefixToIPNet(prefix netip.Prefix) *net.IPNet {
	return &net.IPNet{IP: prefix.Addr().AsSlice(), Mask: net.CIDRMask(prefix.Bits(), 32)}
}

func (p *Plugin) buildUpdate(nlri NLRI) ([]byte, error) {
	nexthopAddr, err := netip.ParseAddr(nlri.NextHop)
	if err != nil {
		return nil, fmt.Errorf("invalid nexthop %q: %w", nlri.NextHop, err)
	}
	prefixAddr, err := netip.ParseAddr(nlri.Prefix)
	if err != nil {
		return nil, fmt.Errorf("invalid prefix %q: %w", nlri.Prefix, err)
	}
	prefixAddr = prefixAddr.Unmap()
	if !prefixAddr.Is4() {
		return nil, fmt.Errorf("prefix %q is not an IPv4 address", nlri.Prefix)
	}
	origin := gobgp.NewPathAttributeOrigin(0)
	// med := gobgp.NewPathAttributeMultiExitDisc(0)
	nexthop, err := gobgp.NewPathAttributeNextHop(nexthopAddr.Unmap())
	if err != nil {
		return nil, err
	}
	param := gobgp.NewAs4PathParam(2, nlri.AsPath)
	aspath := gobgp.NewPathAttributeAsPath([]gobgp.AsPathParamInterface{param})
	prefix, err := gobgp.NewIPAddrPrefix(netip.PrefixFrom(prefixAddr, int(nlri.PrefixLength)))
	if err != nil {
		return nil, err
	}
	update := gobgp.NewBGPUpdateMessage(
		[]gobgp.PathNLRI{},
		[]gobgp.PathAttributeInterface{origin, nexthop, aspath},
		[]gobgp.PathNLRI{{NLRI: prefix}})
	return update.Body.Serialize()
}
