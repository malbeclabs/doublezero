package devnet

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"maps"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/joho/godotenv"
	"github.com/malbeclabs/doublezero/e2e/internal/docker"
	"github.com/malbeclabs/doublezero/e2e/internal/gomod"
	"github.com/malbeclabs/doublezero/e2e/internal/poll"
	"github.com/malbeclabs/doublezero/e2e/internal/solana"
	dockercontainer "github.com/moby/moby/api/types/container"
	dockernetwork "github.com/moby/moby/api/types/network"
	dockervolume "github.com/moby/moby/api/types/volume"
	"github.com/moby/moby/client"
)

const (
	defaultContainerNanoCPUs = 1_000_000_000      // 1 core
	defaultContainerMemory   = 1024 * 1024 * 1024 // 1GB

	LabelsKeyDomain          = "dz.malbeclabs.com"
	LabelsKeyType            = "type"
	LabelsKeyTypeValueDevnet = "devnet"
	LabelsKeyDeployID        = "deploy-id"
	LabelsFilterTypeDevnet   = LabelsKeyDomain + "/" + LabelsKeyType + "=" + LabelsKeyTypeValueDevnet

	containerDoublezeroKeypairPath = "/root/.config/doublezero/id.json"
	containerSolanaKeypairPath     = "/root/.config/solana/id.json"
	containerIPVerifierKeypairPath = "/etc/doublezero/ip-verifier.json"

	// defaultNetworkBaseCIDR is the address range the devnet's default network is allocated from.
	// It is kept separate from the CYOA network range (9.128.0.0/9) so tests that detect interfaces
	// by IP range do not confuse the two.
	defaultNetworkBaseCIDR = "10.0.0.0/8"
	// defaultNetworkSubnetMask is the prefix length for each default network subnet (a /24).
	defaultNetworkSubnetMask = 24

	// linkNetworkBaseCIDR is the address range the devnet's inter-device link (misc) networks are
	// allocated from. It must stay disjoint from every other range in play so a link subnet can
	// never silently overlap a routed prefix:
	//   - the CYOA range (9.128.0.0/9), including the onchain dz_prefixes, which are derived from
	//     CYOA public IPs in 9.x and so fall inside it; these prefixes are invisible to the
	//     docker-network scan, so only range separation keeps a link subnet off them;
	//   - the default network range (10.0.0.0/8);
	//   - the device tunnel net (defaultDeviceTunnelNet, 172.16.0.0/16).
	// TestNetworkRangesAreDisjoint enforces this invariant against the constants below.
	linkNetworkBaseCIDR = "11.0.0.0/8"
	// linkNetworkSubnetMask is the prefix length for each link network subnet (a /24).
	linkNetworkSubnetMask = 24

	// defaultDeviceTunnelNet is the onchain device-tunnel block used when DevnetSpec.DeviceTunnelNet
	// is left unset. It is one of the ranges the CYOA/default/link allocators must avoid; see
	// TestNetworkRangesAreDisjoint.
	defaultDeviceTunnelNet = "172.16.0.0/16"
)

var (
	ErrDevicePubkeyNotFoundOnchain = errors.New("device pubkey not found onchain")
	ErrDeviceNotFoundOnchain       = errors.New("device not found onchain")
)

type DevnetSpec struct {
	DeployID  string
	DeployDir string

	// ExtraLabels are used to identify the resources created by the devnet.
	// These are added to the resources created by the devnet, in addition to default labels based
	// on the deployID.
	ExtraLabels map[string]string

	CYOANetwork CYOANetworkSpec

	// Override the default device tunnel network onchain.
	DeviceTunnelNet              string
	Ledger                       LedgerSpec
	Manager                      ManagerSpec
	Funder                       FunderSpec
	Controller                   ControllerSpec
	DeviceHealthOracle           DeviceHealthOracleSpec
	InfluxDB                     InfluxDBSpec
	Prometheus                   PrometheusSpec
	Sentinel                     SentinelSpec
	IPVerifier                   IPVerifierSpec
	ValidatorMetadataServiceMock ValidatorMetadataServiceMockSpec
	Devices                      map[string]DeviceSpec
	Clients                      map[string]ClientSpec

	// SkipProgramDeploy skips deploying programs and initializing the smart contract.
	// Use this when the ledger already has cloned program state from a remote cluster.
	SkipProgramDeploy bool
}

type Devnet struct {
	Spec DevnetSpec

	log                     *slog.Logger
	workspaceDir            string
	subnetAllocator         *docker.SubnetAllocator
	defaultNetworkAllocator *docker.SubnetAllocator
	linkNetworkAllocator    *docker.SubnetAllocator
	dockerClient            *client.Client
	labels                  map[string]string
	mu                      sync.RWMutex
	onchainWriteMutex       sync.Mutex

	ExternalHost string

	DefaultNetwork *DefaultNetwork
	CYOANetwork    *CYOANetwork

	Ledger                       *Ledger
	Manager                      *Manager
	Funder                       *Funder
	Controller                   *Controller
	DeviceHealthOracle           *DeviceHealthOracle
	InfluxDB                     *InfluxDB
	Prometheus                   *Prometheus
	Sentinel                     *Sentinel
	IPVerifier                   *IPVerifier
	ValidatorMetadataServiceMock *ValidatorMetadataServiceMock
	Devices                      map[string]*Device
	Clients                      map[string]*Client
}

