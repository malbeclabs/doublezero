package gnmitunnel

import (
	"context"
	"errors"
	"io"
	"log/slog"
	"net"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/openconfig/grpctunnel/tunnel"
	"github.com/stretchr/testify/require"
	"google.golang.org/grpc"
	"google.golang.org/grpc/codes"
	"google.golang.org/grpc/credentials/insecure"
	"google.golang.org/grpc/status"

	tpb "github.com/openconfig/grpctunnel/proto/tunnel"
)

func TestNewClient(t *testing.T) {
	t.Parallel()

	t.Run("valid config", func(t *testing.T) {
		client, err := NewClient(validConfig())
		require.NoError(t, err)
		require.NotNil(t, client)
	})

	t.Run("missing required fields", func(t *testing.T) {
		cfg := validConfig()
		cfg.TargetID = ""
		_, err := NewClient(cfg)
		require.ErrorContains(t, err, "target ID required")
	})
}

func TestClient_Run_Reconnects(t *testing.T) {
	t.Parallel()

	var attempts atomic.Int64
	cfg := validConfig()
	cfg.GRPCClientConnFactory = func(ctx context.Context, target string, opts ...grpc.DialOption) (*grpc.ClientConn, error) {
		attempts.Add(1)
		return nil, errors.New("connection refused")
	}
	cfg.InitialBackoff = time.Millisecond
	cfg.MaxBackoff = time.Millisecond

	client, err := NewClient(cfg)
	require.NoError(t, err)

	ctx, cancel := context.WithTimeout(context.Background(), 200*time.Millisecond)
	defer cancel()

	err = client.Run(ctx)
	require.NoError(t, err) // Returns nil on context cancellation
	require.GreaterOrEqual(t, attempts.Load(), int64(1), "should attempt at least one connection")
}

// The backoff adds up to 50% jitter, so a wait after a reset is at most
// 1.5 times InitialBackoff.
const maxFirstWait = 1500 * time.Millisecond

func TestClient_Run_ResetsBackoffAfterStableSession(t *testing.T) {
	t.Parallel()

	fake, addr := startFakeTunnelServer(t, 100*time.Millisecond)
	cfg := tunnelConfig(addr)
	cfg.InitialBackoff = time.Second
	cfg.MaxBackoff = time.Minute

	client, err := NewClient(cfg)
	require.NoError(t, err)
	client.stableSession = 20 * time.Millisecond

	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	rec := &waitRecorder{max: 6, cancel: cancel}
	client.after = rec.after

	require.NoError(t, client.Run(ctx))

	waits := rec.recorded()
	require.Len(t, waits, 6)
	require.GreaterOrEqual(t, fake.registrations.Load(), int64(6))
	for i, w := range waits {
		require.LessOrEqualf(t, w, maxFirstWait, "wait %d after a stable session", i)
	}
}

func TestClient_Run_KeepsBackingOffWhenSessionsEndAtOnce(t *testing.T) {
	t.Parallel()

	fake, addr := startFakeTunnelServer(t, 0)
	cfg := tunnelConfig(addr)
	cfg.InitialBackoff = time.Second
	cfg.MaxBackoff = time.Minute

	client, err := NewClient(cfg)
	require.NoError(t, err)

	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	rec := &waitRecorder{max: 5, cancel: cancel}
	client.after = rec.after

	require.NoError(t, client.Run(ctx))

	waits := rec.recorded()
	require.Len(t, waits, 5)
	require.GreaterOrEqual(t, fake.registrations.Load(), int64(5))
	// Without a reset, the fifth wait is at least 0.5 * 1.5^4 = 2.53 times InitialBackoff.
	require.Greater(t, waits[4], maxFirstWait)
}

func TestClient_Run_GivesUpOnStuckDial(t *testing.T) {
	t.Parallel()

	var attempts atomic.Int64
	cfg := validConfig()
	cfg.RegisterTimeout = 50 * time.Millisecond
	cfg.GRPCClientConnFactory = func(ctx context.Context, _ string, _ ...grpc.DialOption) (*grpc.ClientConn, error) {
		attempts.Add(1)
		// Block like a dial that waits for a connection that never gets ready.
		<-ctx.Done()
		return nil, ctx.Err()
	}

	client, err := NewClient(cfg)
	require.NoError(t, err)

	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	rec := &waitRecorder{max: 3, cancel: cancel}
	client.after = rec.after

	require.NoError(t, client.Run(ctx))

	require.Len(t, rec.recorded(), 3)
	require.Equal(t, int64(3), attempts.Load())
}

