package collector

import (
	"encoding/json"
	"fmt"
	"log/slog"
	"net"
	"os"
)

// LoadNodesFromJSON reads the cloud mode node file. The file has the location file format, and
// each entry must also set the Cloud, AtlasProbeIDs and PingTarget fields.
func LoadNodesFromJSON(logger *slog.Logger, filename string) ([]JSONLocation, error) {
	return loadNodes(logger, filename, true)
}

// LoadNodeDraftFromJSON reads a node file whose ping targets are not set yet. It runs every check
// of LoadNodesFromJSON except the ping target check, so a new region can be added with no ping
// target. nodefile generate uses it, sets the ping targets, and runs ValidateNodes before it
// writes the file.
func LoadNodeDraftFromJSON(logger *slog.Logger, filename string) ([]JSONLocation, error) {
	return loadNodes(logger, filename, false)
}

// ValidateNodes runs every check that LoadNodesFromJSON runs.
func ValidateNodes(nodes []JSONLocation) error {
	return validateNodes(nodes, true)
}

func loadNodes(logger *slog.Logger, filename string, checkPingTargets bool) ([]JSONLocation, error) {
	file, err := os.Open(filename)
	if err != nil {
		return nil, fmt.Errorf("failed to open JSON file: %w", err)
	}
	defer file.Close()

	var nodes []JSONLocation
	decoder := json.NewDecoder(file)
	if err := decoder.Decode(&nodes); err != nil {
		return nil, fmt.Errorf("invalid JSON format: %w", err)
	}

	if err := validateNodes(nodes, checkPingTargets); err != nil {
		return nil, err
	}

	logger.Info("Loaded nodes from JSON file",
		slog.Int("node_count", len(nodes)),
		slog.String("filename", filename))

	return nodes, nil
}

func validateNodes(nodes []JSONLocation, checkPingTargets bool) error {
	if len(nodes) == 0 {
		return NewValidationError(ErrInvalidNodeFile.Operation, ErrInvalidNodeFile.Message+": node file contains empty array", nil).
			WithContext("reason", "node file contains empty array")
	}

	seen := make(map[string]bool, len(nodes))
	// A probe sits in one region. One listed under two codes would send samples for one
	// region under the code of the other.
	probeCodes := make(map[int]string)
	for i, node := range nodes {
		if node.Code == "" {
			return invalidNode(i, node.Code, "missing code", "")
		}
		if node.Cloud == "" {
			return invalidNode(i, node.Code, "missing cloud", "")
		}
		if node.Latitude == 0 && node.Longitude == 0 {
			return invalidNode(i, node.Code, "invalid coordinates", "")
		}
		if len(node.AtlasProbeIDs) == 0 {
			return invalidNode(i, node.Code, "no atlas probe ids", "")
		}
		if checkPingTargets {
			ip := net.ParseIP(node.PingTarget)
			if ip == nil || ip.To4() == nil {
				return invalidNode(i, node.Code, "ping target is not an IPv4 address", fmt.Sprintf("ping target %q", node.PingTarget)).
					WithContext("ping_target", node.PingTarget)
			}
			if isPlaceholderTarget(ip) || !IsInternetRoutable(node.PingTarget) {
				return invalidNode(i, node.Code, "ping target is not a routable address", fmt.Sprintf("ping target %q", node.PingTarget)).
					WithContext("ping_target", node.PingTarget)
			}
		}
		if seen[node.Code] {
			return invalidNode(i, node.Code, "duplicate code", "")
		}
		seen[node.Code] = true
		for _, probeID := range node.AtlasProbeIDs {
			if other, listed := probeCodes[probeID]; listed && other != node.Code {
				return invalidNode(i, node.Code, "atlas probe id listed under more than one code",
					fmt.Sprintf("probe %d is also listed under %q", probeID, other)).
					WithContext("probe_id", probeID).
					WithContext("other_code", other)
			}
			probeCodes[probeID] = node.Code
		}
	}

	return nil
}

// invalidNode reports a bad entry. CollectorError.Error prints the message and not the context,
// so the message also names the entry, its code and the reason. A detail, when set, names the
// value that failed.
func invalidNode(index int, code, reason, detail string) *CollectorError {
	message := fmt.Sprintf("%s: entry %d (code %q): %s", ErrInvalidNodeFile.Message, index, code, reason)
	if detail != "" {
		message += " (" + detail + ")"
	}
	return NewValidationError(ErrInvalidNodeFile.Operation, message, nil).
		WithContext("index", index).
		WithContext("code", code).
		WithContext("reason", reason)
}

// isPlaceholderTarget catches addresses IsInternetRoutable lets through that nothing
// can ping: the unspecified address and carrier-grade NAT space (RFC 6598).
func isPlaceholderTarget(ip net.IP) bool {
	_, cgnat, _ := net.ParseCIDR("100.64.0.0/10")
	return ip.IsUnspecified() || cgnat.Contains(ip)
}