func (s *DevnetSpec) Validate() error {
	if s.DeployID == "" {
		return fmt.Errorf("deployID is required")
	}

	// Validate the deploy directory.
	if s.DeployDir == "" {
		return fmt.Errorf("deployDir is required")
	}
	if !filepath.IsAbs(s.DeployDir) {
		return fmt.Errorf("deploy directory should be an absolute path: %s", s.DeployDir)
	}

	// Validate components.
	if err := s.CYOANetwork.Validate(); err != nil {
		return fmt.Errorf("cyoa-network: %w", err)
	}

	if err := s.Ledger.Validate(); err != nil {
		return fmt.Errorf("ledger: %w", err)
	}

	if err := s.Manager.Validate(); err != nil {
		return fmt.Errorf("manager: %w", err)
	}

	if err := s.Funder.Validate(); err != nil {
		return fmt.Errorf("funder: %w", err)
	}

	if err := s.Controller.Validate(s.CYOANetwork); err != nil {
		return fmt.Errorf("controller: %w", err)
	}

	if err := s.DeviceHealthOracle.Validate(); err != nil {
		return fmt.Errorf("device-health-oracle: %w", err)
	}

	if err := s.InfluxDB.Validate(); err != nil {
		return fmt.Errorf("influxdb: %w", err)
	}

	if err := s.Prometheus.Validate(); err != nil {
		return fmt.Errorf("prometheus: %w", err)
	}

	if err := s.IPVerifier.Validate(s.CYOANetwork); err != nil {
		return fmt.Errorf("ip-verifier: %w", err)
	}

	if s.Devices == nil {
		s.Devices = make(map[string]DeviceSpec)
	}
	for _, device := range s.Devices {
		if err := device.Validate(s.CYOANetwork); err != nil {
			return fmt.Errorf("device: %w", err)
		}
	}

	if s.Clients == nil {
		s.Clients = make(map[string]ClientSpec)
	}
	for _, client := range s.Clients {
		if err := client.Validate(s.CYOANetwork); err != nil {
			return fmt.Errorf("client: %w", err)
		}
	}

	if s.DeviceTunnelNet == "" {
		s.DeviceTunnelNet = defaultDeviceTunnelNet
	}
	return nil
}