func TestClient_Run_GivesUpOnSilentServer(t *testing.T) {
	t.Parallel()

	// The listener accepts TCP connections and never sends a byte.
	lis, err := net.Listen("tcp", "127.0.0.1:0")
	require.NoError(t, err)
	var (
		mu    sync.Mutex
		conns []net.Conn
	)
	t.Cleanup(func() {
		lis.Close()
		mu.Lock()
		defer mu.Unlock()
		for _, c := range conns {
			c.Close()
		}
	})
	go func() {
		for {
			c, err := lis.Accept()
			if err != nil {
				return
			}
			mu.Lock()
			conns = append(conns, c)
			mu.Unlock()
		}
	}()

	cfg := tunnelConfig(lis.Addr().String())
	cfg.RegisterTimeout = 100 * time.Millisecond

	client, err := NewClient(cfg)
	require.NoError(t, err)

	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	rec := &waitRecorder{max: 3, cancel: cancel}
	client.after = rec.after

	require.NoError(t, client.Run(ctx))

	// Without the register timeout, gRPC waits 20s for the server before
	// the first attempt fails.
	require.Len(t, rec.recorded(), 3)
}

func TestClient_HandleSession(t *testing.T) {
	t.Parallel()

	// Start a local echo server
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	require.NoError(t, err)
	defer listener.Close()

	go func() {
		conn, err := listener.Accept()
		if err != nil {
			return
		}
		defer conn.Close()
		buf := make([]byte, 1024)
		n, _ := conn.Read(buf)
		if n > 0 {
			_, _ = conn.Write(buf[:n])
		}
	}()

	cfg := validConfig()
	cfg.LocalDialAddr = listener.Addr().String()
	cfg.LocalDialer = func(ctx context.Context, network, address string) (net.Conn, error) {
		return (&net.Dialer{}).DialContext(ctx, network, address)
	}

	client, err := NewClient(cfg)
	require.NoError(t, err)

	// Simulate tunnel connection
	tunnelConn, localConn := net.Pipe()
	defer tunnelConn.Close()
	defer localConn.Close()

	done := make(chan error, 1)
	go func() {
		done <- client.handleSession(
			context.Background(),
			tunnel.Target{ID: cfg.TargetID, Type: string(cfg.TargetType)},
			localConn,
		)
	}()

	// Send and receive through tunnel
	_, err = tunnelConn.Write([]byte("ping"))
	require.NoError(t, err)
	buf := make([]byte, 4)
	_, err = io.ReadFull(tunnelConn, buf)
	require.NoError(t, err)
	require.Equal(t, "ping", string(buf))

	tunnelConn.Close()
	_ = <-done
}

func TestClient_HandleSession_NetworkDetection(t *testing.T) {
	t.Parallel()

	tests := []struct {
		addr    string
		network string
	}{
		{"/var/run/gnmi.sock", "unix"},
		{"127.0.0.1:6030", "tcp"},
	}

	for _, tt := range tests {
		var gotNetwork string
		cfg := validConfig()
		cfg.LocalDialAddr = tt.addr
		cfg.LocalDialer = func(ctx context.Context, network, address string) (net.Conn, error) {
			gotNetwork = network
			return nil, errors.New("expected")
		}

		client, _ := NewClient(cfg)
		_ = client.handleSession(context.Background(), tunnel.Target{ID: cfg.TargetID, Type: string(cfg.TargetType)}, &nopRWC{})
		require.Equal(t, tt.network, gotNetwork)
	}
}

func TestGrpcTarget(t *testing.T) {
	t.Parallel()
	tests := []struct {
		in, want string
	}{
		{"192.168.1.1:443", "192.168.1.1:443"},               // IP literal
		{"[::1]:443", "[::1]:443"},                           // IPv6 literal
		{"dns:///example.com:443", "dns:///example.com:443"}, // already has scheme
		{"passthrough://bufnet", "passthrough://bufnet"},     // passthrough scheme
		{"example.com:443", "dns:///example.com:443"},        // hostname needs prefix
	}
	for _, tt := range tests {
		require.Equal(t, tt.want, grpcTarget(tt.in))
	}
}

