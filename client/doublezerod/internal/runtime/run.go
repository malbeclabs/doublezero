package runtime

import (
	"context"
	"encoding/json"
	"fmt"
	"log/slog"
	"net"
	"net/http"
	"os"
	"time"

	"github.com/gagliardetto/solana-go"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/api"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/bgp"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/latency"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/liveness"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/manager"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/multicast"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/onchain"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/pim"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/reconcile"
	"github.com/malbeclabs/doublezero/client/doublezerod/internal/routing"
	"github.com/malbeclabs/doublezero/config"
	"github.com/malbeclabs/doublezero/smartcontract/sdk/go/serviceability"
	dzrpc "github.com/malbeclabs/doublezero/tools/solana/pkg/rpc"
	"golang.org/x/sys/unix"
)

const (
	updateInstalledRoutesGaugeInterval = 10 * time.Second
)

// restoreClientIPPin decides whether a pin loaded from the state file may be used as this
// run's client IP, returning it when it may and "" to fall back to discovery.
//
// `/enable` checks local assignment before accepting a pin, but that says nothing about now:
// an address can leave with a DHCP lease, a NIC swap or a re-addressing while the daemon is
// down. Coming back up pinned to an address the kernel no longer holds, the reconciler would
// match no onchain user and build no tunnel, and there is no un-pin path short of editing the
// state file — so the check is repeated here rather than trusted from whenever it last ran.
//
// A rejected pin is dropped rather than kept dormant. Holding an address the daemon is not using
// is the worse failure: it would be reported as the pin in effect, written back by the next state
// write, and applied again on some later restart once the address happened to return — a silent
// address migration triggered by nothing the operator did, and a state file that disagrees with
// the running daemon in the meantime. The warning says so, and re-pinning is one `connect
// --client-ip` away.
//
// An enumeration failure keeps the pin: that is a failure to check, not a failed check.
//
// Both of `/enable`'s checks are repeated, not just local assignment. A non-global pin is the
// same lockout by a different route — no user can exist onchain at one, so the reconciler
// matches nothing — and it is the shape a pin most easily decays into, an address that was
// globally routable when pinned and sits behind CGNAT after a re-addressing.
func restoreClientIPPin(pinned string, isAssigned func(net.IP) (bool, error)) string {
	ip := net.ParseIP(pinned)
	if ip == nil || ip.To4() == nil {
		slog.Warn("reconciler: ignoring unusable pinned client IP, falling back to discovery", "pinned", pinned)
		return ""
	}
	if !manager.IsPublicIPv4(ip.To4()) {
		slog.Warn("reconciler: pinned client IP is not globally routable, falling back to discovery; the pin is dropped, re-pin with `doublezero connect --client-ip`", "pinned", pinned)
		return ""
	}
	assigned, err := isAssigned(ip.To4())
	if err != nil {
		slog.Warn("reconciler: could not verify pinned client IP, using it anyway", "pinned", pinned, "error", err)
		return pinned
	}
	if !assigned {
		slog.Warn("reconciler: pinned client IP is not assigned to any interface that is up on this host, falling back to discovery; the pin is dropped, re-pin with `doublezero connect --client-ip` once the address is back", "pinned", pinned)
		return ""
	}
	return pinned
}