func New(spec DevnetSpec, log *slog.Logger, dockerClient *client.Client, subnetAllocator *docker.SubnetAllocator) (*Devnet, error) {
	log = log.With("deployID", spec.DeployID)

	// Find the workspace directory.
	workspaceDir, err := WorkspaceDir()
	if err != nil {
		return nil, fmt.Errorf("failed to find go.mod: %w", err)
	}

	// Check that the deploy directory is configured and exists before we start creating resources.
	if spec.DeployDir == "" {
		return nil, fmt.Errorf("deploy directory is required")
	}
	if !filepath.IsAbs(spec.DeployDir) {
		return nil, fmt.Errorf("deploy directory should be an absolute path: %s", spec.DeployDir)
	}

	// Load environment variables file with docker images repos/names.
	if err := LoadContainerImagesEnvFile(log, workspaceDir); err != nil {
		return nil, fmt.Errorf("failed to load env file: %w", err)
	}

	// If the manager keypair path is not provided, generate a new keypair or use an existing one
	// in the deploy directory if it exists.
	if spec.Manager.ManagerKeypairPath == "" {
		managerKeypairPath := filepath.Join(spec.DeployDir, "manager-keypair.json")
		generated, err := generateKeypairIfNotExists(managerKeypairPath)
		if err != nil {
			return nil, fmt.Errorf("failed to generate manager keypair: %w", err)
		}
		spec.Manager.ManagerKeypairPath = managerKeypairPath
		if generated {
			log.Debug("--> Generated manager keypair", "path", managerKeypairPath)
		} else {
			log.Debug("--> Using existing manager keypair", "path", managerKeypairPath)
		}
	}

	// If the funder keypair path is not provided, use the manager keypair path.
	if spec.Funder.KeypairPath == "" {
		spec.Funder.KeypairPath = spec.Manager.ManagerKeypairPath
	}

	// If the serviceability program keypair path is not provided, generate a new keypair or use an
	// existing one in the deploy directory if it exists.
	if spec.Manager.ServiceabilityProgramKeypairPath == "" {
		serviceabilityProgramKeypairPath := filepath.Join(spec.DeployDir, "serviceability-program-keypair.json")
		generated, err := generateKeypairIfNotExists(serviceabilityProgramKeypairPath)
		if err != nil {
			return nil, fmt.Errorf("failed to generate serviceability program keypair: %w", err)
		}
		spec.Manager.ServiceabilityProgramKeypairPath = serviceabilityProgramKeypairPath
		if generated {
			log.Debug("--> Generated serviceability program keypair", "path", serviceabilityProgramKeypairPath)
		} else {
			log.Debug("--> Using existing serviceability program keypair", "path", serviceabilityProgramKeypairPath)
		}
	}

	// If the telemetry program keypair path is not provided, generate a new keypair or use an
	// existing one in the deploy directory if it exists.
	if spec.Manager.TelemetryProgramKeypairPath == "" {
		telemetryProgramKeypairPath := filepath.Join(spec.DeployDir, "telemetry-program-keypair.json")
		generated, err := generateKeypairIfNotExists(telemetryProgramKeypairPath)
		if err != nil {
			return nil, fmt.Errorf("failed to generate telemetry program keypair: %w", err)
		}
		spec.Manager.TelemetryProgramKeypairPath = telemetryProgramKeypairPath
		if generated {
			log.Debug("--> Generated telemetry program keypair", "path", telemetryProgramKeypairPath)
		} else {
			log.Debug("--> Using existing telemetry program keypair", "path", telemetryProgramKeypairPath)
		}
	}

	// If the geolocation program keypair path is not provided, generate a new keypair or use an
	// existing one in the deploy directory if it exists.
	if spec.Manager.GeolocationProgramKeypairPath == "" {
		geolocationProgramKeypairPath := filepath.Join(spec.DeployDir, "geolocation-program-keypair.json")
		generated, err := generateKeypairIfNotExists(geolocationProgramKeypairPath)
		if err != nil {
			return nil, fmt.Errorf("failed to generate geolocation program keypair: %w", err)
		}
		spec.Manager.GeolocationProgramKeypairPath = geolocationProgramKeypairPath
		if generated {
			log.Debug("--> Generated geolocation program keypair", "path", geolocationProgramKeypairPath)
		} else {
			log.Debug("--> Using existing geolocation program keypair", "path", geolocationProgramKeypairPath)
		}
	}

	// A cloned-state devnet cannot provision its own verifier authority: its GlobalState came from
	// a remote cluster and the local manager cannot write to it, so a generated key would never be
	// the one the program trusts and the container would exit at startup. Default the verifier off
	// there. A stack that does have a verifier the cloned state already trusts names its keypair
	// explicitly, which opts back in.
	if spec.SkipProgramDeploy && spec.IPVerifier.KeypairPath == "" {
		spec.IPVerifier.Disabled = true
	}

	// If the ip-verifier keypair path is not provided, generate a new keypair or use an existing
	// one in the deploy directory if it exists. Devnet-only: it is written to the deploy
	// directory rather than checked in, and its pubkey is what the local GlobalState names as the
	// verifier authority.
	if !spec.IPVerifier.Disabled && spec.IPVerifier.KeypairPath == "" {
		ipVerifierKeypairPath := filepath.Join(spec.DeployDir, "ip-verifier-keypair.json")
		generated, err := generateKeypairIfNotExists(ipVerifierKeypairPath)
		if err != nil {
			return nil, fmt.Errorf("failed to generate ip-verifier keypair: %w", err)
		}
		spec.IPVerifier.KeypairPath = ipVerifierKeypairPath
		if generated {
			log.Debug("--> Generated ip-verifier keypair", "path", ipVerifierKeypairPath)
		} else {
			log.Debug("--> Using existing ip-verifier keypair", "path", ipVerifierKeypairPath)
		}
	}

	// Validate the spec.
	if err := spec.Validate(); err != nil {
		return nil, fmt.Errorf("failed to validate spec: %w", err)
	}

	// Build the resource labels used to identify resources.
	labels := make(map[string]string)
	maps.Copy(labels, spec.ExtraLabels)
	labels[LabelsKeyDomain] = "true"
	labels[LabelsKeyDomain+"/"+LabelsKeyType] = LabelsKeyTypeValueDevnet
	labels[LabelsKeyDomain+"/"+LabelsKeyDeployID] = spec.DeployID

	// Create deploy directory if it doesn't exist.
	if err := os.MkdirAll(spec.DeployDir, 0755); err != nil {
		return nil, fmt.Errorf("failed to create deploy directory: %w", err)
	}

	dn := &Devnet{
		log:             log,
		workspaceDir:    workspaceDir,
		dockerClient:    dockerClient,
		subnetAllocator: subnetAllocator,
		// The default and link networks use dedicated allocators over ranges disjoint from the CYOA
		// network (9.128.0.0/9) and each other, so collision-safe allocation (which skips subnets
		// already in use by docker networks) never hands out a CIDR that overlaps another network's
		// range or an onchain prefix.
		defaultNetworkAllocator: docker.NewSubnetAllocator(defaultNetworkBaseCIDR, defaultNetworkSubnetMask, dockerClient),
		linkNetworkAllocator:    docker.NewSubnetAllocator(linkNetworkBaseCIDR, linkNetworkSubnetMask, dockerClient),
		labels:                  labels,

		Spec: spec,
	}

	// NOTE: The devnet and log fields need to be set before calling Start on the sub-components,
	// which will then fill in the rest of the fields.
	dn.DefaultNetwork = &DefaultNetwork{
		dn:  dn,
		log: log.With("component", "default-network"),
	}
	dn.CYOANetwork = &CYOANetwork{
		dn:  dn,
		log: log.With("component", "cyoa-network"),
	}
	dn.Ledger = &Ledger{
		dn:  dn,
		log: log.With("component", "ledger"),
	}
	dn.Manager = &Manager{
		dn:  dn,
		log: log.With("component", "manager"),
	}
	dn.Funder = &Funder{
		dn:  dn,
		log: log.With("component", "funder"),
	}
	dn.Controller = &Controller{
		dn:  dn,
		log: log.With("component", "controller"),
	}
	if spec.DeviceHealthOracle.Enabled {
		dn.DeviceHealthOracle = &DeviceHealthOracle{
			dn:  dn,
			log: log.With("component", "device-health-oracle"),
		}
	}
	if spec.InfluxDB.Enabled {
		dn.InfluxDB = &InfluxDB{
			dn:  dn,
			log: log.With("component", "influxdb"),
		}
	}
	if spec.Prometheus.Enabled {
		dn.Prometheus = &Prometheus{
			dn:  dn,
			log: log.With("component", "prometheus"),
		}
	}
	dn.Sentinel = &Sentinel{
		dn:  dn,
		log: log.With("component", "sentinel"),
	}
	if !spec.IPVerifier.Disabled {
		dn.IPVerifier = &IPVerifier{
			dn:  dn,
			log: log.With("component", "ip-verifier"),
		}
	}
	dn.ValidatorMetadataServiceMock = &ValidatorMetadataServiceMock{
		dn:  dn,
		log: log.With("component", "validator-metadata-service-mock"),
	}
	dn.Devices = make(map[string]*Device)
	dn.Clients = make(map[string]*Client)

	// Set the external host.
	localhost := os.Getenv("DIND_LOCALHOST")
	if localhost == "" {
		localhost = "localhost"
	}
	dn.ExternalHost = localhost

	return dn, nil
}

