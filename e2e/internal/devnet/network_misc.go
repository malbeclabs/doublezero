package devnet

import (
	"context"
	"fmt"
	"log/slog"
	"maps"
	"net/netip"

	dockernetwork "github.com/moby/moby/api/types/network"
	"github.com/moby/moby/client"
	"github.com/testcontainers/testcontainers-go"
)

type MiscNetwork struct {
	dn  *Devnet
	log *slog.Logger

	Name       string
	SubnetCIDR string
}

func NewMiscNetwork(dn *Devnet, log *slog.Logger, suffix string) *MiscNetwork {
	return &MiscNetwork{
		dn:   dn,
		log:  log,
		Name: dn.Spec.DeployID + "-" + suffix,
	}
}
func (n *MiscNetwork) Exists(ctx context.Context) (bool, error) {
	networks, err := n.dn.dockerClient.NetworkList(ctx, client.NetworkListOptions{
		Filters: make(client.Filters).Add("name", n.Name),
	})
	if err != nil {
		return false, fmt.Errorf("failed to list networks: %w", err)
	}
	for _, network := range networks.Items {
		if network.Name == n.Name {
			return true, nil
		}
	}
	return false, nil
}

func (n *MiscNetwork) CreateIfNotExists(ctx context.Context) (bool, error) {
	exists, err := n.Exists(ctx)
	if err != nil {
		return false, fmt.Errorf("failed to check if misc network exists: %w", err)
	}
	if exists {
		n.log.Debug("--> Misc network already exists", "network", n.Name)
		return true, nil
	}
	err = n.Create(ctx)
	if err != nil {
		// Handle race condition: another process may have created the network
		// between our Exists() check and Create() call.
		exists, existsErr := n.Exists(ctx)
		if existsErr == nil && exists {
			n.log.Debug("--> Misc network already exists", "network", n.Name)
			return true, nil
		}
		return false, err
	}
	return false, nil
}

func (n *MiscNetwork) Create(ctx context.Context) error {
	// Merge testcontainers labels with devnet labels so that Ryuk can clean up the network.
	labels := map[string]string{
		"org.testcontainers":           "true",
		"org.testcontainers.lang":      "go",
		"org.testcontainers.sessionId": testcontainers.SessionID(),
	}
	maps.Copy(labels, n.dn.labels)

	n.log.Debug("==> Creating misc network", "labels", labels)

	// Allocate a collision-safe subnet via the dedicated link-network allocator (which skips subnets
	// already in use by existing docker networks) instead of relying on Docker's auto-assignment,
	// which is prone to "Pool overlaps" failures under concurrent shard load. Seed it with the
	// unique network name so distinct link networks do not resolve to the same subnet. Create the
	// docker network using the Docker API directly so we can set the MTU.
	subnetCIDR, err := createNetworkWithSubnet(ctx, n.dn.linkNetworkAllocator, n.Name, func(subnetCIDR string) error {
		subnet, err := netip.ParsePrefix(subnetCIDR)
		if err != nil {
			return fmt.Errorf("failed to parse subnet %q: %w", subnetCIDR, err)
		}
		_, err = n.dn.dockerClient.NetworkCreate(ctx, n.Name, client.NetworkCreateOptions{
			Driver:     "bridge",
			Attachable: false,
			Labels:     labels,
			Options: map[string]string{
				"com.docker.network.driver.mtu": "9000",
			},
			IPAM: &dockernetwork.IPAM{
				Config: []dockernetwork.IPAMConfig{
					{Subnet: subnet},
				},
			},
		})
		return err
	})
	if err != nil {
		return fmt.Errorf("failed to create network: %w", err)
	}

	n.SubnetCIDR = subnetCIDR
	n.log.Debug("--> Network created", "network", n.Name, "subnet", n.SubnetCIDR)
	return nil
}