func Run(ctx context.Context, sockFile string, routeConfigPath string, enableLatencyProbing, enableLatencyMetrics, latencyProbeTunnelEndpoints, latencySingleSocket bool, networkConfig *config.NetworkConfig, probeInterval, cacheUpdateInterval int, lmc *liveness.ManagerConfig, clientIP string, reconcilerPollInterval int, reconcilerFetchTimeout int, stateDir string, onchainRPCTimeout time.Duration, routeReconcileInterval time.Duration) error {
	// The route reconciler decorates raw netlink at the base of the routing
	// chain, so every kernel route write and tunnel deletion in the daemon flows
	// through it regardless of which subsystem (route liveness, the BGP server
	// directly, or services teardown) drives the write. It must sit *below* the
	// ConfiguredRouteReaderWriter so excluded destinations never reach it.
	nlr := reconcile.New(slog.Default(), routing.Netlink{}, routeReconcileInterval, nil)
	nlr.Start(ctx)
	defer nlr.Stop()

	var crw bgp.RouteReaderWriter
	var cr *routing.ConfiguredRoutes
	if _, err := os.Stat(routeConfigPath); os.IsNotExist(err) {
		crw = nlr
	} else {
		cr, err = routing.NewConfiguredRoutes(routeConfigPath)
		if err != nil {
			return fmt.Errorf("error creating configured routes: %v", err)
		}
		crw, err = routing.NewConfiguredRouteReaderWriter(slog.Default(), nlr, cr)
		if err != nil {
			return fmt.Errorf("error creating configured route reader writer: %v", err)
		}
	}

	// If the liveness manager config is not nil, create a new manager.
	// Otherwise, completely disable the liveness subsystem.
	// TODO(snormore): The scenario where the liveness subsystem is completely disabled is
	// temporary for initial rollout testing.
	var lm liveness.Manager
	if lmc != nil {
		lmc.Netlinker = crw
		var err error
		lm, err = liveness.NewManager(ctx, lmc, cr)
		if err != nil {
			return fmt.Errorf("error creating liveness manager: %v", err)
		}
		defer lm.Close()
	}

	bgp, err := bgp.NewBgpServer(net.IPv4(1, 1, 1, 1), crw, lm)
	if err != nil {
		return fmt.Errorf("error creating bgp server: %v", err)
	}

	register := pim.NewRegisterSender()
	pim := pim.NewPIMServer()
	heartbeat := multicast.NewHeartbeatSender()

	// Create a shared caching fetcher for both reconciler and latency manager
	// to avoid duplicate RPC calls to GetProgramAccounts.
	pid, err := solana.PublicKeyFromBase58(networkConfig.ServiceabilityProgramID.String())
	if err != nil {
		return fmt.Errorf("error parsing program ID: %v", err)
	}
	svcClient := serviceability.New(dzrpc.NewWithRetries(networkConfig.LedgerPublicRPCURL, nil), pid)
	cachingFetcher := onchain.NewCachingFetcher(svcClient, onchain.DefaultCacheTTL, onchainRPCTimeout)

	state, err := manager.LoadOrMigrateState(stateDir)
	if err != nil {
		return fmt.Errorf("error loading reconciler state: %w", err)
	}
	slog.Info("reconciler: loaded state", "enabled", state.ReconcilerEnabled, "client_ip", state.ClientIP, "owner", state.Owner)

	// Precedence: the daemon's own -client-ip flag, then an address pinned by a previous
	// `connect --client-ip`, then discovery. The flag comes from the unit file and is the
	// operator's standing configuration for this host, so it outranks a pin left by a
	// connection; without it, restoring the pin is what keeps a restart from reverting the
	// host to its discovered address and tearing the tunnel down.
	effectiveClientIP := clientIP
	pinnedClientIP := state.ClientIP
	if clientIP != "" && state.ClientIP != "" && state.ClientIP != clientIP {
		// Only reachable from a pin that predates the flag: `/enable` refuses a pin that
		// differs from it. Kept rather than dropped, so removing the flag from the unit file
		// restores the operator's last pin instead of silently falling back to discovery —
		// it is re-validated at that point, by the branch below.
		slog.Warn("reconciler: pinned client IP is dormant, the -client-ip flag takes precedence", "pinned", state.ClientIP, "flag", clientIP)
	}
	if clientIP == "" && state.ClientIP != "" {
		// One value for both: a pin this host cannot use is not the pin in effect either, so it
		// is neither used nor reported nor written back.
		pinnedClientIP = restoreClientIPPin(state.ClientIP, manager.IsLocallyAssigned)
		effectiveClientIP = pinnedClientIP
	}

	ip, method, err := DiscoverClientIP(effectiveClientIP)
	if err != nil {
		return fmt.Errorf("client IP discovery failed: %w", err)
	}
	slog.Info("reconciler: discovered client IP", "ip", ip.String(), "method", method)

	if reconcilerPollInterval < 1 {
		return fmt.Errorf("reconciler poll interval must be >= 1 second, got %d", reconcilerPollInterval)
	}
	pollInterval := time.Duration(reconcilerPollInterval) * time.Second

	// Create latency manager before the netlink manager so it can be passed
	// as a LatencyProvider for status enrichment.
	var latencyManager *latency.LatencyManager
	if enableLatencyProbing {
		opts := []latency.Option{
			latency.WithFetcher(cachingFetcher),
			latency.WithProbeInterval(time.Duration(probeInterval) * time.Second),
			latency.WithCacheUpdateInterval(time.Duration(cacheUpdateInterval) * time.Second),
			latency.WithMetricsEnabled(enableLatencyMetrics),
			latency.WithProbeTunnelEndpoints(latencyProbeTunnelEndpoints),
		}
		if latencySingleSocket {
			opts = append(opts, latency.WithBatchProberFunc(latency.SingleSocketPing))
		}
		latencyManager = latency.NewLatencyManager(opts...)
	}

	fetchTimeout := time.Duration(reconcilerFetchTimeout) * time.Second
	nlmOpts := []manager.Option{
		manager.WithClientIP(ip),
		manager.WithFetcher(cachingFetcher),
		manager.WithPollInterval(pollInterval),
		manager.WithFetchTimeout(fetchTimeout),
		manager.WithEnabled(state.ReconcilerEnabled),
		manager.WithPinnedClientIP(pinnedClientIP),
		manager.WithPinnedOwner(state.Owner),
		manager.WithClientIPFlag(clientIP),
		manager.WithStateDir(stateDir),
		manager.WithNetwork(networkConfig.Moniker),
	}
	if latencyManager != nil {
		nlmOpts = append(nlmOpts, manager.WithLatencyProvider(latencyManager))
	}
	if lm != nil {
		nlmOpts = append(nlmOpts, manager.WithLivenessManager(lm))
	}
	nlm := manager.NewNetlinkManager(nlr, bgp, pim, heartbeat, register, nlmOpts...)

	errCh := make(chan error)

	// starting network manager will attempt to recover latest provisioned state
	slog.Info("network: starting network manager")
	go func() {
		err := nlm.Serve(ctx)
		errCh <- err
	}()

	go func() {
		err := nlm.StartReconciler(ctx)
		errCh <- err
	}()

	mux := http.NewServeMux()
	mux.HandleFunc("POST /provision", nlm.ServeProvision)
	mux.HandleFunc("POST /remove", nlm.ServeRemove)
	mux.HandleFunc("GET /status", nlm.ServeStatus)
	mux.HandleFunc("POST /enable", nlm.ServeEnable)
	mux.HandleFunc("POST /disable", nlm.ServeDisable)
	mux.HandleFunc("GET /v2/status", nlm.ServeV2Status)
	mux.HandleFunc("GET /routes", api.ServeRoutesHandler(nlr, lm, nlm, networkConfig))
	mux.HandleFunc("POST /resolve-route", api.ServeResolveRouteHandler(nlr, networkConfig))

	if latencyManager != nil {
		go func() {
			err := latencyManager.Start(ctx)
			errCh <- err
		}()
		mux.HandleFunc("GET /latency", latencyManager.ServeLatency)
		mux.HandleFunc("GET /v2/latency", latencyManager.ServeV2Latency)
	}

	// /config endpoint returns:
	// {
	//   "program_id": "<string>", // The program ID used by the client
	//   "rpc_url": "<string>"     // The RPC endpoint URL
	// }
	mux.HandleFunc("GET /config", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusOK)
		resp := map[string]string{
			"program_id": networkConfig.ServiceabilityProgramID.String(),
			"rpc_url":    networkConfig.LedgerPublicRPCURL,
		}
		if err := json.NewEncoder(w).Encode(resp); err != nil {
			http.Error(w, "failed to encode response", http.StatusInternalServerError)
		}
	})

	opts := []api.Option{
		api.WithBaseContext(ctx),
		api.WithHandler(mux),
	}
	if sockFile != "" {
		opts = append(opts, api.WithSockFile(sockFile))
	}

	api := api.NewApiServer(opts...)

	lis, err := net.Listen("unix", sockFile)
	if err != nil {
		return fmt.Errorf("error creating listener: %v", err)
	}
	defer unix.Unlink(sockFile) //nolint

	err = os.Chmod(sockFile, 0666)
	if err != nil {
		slog.Error("error setting socket file perms", "error", err)
	}

	slog.Info("http: starting api manager")
	go func() {
		err := api.Serve(lis)
		errCh <- err
	}()

	go updateInstalledRoutesGauge(ctx, nlr)

	// The liveness manager can be nil if the liveness subsystem is disabled.
	// TODO(snormore): The scenario where the liveness subsystem is completely disabled is
	// temporary for initial rollout testing.
	var lmErrCh <-chan error
	if lm != nil {
		lmErrCh = lm.Err()
	}

	select {
	case <-ctx.Done():
		slog.Info("teardown: cleaning up and closing")
		nlm.Close()
		api.Close()
		return nil
	case err := <-errCh:
		return err
	case err := <-lmErrCh:
		return err
	}
}

func updateInstalledRoutesGauge(ctx context.Context, nlr routing.Netlinker) {
	tick := func() {
		routes, err := nlr.RouteByProtocol(unix.RTPROT_BGP)
		if err != nil {
			slog.Error("runtime: error listing kernel bgp routes", "error", err)
			return
		}

		routesBySrcNextHop := make(map[string]map[string]int)
		for _, route := range routes {
			if route.Protocol != unix.RTPROT_BGP {
				continue
			}
			if route.Src == nil || route.NextHop == nil || route.Src.To4() == nil || route.NextHop.To4() == nil {
				continue
			}
			src := route.Src.To4().String()
			nextHop := route.NextHop.To4().String()
			if _, ok := routesBySrcNextHop[src]; !ok {
				routesBySrcNextHop[src] = make(map[string]int)
			}
			routesBySrcNextHop[src][nextHop]++
		}

		metricBGPRoutesInstalled.Reset()
		for src, nextHops := range routesBySrcNextHop {
			for nextHop, count := range nextHops {
				metricBGPRoutesInstalled.WithLabelValues(src, nextHop).Set(float64(count))
			}
		}
	}

	tick()
	ticker := time.NewTicker(updateInstalledRoutesGaugeInterval)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			tick()
		}
	}
}