func WorkspaceDir() (string, error) {
	return gomod.FindGoModDir(".", "github.com/malbeclabs/doublezero")
}

func LoadContainerImagesEnvFile(log *slog.Logger, workspaceDir string) error {
	envFilePath := filepath.Join(workspaceDir, dockerfilesEnvFilePathRelativeToWorkspace)
	if _, err := os.Stat(envFilePath); os.IsNotExist(err) {
		return fmt.Errorf("env file not found: %w", err)
	}
	if err := godotenv.Load(envFilePath); err != nil {
		return fmt.Errorf("failed to load env file: %w", err)
	}
	return nil
}

// Labels returns a copy of the labels that Destroy uses to find the devnet's resources.
func (d *Devnet) Labels() map[string]string {
	return maps.Clone(d.labels)
}

func (d *Devnet) Close() {}

type BuildConfig struct {
	Verbose bool
}

func (d *Devnet) Start(ctx context.Context, buildConfig *BuildConfig) error {
	if buildConfig != nil {
		if err := BuildContainerImages(ctx, d.log, d.workspaceDir, buildConfig.Verbose); err != nil {
			return fmt.Errorf("failed to build docker images: %w", err)
		}
	}

	d.mu.Lock()
	defer d.mu.Unlock()

	d.log.Info("==> Starting devnet")
	start := time.Now()

	// Create the default network if it doesn't exist.
	if _, err := d.DefaultNetwork.CreateIfNotExists(ctx); err != nil {
		return fmt.Errorf("failed to create default network: %w", err)
	}

	// Start the ledger.
	if _, err := d.Ledger.StartIfNotRunning(ctx); err != nil {
		return fmt.Errorf("failed to start ledger: %w", err)
	}

	// Start the manager.
	if _, err := d.Manager.StartIfNotRunning(ctx); err != nil {
		return fmt.Errorf("failed to start manager: %w", err)
	}

	// Start the funder if it's not already running.
	if _, err := d.Funder.StartIfNotRunning(ctx); err != nil {
		return fmt.Errorf("failed to start funder: %w", err)
	}

	if !d.Spec.SkipProgramDeploy {
		var wg sync.WaitGroup
		errChan := make(chan error, 3)

		wg.Add(3)
		go func() {
			defer wg.Done()

			// Deploy the serviceability program if it's not already deployed.
			if _, err := d.DeployServiceabilityProgramIfNotDeployed(ctx); err != nil {
				errChan <- fmt.Errorf("failed to deploy serviceability program: %w", err)
			}

			// Initialize the smart contract.
			if _, err := d.InitSmartContractIfNotInitialized(ctx); err != nil {
				errChan <- fmt.Errorf("failed to initialize smart contract: %w", err)
			}
		}()

		go func() {
			defer wg.Done()

			// Deploy the telemetry program if it's not already deployed.
			if _, err := d.DeployTelemetryProgramIfNotDeployed(ctx); err != nil {
				errChan <- fmt.Errorf("failed to deploy telemetry program: %w", err)
			}
		}()

		go func() {
			defer wg.Done()

			// Deploy the geolocation program if it's not already deployed.
			if _, err := d.DeployGeolocationProgramIfNotDeployed(ctx); err != nil {
				errChan <- fmt.Errorf("failed to deploy geolocation program: %w", err)
			}
		}()

		wg.Wait()
		close(errChan)
		for err := range errChan {
			if err != nil {
				return fmt.Errorf("failed to deploy programs: %w", err)
			}
		}

		// Initialize geolocation program config after serviceability init
		// (geolocation operations require the foundation allowlist from serviceability).
		if _, err := d.InitGeolocationProgramConfigIfNotInitialized(ctx); err != nil {
			return fmt.Errorf("failed to initialize geolocation program config: %w", err)
		}
	}

	// Start the influxdb if it's not already running.
	if d.InfluxDB != nil {
		if _, err := d.InfluxDB.StartIfNotRunning(ctx); err != nil {
			return fmt.Errorf("failed to start influxdb: %w", err)
		}
	}

	// Start the prometheus if it's not already running.
	if d.Prometheus != nil {
		if _, err := d.Prometheus.StartIfNotRunning(ctx); err != nil {
			return fmt.Errorf("failed to start prometheus: %w", err)
		}
	}

	// Set the onchain allocation feature flag.
	if err := d.SetOnchainAllocationFeatureFlag(ctx); err != nil {
		return fmt.Errorf("failed to set onchain allocation feature flag: %w", err)
	}

	// Start the controller if it's not already running.
	if _, err := d.Controller.StartIfNotRunning(ctx); err != nil {
		return fmt.Errorf("failed to start controller: %w", err)
	}

	// Start the device-health-oracle if it's not already running.
	if d.DeviceHealthOracle != nil {
		if _, err := d.DeviceHealthOracle.StartIfNotRunning(ctx); err != nil {
			return fmt.Errorf("failed to start device-health-oracle: %w", err)
		}
	}

	// Create the CYOA network if it doesn't exist.
	if _, err := d.CYOANetwork.CreateIfNotExists(ctx); err != nil {
		return fmt.Errorf("failed to create CYOA network: %w", err)
	}

	// Start the ip-verifier if it's not already running. It comes after the CYOA network, which
	// it attaches to so that a client's proof request is observed arriving from the same address
	// the client binds its tunnel to. Its authority has to be onchain before it starts: the
	// service reads GlobalState at startup and exits if the authority is not its own key.
	if d.IPVerifier != nil {
		if err := d.IPVerifier.Prepare(); err != nil {
			return fmt.Errorf("failed to prepare ip-verifier: %w", err)
		}
		// Skipped for a stack running cloned state: its GlobalState came from a remote cluster
		// and the local manager is not its authority, so the write would fail. Reaching here with
		// SkipProgramDeploy means the caller named a keypair explicitly — a verifier the cloned
		// state already trusts — so the authority is already correct and needs no write.
		if !d.Spec.SkipProgramDeploy {
			if err := d.SetIPVerifierAuthority(ctx, d.IPVerifier.Pubkey); err != nil {
				return fmt.Errorf("failed to set ip-verifier authority: %w", err)
			}
		}
		if _, err := d.IPVerifier.StartIfNotRunning(ctx); err != nil {
			return fmt.Errorf("failed to start ip-verifier: %w", err)
		}
	}

	// We don't support starting with devices yet.
	// The AddDevice method can be used to add devices after the devnet is started.
	if len(d.Spec.Devices) > 0 {
		return fmt.Errorf("starting with devices is not supported yet")
	}

	// We don't support starting with clients yet.
	// The AddClient method can be used to add clients after the devnet is started.
	if len(d.Spec.Clients) > 0 {
		return fmt.Errorf("starting with clients is not supported yet")
	}

	d.log.Info("--> Devnet running", "duration", time.Since(start))
	return nil
}