func TestDefaultGRPCClientConnFactory_IPv4Resolution(t *testing.T) {
	t.Parallel()

	t.Run("resolves localhost to ipv4", func(t *testing.T) {
		cfg := &Config{
			Logger:           slog.New(slog.NewTextHandler(io.Discard, nil)),
			TargetID:         "test",
			TargetType:       TargetTypeGNMIGNOI,
			LocalDialAddr:    "/tmp/test.sock",
			TunnelServerAddr: "localhost:443",
			LocalDialer: func(ctx context.Context, network, address string) (net.Conn, error) {
				return nil, errors.New("mock")
			},
			// Don't set GRPCClientConnFactory - use the default
		}
		cfg.setDefaults()

		// The default factory should resolve and return a connection (or fail at dial, not resolution)
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()

		conn, err := cfg.GRPCClientConnFactory(ctx, "localhost:443", grpc.WithTransportCredentials(insecure.NewCredentials()))
		// Should succeed in creating the client (grpc.NewClient is lazy)
		require.NoError(t, err)
		require.NotNil(t, conn)
		conn.Close()
	})

	t.Run("error on invalid target format", func(t *testing.T) {
		cfg := &Config{
			Logger:           slog.New(slog.NewTextHandler(io.Discard, nil)),
			TargetID:         "test",
			TargetType:       TargetTypeGNMIGNOI,
			LocalDialAddr:    "/tmp/test.sock",
			TunnelServerAddr: "localhost:443",
			LocalDialer: func(ctx context.Context, network, address string) (net.Conn, error) {
				return nil, errors.New("mock")
			},
		}
		cfg.setDefaults()

		ctx := context.Background()
		_, err := cfg.GRPCClientConnFactory(ctx, "no-port-here", grpc.WithTransportCredentials(insecure.NewCredentials()))
		require.Error(t, err)
		require.Contains(t, err.Error(), "missing port")
	})

	t.Run("error on unresolvable hostname", func(t *testing.T) {
		cfg := &Config{
			Logger:           slog.New(slog.NewTextHandler(io.Discard, nil)),
			TargetID:         "test",
			TargetType:       TargetTypeGNMIGNOI,
			LocalDialAddr:    "/tmp/test.sock",
			TunnelServerAddr: "localhost:443",
			LocalDialer: func(ctx context.Context, network, address string) (net.Conn, error) {
				return nil, errors.New("mock")
			},
		}
		cfg.setDefaults()

		ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
		defer cancel()

		_, err := cfg.GRPCClientConnFactory(ctx, "nonexistent.invalid.domain.test:443", grpc.WithTransportCredentials(insecure.NewCredentials()))
		require.Error(t, err)
		require.Contains(t, err.Error(), "no ipv4")
	})
}

func validConfig() *Config {
	return &Config{
		Logger:           slog.New(slog.NewTextHandler(io.Discard, nil)),
		TargetID:         "test-device",
		TargetType:       TargetTypeGNMIGNOI,
		LocalDialAddr:    "/var/run/gnmiServer.sock",
		TunnelServerAddr: "localhost:10000",
		LocalDialer: func(ctx context.Context, network, address string) (net.Conn, error) {
			return nil, errors.New("mock")
		},
		GRPCClientConnFactory: func(ctx context.Context, target string, opts ...grpc.DialOption) (*grpc.ClientConn, error) {
			return nil, errors.New("mock")
		},
	}
}

// waitRecorder replaces Client.after. It records each backoff wait, fires at
// once, and cancels the run at the max wait.
type waitRecorder struct {
	mu     sync.Mutex
	waits  []time.Duration
	max    int
	cancel context.CancelFunc
}

func (r *waitRecorder) after(d time.Duration) <-chan time.Time {
	r.mu.Lock()
	r.waits = append(r.waits, d)
	if len(r.waits) >= r.max {
		r.cancel()
	}
	r.mu.Unlock()

	ch := make(chan time.Time, 1)
	ch <- time.Now()
	return ch
}

func (r *waitRecorder) recorded() []time.Duration {
	r.mu.Lock()
	defer r.mu.Unlock()
	return append([]time.Duration(nil), r.waits...)
}

// fakeTunnelServer accepts the target, keeps the session for hold, and then
// closes it with an error, as the server-side session reset does.
type fakeTunnelServer struct {
	tpb.UnimplementedTunnelServer
	hold          time.Duration
	registrations atomic.Int64
}

func (s *fakeTunnelServer) Register(stream tpb.Tunnel_RegisterServer) error {
	op, err := stream.Recv()
	if err != nil {
		return err
	}
	target := op.GetTarget()
	if err := stream.Send(&tpb.RegisterOp{Registration: &tpb.RegisterOp_Target{Target: &tpb.Target{
		Target:     target.GetTarget(),
		TargetType: target.GetTargetType(),
		Accept:     true,
	}}}); err != nil {
		return err
	}
	s.registrations.Add(1)

	select {
	case <-time.After(s.hold):
	case <-stream.Context().Done():
	}
	return status.Error(codes.Internal, "session reset")
}

func startFakeTunnelServer(t *testing.T, hold time.Duration) (*fakeTunnelServer, string) {
	t.Helper()

	lis, err := net.Listen("tcp", "127.0.0.1:0")
	require.NoError(t, err)
	srv := grpc.NewServer()
	fake := &fakeTunnelServer{hold: hold}
	tpb.RegisterTunnelServer(srv, fake)
	go func() { _ = srv.Serve(lis) }()
	t.Cleanup(srv.Stop)
	return fake, lis.Addr().String()
}

// tunnelConfig returns a config that dials addr without TLS.
func tunnelConfig(addr string) *Config {
	cfg := validConfig()
	cfg.TLS = &TLSConfig{Enabled: false}
	cfg.GRPCClientConnFactory = func(_ context.Context, _ string, opts ...grpc.DialOption) (*grpc.ClientConn, error) {
		return grpc.NewClient(addr, opts...)
	}
	return cfg
}

type nopRWC struct{}

func (nopRWC) Read(p []byte) (int, error)  { return 0, io.EOF }
func (nopRWC) Write(p []byte) (int, error) { return len(p), nil }
func (nopRWC) Close() error                { return nil }