// StartValidatorMetadataServiceMock starts the validator metadata service mock container.
func (d *Devnet) StartValidatorMetadataServiceMock(ctx context.Context) error {
	if err := d.Spec.ValidatorMetadataServiceMock.Validate(); err != nil {
		return fmt.Errorf("invalid validator metadata service mock spec: %w", err)
	}
	return d.ValidatorMetadataServiceMock.Start(ctx)
}

// StartSentinel starts the sentinel container.
func (d *Devnet) StartSentinel(ctx context.Context) error {
	if err := d.Spec.Sentinel.Validate(); err != nil {
		return fmt.Errorf("invalid sentinel spec: %w", err)
	}
	return d.Sentinel.Start(ctx)
}

func (d *Devnet) AddDevice(ctx context.Context, spec DeviceSpec) (*Device, error) {
	// If the telemetry keypair path is not provided, generate a new keypair or use an existing one
	// in the deploy directory if it exists.
	if spec.Telemetry.KeypairPath == "" {
		telemetryKeypairPath := filepath.Join(d.Spec.DeployDir, "device-"+spec.Code+"-telemetry-keypair.json")
		generated, err := generateKeypairIfNotExists(telemetryKeypairPath)
		if err != nil {
			return nil, fmt.Errorf("failed to generate telemetry keypair: %w", err)
		}
		spec.Telemetry.KeypairPath = telemetryKeypairPath
		if generated {
			d.log.Debug("--> Generated telemetry keypair", "path", telemetryKeypairPath)
		} else {
			d.log.Debug("--> Using existing telemetry keypair", "path", telemetryKeypairPath)
		}
	}

	if err := spec.Validate(d.Spec.CYOANetwork); err != nil {
		return nil, fmt.Errorf("failed to validate device spec: %w", err)
	}

	// We want to be able to add/start devices in parallel, so we need to use a closure to
	// to avoid locking the devnet mutex for the entire duration of the AddDevice method.
	device := func() *Device {
		d.mu.Lock()
		defer d.mu.Unlock()

		d.Spec.Devices[spec.Code] = spec

		// NOTE: The devnet, log, and index fields need to be set before calling Start, which will
		// then fill in the rest of the fields.
		device := &Device{
			dn:   d,
			log:  d.log.With("component", "device", "code", spec.Code),
			Spec: &spec,
		}
		d.Devices[spec.Code] = device
		return device
	}()

	_, err := device.StartIfNotRunning(ctx)
	if err != nil {
		return nil, fmt.Errorf("failed to start device: %w", err)
	}

	return device, nil
}

func (d *Devnet) AddClient(ctx context.Context, spec ClientSpec) (*Client, error) {
	// If the client keypair path is not provided, generate a new keypair and write it to the deploy
	// directory.
	if spec.KeypairPath == "" {
		privKeyJSON, err := solana.GenerateKeypairJSON()
		if err != nil {
			return nil, fmt.Errorf("failed to generate client keypair: %w", err)
		}

		pubkey, err := solana.PubkeyFromKeypairJSON(privKeyJSON)
		if err != nil {
			return nil, fmt.Errorf("failed to get client pubkey: %w", err)
		}

		keypairPath := filepath.Join(d.Spec.DeployDir, "client-"+pubkey, "keypair.json")
		err = os.MkdirAll(filepath.Dir(keypairPath), 0755)
		if err != nil {
			return nil, fmt.Errorf("failed to create client keypair directory: %w", err)
		}
		if err := os.WriteFile(keypairPath, privKeyJSON, 0644); err != nil {
			return nil, fmt.Errorf("failed to write client keypair: %w", err)
		}
		spec.KeypairPath = keypairPath
	}

	// Validate the spec.
	if err := spec.Validate(d.Spec.CYOANetwork); err != nil {
		return nil, fmt.Errorf("failed to validate client spec: %w", err)
	}

	// Read the client keypair.
	keypairJSON, err := os.ReadFile(spec.KeypairPath)
	if err != nil {
		return nil, fmt.Errorf("failed to read client keypair: %w", err)
	}

	// Get the client's keypair pubkey.
	pubkey, err := solana.PubkeyFromKeypairJSON(keypairJSON)
	if err != nil {
		return nil, fmt.Errorf("failed to get client pubkey: %w", err)
	}

	// We want to be able to add/start clients in parallel, so we need to use a closure to
	// to avoid locking the devnet mutex for the entire duration of the AddClient method.
	client := func() *Client {
		d.mu.Lock()
		defer d.mu.Unlock()

		d.Spec.Clients[pubkey] = spec

		// NOTE: The devnet, log, and index fields need to be set before calling Start, which will
		// then fill in the rest of the fields.
		client := &Client{
			dn:   d,
			log:  d.log.With("component", "client", "pubkey", pubkey),
			Spec: &spec,
		}
		d.Clients[pubkey] = client

		return client
	}()

	_, err = client.StartIfNotRunning(ctx)
	if err != nil {
		return nil, fmt.Errorf("failed to start client: %w", err)
	}

	// The container entrypoint starts doublezerod as its last step, so there
	// is a window after the container is "running" where the socket does not
	// yet exist. Wait for the daemon to be accepting requests before
	// returning the client to the caller.
	if err := client.WaitForDaemonReady(ctx, 30*time.Second); err != nil {
		return nil, fmt.Errorf("failed to wait for client daemon: %w", err)
	}

	return client, nil
}

func (d *Devnet) Stop(ctx context.Context) error {
	d.mu.Lock()
	defer d.mu.Unlock()

	d.log.Info("==> Stopping devnet", "deployID", d.Spec.DeployID)

	start := time.Now()

	// Find all containers with the deployID label.
	containers, err := d.dockerClient.ContainerList(ctx, client.ContainerListOptions{
		Filters: make(client.Filters).Add("label", LabelsKeyDomain+"/"+LabelsKeyDeployID+"="+d.Spec.DeployID),
	})
	if err != nil {
		return fmt.Errorf("failed to list containers: %w", err)
	}

	// Stop containers in parallel.
	wg := sync.WaitGroup{}
	errChan := make(chan error, len(containers.Items))
	for _, container := range containers.Items {
		wg.Add(1)
		go func(container *dockercontainer.Summary) {
			defer wg.Done()
			d.log.Debug("==> Stopping container", "id", container.ID, "name", container.Names)
			_, err := d.dockerClient.ContainerStop(ctx, container.ID, client.ContainerStopOptions{})
			if err != nil {
				d.log.Error("failed to stop container", "id", container.ID, "name", container.Names, "error", err)
				errChan <- err
				return
			}
			d.log.Debug("--> Container stopped", "id", container.ID, "name", container.Names)
		}(&container)
	}
	wg.Wait()
	close(errChan)
	for err := range errChan {
		if err != nil {
			return fmt.Errorf("failed to stop container: %w", err)
		}
	}
	d.log.Info("--> Devnet stopped", "duration", time.Since(start))

	return nil
}

func (d *Devnet) Destroy(ctx context.Context, all bool) error {
	d.mu.Lock()
	defer d.mu.Unlock()

	d.log.Info("==> Destroying devnet", "deployID", d.Spec.DeployID, "all", all)

	start := time.Now()

	var filters client.Filters
	if all {
		filters = make(client.Filters).Add("label", LabelsFilterTypeDevnet)
	} else {
		filters = make(client.Filters).Add("label", LabelsKeyDomain+"/"+LabelsKeyDeployID+"="+d.Spec.DeployID)
	}

	// Remove all containers matching the labels.
	containers, err := d.dockerClient.ContainerList(ctx, client.ContainerListOptions{
		All:     true, // Include non-running containers.
		Filters: filters,
	})
	if err != nil {
		return fmt.Errorf("failed to list containers: %w", err)
	}
	wg := sync.WaitGroup{}
	errChan := make(chan error, len(containers.Items))
	for _, container := range containers.Items {
		wg.Add(1)
		go func(container *dockercontainer.Summary) {
			defer wg.Done()
			d.log.Debug("==> Destroying container", "id", container.ID, "name", container.Names)
			_, err := d.dockerClient.ContainerRemove(ctx, container.ID, client.ContainerRemoveOptions{
				Force: true,
			})
			if err != nil {
				d.log.Error("failed to destroy container", "id", container.ID, "name", container.Names, "error", err)
				errChan <- err
				return
			}
			d.log.Debug("--> Container destroyed", "id", container.ID, "name", container.Names)
		}(&container)
	}
	wg.Wait()
	close(errChan)
	for err := range errChan {
		if err != nil {
			return fmt.Errorf("failed to destroy container: %w", err)
		}
	}

	// Remove all networks matching the labels.
	networks, err := d.dockerClient.NetworkList(ctx, client.NetworkListOptions{
		Filters: filters,
	})
	if err != nil {
		return fmt.Errorf("failed to list networks: %w", err)
	}
	wg = sync.WaitGroup{}
	errChan = make(chan error, len(networks.Items))
	for _, network := range networks.Items {
		wg.Add(1)
		go func(network *dockernetwork.Summary) {
			defer wg.Done()
			d.log.Debug("==> Destroying network", "id", network.ID, "name", network.Name)
			_, err := d.dockerClient.NetworkRemove(ctx, network.ID, client.NetworkRemoveOptions{})
			if err != nil {
				d.log.Error("failed to destroy network", "id", network.ID, "name", network.Name, "error", err)
				errChan <- err
				return
			}
			d.log.Debug("--> Network destroyed", "id", network.ID, "name", network.Name)
		}(&network)
	}
	wg.Wait()
	close(errChan)
	for err := range errChan {
		if err != nil {
			return fmt.Errorf("failed to destroy network: %w", err)
		}
	}

	// Remove all volumes matching the labels.
	volumes, err := d.dockerClient.VolumeList(ctx, client.VolumeListOptions{
		Filters: make(client.Filters).Add("label", LabelsKeyDomain+"/"+LabelsKeyDeployID+"="+d.Spec.DeployID),
	})
	if err != nil {
		return fmt.Errorf("failed to list volumes: %w", err)
	}
	wg = sync.WaitGroup{}
	errChan = make(chan error, len(volumes.Items))
	for _, volume := range volumes.Items {
		wg.Add(1)
		go func(volume *dockervolume.Volume) {
			defer wg.Done()
			d.log.Debug("==> Destroying volume", "name", volume.Name)
			_, err := d.dockerClient.VolumeRemove(ctx, volume.Name, client.VolumeRemoveOptions{Force: true})
			if err != nil {
				d.log.Error("failed to destroy volume", "name", volume.Name, "error", err)
				errChan <- err
				return
			}
			d.log.Debug("--> Volume destroyed", "name", volume.Name)
		}(&volume)
	}
	wg.Wait()
	close(errChan)
	for err := range errChan {
		if err != nil {
			return fmt.Errorf("failed to destroy volume: %w", err)
		}
	}

	d.log.Info("--> Devnet destroyed", "duration", time.Since(start))

	return nil
}

func (d *Devnet) GetOrCreateDeviceOnchain(ctx context.Context, deviceCode string, location string, exchange string, metricsPublisherPK string, publicIP string, prefixes []string, mgmtVrf string) (string, error) {
	d.onchainWriteMutex.Lock()
	defer d.onchainWriteMutex.Unlock()

	deviceAddress, err := d.GetDevicePubkeyOnchain(ctx, deviceCode)
	if err != nil {
		if errors.Is(err, ErrDeviceNotFoundOnchain) {
			args := []string{"doublezero", "device", "create", "--contributor", "co01", "--code", deviceCode, "--location", location, "--exchange", exchange, "--public-ip", publicIP, "--dz-prefixes", strings.Join(prefixes, ","), "--mgmt-vrf", mgmtVrf}
			if metricsPublisherPK != "" {
				args = append(args, "--metrics-publisher", metricsPublisherPK)
			}
			_, err := d.Manager.Exec(ctx, args)
			if err != nil {
				return "", fmt.Errorf("failed to create device onchain: %w", err)
			}

			deviceAddress, err = d.GetDevicePubkeyOnchain(ctx, deviceCode)
			if err != nil {
				return "", fmt.Errorf("failed to get device agent pubkey onchain for device %s: %w", deviceCode, err)
			}

			_, err = d.Manager.Exec(ctx, []string{"doublezero", "device", "update", "--pubkey", deviceAddress, "--max-users", "128", "--desired-status", "activated"})
			if err != nil {
				return "", fmt.Errorf("failed to update device onchain: %w", err)
			}

			return deviceAddress, nil
		}

		return "", fmt.Errorf("failed to get device agent pubkey onchain for device %s: %w", deviceCode, err)
	}

	return deviceAddress, nil
}

func (d *Devnet) CreateDeviceOnchain(ctx context.Context, deviceCode string, location string, exchange string, publicIP string, prefixes []string, mgmtVrf string) error {
	d.onchainWriteMutex.Lock()
	defer d.onchainWriteMutex.Unlock()

	_, err := d.Manager.Exec(ctx, []string{"doublezero", "device", "create", "--code", deviceCode, "--contributor", "co01", "--location", location, "--exchange", exchange, "--public-ip", publicIP, "--dz-prefixes", strings.Join(prefixes, ","), "--mgmt-vrf", mgmtVrf}, docker.NoPrintOnError())
	if err != nil {
		return fmt.Errorf("failed to create device onchain: %w", err)
	}

	_, err = d.Manager.Exec(ctx, []string{"doublezero", "device", "update", "--pubkey", deviceCode, "--max-users", "128", "--desired-status", "activated"})
	if err != nil {
		return fmt.Errorf("failed to update device onchain: %w", err)
	}

	return nil
}

func (d *Devnet) GetDevicePubkeyOnchain(ctx context.Context, deviceCode string) (string, error) {
	output, err := d.Manager.Exec(ctx, []string{"bash", "-c", "doublezero device get --code " + deviceCode + " --json"}, docker.NoPrintOnError())
	if err != nil {
		if strings.Contains(string(output), "not found") {
			return "", ErrDeviceNotFoundOnchain
		}
		fmt.Println(string(output))
		return "", fmt.Errorf("failed to get device pubkey onchain: %w", err)
	}

	var result struct {
		Account string `json:"account"`
	}
	if err := json.Unmarshal(output, &result); err != nil {
		return "", fmt.Errorf("failed to parse device get output: %w", err)
	}
	if result.Account == "" {
		return "", ErrDevicePubkeyNotFoundOnchain
	}
	return result.Account, nil
}

func (d *Devnet) waitContainerHealthy(ctx context.Context, containerID string, timeout time.Duration, delay time.Duration) error {
	// Use context.Background() to ensure we get the full timeout regardless of parent context deadline.
	// This matches the pattern used in the diagnostic code and prevents premature context cancellation.
	waitCtx, cancel := context.WithTimeout(context.Background(), timeout)
	defer cancel()
	ticker := time.NewTicker(delay)
	defer ticker.Stop()
	var lastInspectErr error
	for {
		select {
		case <-waitCtx.Done():
			if lastInspectErr != nil {
				return fmt.Errorf("timeout waiting for container to be healthy (last inspect error: %w)", lastInspectErr)
			}
			return fmt.Errorf("timeout waiting for container to be healthy")
		case <-ticker.C:
			inspect, err := d.inspectContainer(waitCtx, containerID)
			if err != nil {
				lastInspectErr = err
				d.log.Debug("--> Retrying container inspect after error", "container", shortContainerID(containerID), "error", err)
				continue
			}
			lastInspectErr = nil
			if inspect.State.Health.Status == "healthy" {
				return nil
			}
			d.log.Debug("--> Waiting for container to be healthy", "container", shortContainerID(containerID), "status", inspect.State.Health.Status)
		}
	}
}

func shortContainerID(id string) string {
	return id[:12]
}

// DumpContainerLogs prints the logs from a container for debugging on test failure.
func (d *Devnet) DumpContainerLogs(t *testing.T, name string, containerID string) {
	t.Helper()
	if containerID == "" {
		return
	}

	logsReader, err := d.dockerClient.ContainerLogs(context.Background(), containerID, client.ContainerLogsOptions{
		ShowStdout: true,
		ShowStderr: true,
	})
	if err != nil {
		t.Logf("Failed to get logs for %s: %v", name, err)
		return
	}
	defer logsReader.Close()

	all, _ := io.ReadAll(logsReader)
	t.Logf("=== %s logs (%d bytes) ===\n%s", name, len(all), string(all))
}

// generateKeypairIfNotExists generates and writes a new keypair to the keypair path if it does not exist.
func generateKeypairIfNotExists(keypairPath string) (bool, error) {
	if _, err := os.Stat(keypairPath); err != nil {
		if os.IsNotExist(err) {
			keypair, err := solana.GenerateKeypairJSON()
			if err != nil {
				return false, fmt.Errorf("failed to generate manager keypair: %w", err)
			}
			if err := os.WriteFile(keypairPath, keypair, 0644); err != nil {
				return false, fmt.Errorf("failed to write manager keypair: %w", err)
			}
			return true, nil
		} else {
			return false, fmt.Errorf("failed to stat manager keypair: %w", err)
		}
	}

	return false, nil
}

func (d *Devnet) CreateDeviceLoopbackInterface(ctx context.Context, deviceCode string, interfaceName string, loopbackType string) error {
	d.log.Debug("==> Creating loopback interface for device", "code", deviceCode)
	d.onchainWriteMutex.Lock()
	defer d.onchainWriteMutex.Unlock()

	_, err := d.Manager.Exec(ctx, []string{"doublezero", "device", "interface", "create", deviceCode, interfaceName, "--loopback-type", loopbackType, "--bandwidth", "10G"})
	if err != nil {
		return fmt.Errorf("failed to create loopback interface %s of type %s for device %s: %w", interfaceName, loopbackType, deviceCode, err)
	}

	return nil
}

func (d *Devnet) DeleteDeviceLoopbackInterface(ctx context.Context, deviceCode string, interfaceName string) error {
	d.log.Debug("==> Deleting loopback interface for device", "code", deviceCode)
	d.onchainWriteMutex.Lock()
	defer d.onchainWriteMutex.Unlock()

	_, err := d.Manager.Exec(ctx, []string{"doublezero", "device", "interface", "delete", deviceCode, interfaceName})
	if err != nil {
		return fmt.Errorf("failed to delete loopback interface %s for device %s: %w", interfaceName, deviceCode, err)
	}

	return nil
}

func (d *Devnet) waitForContainerPortExposed(ctx context.Context, containerID string, port int, timeout time.Duration) (int, error) {
	loggedWait := false
	attempts := 0
	var container dockercontainer.InspectResponse
	var exposedPort int
	err := poll.Until(ctx, func() (bool, error) {
		attempts++
		var err error
		container, err = d.inspectContainer(ctx, containerID)
		if err != nil {
			return false, fmt.Errorf("failed to inspect container: %w", err)
		}
		portKey, _ := dockernetwork.ParsePort(fmt.Sprintf("%d/tcp", port))
		ports, ok := container.NetworkSettings.Ports[portKey]
		if !ok || len(ports) == 0 {
			if !loggedWait && attempts > 1 {
				d.log.Debug("--> Waiting for port to be exposed", "container", shortContainerID(container.ID), "timeout", timeout)
				loggedWait = true
			}
			return false, nil
		}
		exposedPort, err = strconv.Atoi(ports[0].HostPort)
		if err != nil {
			return false, fmt.Errorf("failed to get port: %w", err)
		}
		return true, nil
	}, timeout, 500*time.Millisecond)
	if err != nil {
		return 0, fmt.Errorf("failed to wait for port to be exposed: %w", err)
	}
	return exposedPort, nil
}

// inspectContainer returns the inspect response of a container.
func (d *Devnet) inspectContainer(ctx context.Context, containerID string) (dockercontainer.InspectResponse, error) {
	res, err := d.dockerClient.ContainerInspect(ctx, containerID, client.ContainerInspectOptions{})
	return res.Container, err
}
