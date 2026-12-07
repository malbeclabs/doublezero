package serviceability_test

import (
	"encoding/json"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"testing"

	"github.com/malbeclabs/doublezero/smartcontract/sdk/go/serviceability"
	"github.com/mr-tron/base58"
	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

// Fixture-driven tests over the binary fixtures in sdk/serviceability/testdata/fixtures.
// The .bin / .json pairs are produced by the Rust generator at
// sdk/serviceability/testdata/fixtures/generate-fixtures and shared with the
// Python and TypeScript SDKs so the on-disk shape stays in lockstep across
// languages. Regenerate with `make generate-fixtures`.

type fixtureField struct {
	Name  string `json:"name"`
	Value string `json:"value"`
	Type  string `json:"typ"`
}

type fixtureMeta struct {
	Name        string         `json:"name"`
	AccountType uint8          `json:"account_type"`
	Fields      []fixtureField `json:"fields"`
}

func fixturesDir() string {
	_, filename, _, _ := runtime.Caller(0)
	// .../smartcontract/sdk/go/serviceability/fixture_test.go → repo root
	return filepath.Join(filepath.Dir(filename), "..", "..", "..", "..", "sdk", "serviceability", "testdata", "fixtures")
}

func loadFixture(t *testing.T, name string) ([]byte, fixtureMeta) {
	t.Helper()
	dir := fixturesDir()
	bin, err := os.ReadFile(filepath.Join(dir, name+".bin"))
	require.NoErrorf(t, err, "reading %s.bin", name)
	jsonBytes, err := os.ReadFile(filepath.Join(dir, name+".json"))
	require.NoErrorf(t, err, "reading %s.json", name)
	var meta fixtureMeta
	require.NoErrorf(t, json.Unmarshal(jsonBytes, &meta), "parsing %s.json", name)
	return bin, meta
}

// expectedInterfaceSize recomputes the on-disk byte length of an Interface
// element so tests don't bake magic numbers. Layout matches Rust
// Interface::serialize_body (interface.rs:641-658): u16 size + u8 version
// (3-byte prefix) + u8 status + (u32+len) name + 4*u8 + u64*2 + u16 + u8 + u16
// + 5-byte ip_net + u16 + u8 + (u32+34*N) flex_algo_node_segments.
func expectedInterfaceSize(ni serviceability.Interface) uint16 {
	body := 1 + (4 + len(ni.Name)) + 1 + 1 + 1 + 1 + 8 + 8 + 2 + 1 + 2 + 5 + 2 + 1 + (4 + 34*len(ni.FlexAlgoNodeSegments))
	return uint16(3 + body)
}

func TestFixtureDevice(t *testing.T) {
	data, meta := loadFixture(t, "device")
	require.Equal(t, "Device", meta.Name)
	require.Equal(t, uint8(serviceability.DeviceType), meta.AccountType)

	var dev serviceability.Device
	r := serviceability.NewByteReader(data)
	serviceability.DeserializeDevice(r, &dev)
	require.NoError(t, dev.DeserializeError)

	assert.Equal(t, serviceability.DeviceType, dev.AccountType)
	assert.Equal(t, "dz1", dev.Code)
	assert.Equal(t, "mgmt", dev.MgmtVrf)
	assert.Equal(t, [4]byte{203, 0, 113, 1}, dev.PublicIp)
	assert.Equal(t, [4]byte{203, 0, 113, 9}, dev.AgentIp)

	// Legacy slot is the V2 projection of new_interfaces (always V2 per #3653);
	// both entries carry version 1 and no FlexAlgoNodeSegments.
	require.Len(t, dev.DeprecatedInterfaces, 2)
	assert.Equal(t, uint8(1), dev.DeprecatedInterfaces[0].Version)
	assert.Equal(t, "Loopback0", dev.DeprecatedInterfaces[0].Name)
	assert.Equal(t, serviceability.LoopbackTypeVpnv4, dev.DeprecatedInterfaces[0].LoopbackType)
	assert.Empty(t, dev.DeprecatedInterfaces[0].FlexAlgoNodeSegments)
	assert.Equal(t, uint8(1), dev.DeprecatedInterfaces[1].Version)
	assert.Equal(t, "Ethernet1", dev.DeprecatedInterfaces[1].Name)
	assert.True(t, dev.DeprecatedInterfaces[1].UserTunnelEndpoint)

	// Trailing new_interfaces vec carries the full V4 NewInterface bodies.
	require.Len(t, dev.Interfaces, 2)
	ni0 := dev.Interfaces[0]
	assert.Equal(t, uint8(serviceability.CurrentInterfaceVersion), ni0.Version)
	assert.Equal(t, "Loopback0", ni0.Name)
	assert.Equal(t, serviceability.LoopbackTypeVpnv4, ni0.LoopbackType)
	require.Len(t, ni0.FlexAlgoNodeSegments, 1)
	assert.Equal(t, uint16(300), ni0.FlexAlgoNodeSegments[0].NodeSegmentIdx)
	assert.Equal(t, expectedInterfaceSize(ni0), ni0.Size)

	ni1 := dev.Interfaces[1]
	assert.Equal(t, uint8(serviceability.CurrentInterfaceVersion), ni1.Version)
	assert.Equal(t, "Ethernet1", ni1.Name)
	assert.True(t, ni1.UserTunnelEndpoint)
	assert.Empty(t, ni1.FlexAlgoNodeSegments)
	assert.Equal(t, expectedInterfaceSize(ni1), ni1.Size)
}

// Pre-#3667 on-disk format: legacy `interfaces` vec only, no trailing
// `new_interfaces`. SDK rebuilds new_interfaces from the legacy vec, stamping
// each entry with Version=CurrentInterfaceVersion and Size=0.
func TestFixtureDeviceLegacy(t *testing.T) {
	data, meta := loadFixture(t, "device_legacy")
	require.Equal(t, "DeviceLegacy", meta.Name)

	var dev serviceability.Device
	r := serviceability.NewByteReader(data)
	serviceability.DeserializeDevice(r, &dev)
	require.NoError(t, dev.DeserializeError)

	// Legacy slot mirrors the original V1+V2 hand-serialized shape.
	require.Len(t, dev.DeprecatedInterfaces, 2)
	assert.Equal(t, uint8(0), dev.DeprecatedInterfaces[0].Version) // V1
	assert.Equal(t, "Loopback0", dev.DeprecatedInterfaces[0].Name)
	assert.Equal(t, uint8(1), dev.DeprecatedInterfaces[1].Version) // V2
	assert.Equal(t, "Ethernet1", dev.DeprecatedInterfaces[1].Name)

	// Rebuilt new_interfaces: same field values as the legacy entries, but
	// stamped with the current schema version and zero on-disk size.
	require.Len(t, dev.Interfaces, 2)
	for _, ni := range dev.Interfaces {
		assert.Equal(t, uint8(serviceability.CurrentInterfaceVersion), ni.Version)
		assert.Equal(t, uint16(0), ni.Size)
		assert.Empty(t, ni.FlexAlgoNodeSegments)
	}
	assert.Equal(t, "Loopback0", dev.Interfaces[0].Name)
	assert.Equal(t, serviceability.LoopbackTypeVpnv4, dev.Interfaces[0].LoopbackType)
	assert.Equal(t, "Ethernet1", dev.Interfaces[1].Name)
	assert.True(t, dev.Interfaces[1].UserTunnelEndpoint)
	// Written before AgentIp existed: reads as unset.
	assert.Equal(t, [4]byte{}, dev.AgentIp)
}

// Same on-disk shape as device.bin, but the last trailing-vec element is
// doctored with Version=5 and 8 trailing junk bytes. SDK reads the known body
// fields then advances to start+size, skipping the junk.
func TestFixtureDeviceFutureVersion(t *testing.T) {
	data, meta := loadFixture(t, "device_future_version")
	require.Equal(t, "DeviceFutureVersion", meta.Name)

	var dev serviceability.Device
	r := serviceability.NewByteReader(data)
	serviceability.DeserializeDevice(r, &dev)
	require.NoError(t, dev.DeserializeError)

	require.Len(t, dev.Interfaces, 2)
	ni0 := dev.Interfaces[0]
	assert.Equal(t, uint8(serviceability.CurrentInterfaceVersion), ni0.Version)
	assert.Equal(t, "Loopback0", ni0.Name)
	require.Len(t, ni0.FlexAlgoNodeSegments, 1)

	// Doctored element: future version stamp + 8 trailing junk bytes the reader
	// skips via seek(start+size).
	ni1 := dev.Interfaces[1]
	assert.Equal(t, uint8(5), ni1.Version)
	assert.Equal(t, expectedInterfaceSize(ni1)+8, ni1.Size)
	assert.Equal(t, "Ethernet1", ni1.Name)
	assert.True(t, ni1.UserTunnelEndpoint)
	// AgentIp follows the skipped junk.
	assert.Equal(t, [4]byte{203, 0, 113, 9}, dev.AgentIp)
}

func TestFixtureAccessPass(t *testing.T) {
	data, meta := loadFixture(t, "access_pass")
	require.Equal(t, "AccessPass", meta.Name)

	var ap serviceability.AccessPass
	serviceability.DeserializeAccessPass(serviceability.NewByteReader(data), &ap)

	assert.Equal(t, serviceability.AccessPassType, ap.AccountType)
	assert.Equal(t, uint8(244), ap.BumpSeed)
	assert.Equal(t, serviceability.AccessPassTypePrepaid, ap.AccessPassTypeTag)
	assert.Equal(t, uint16(3), ap.ConnectionCount)
	assert.Equal(t, uint8(1), ap.Flags)
	assert.Empty(t, ap.TenantAllowlist)
	assert.Equal(t, uint16(2), ap.UnicastUserCount)
	assert.Equal(t, uint16(4), ap.MaxUnicastUsers)
	assert.Equal(t, uint16(1), ap.MulticastUserCount)
	assert.Equal(t, uint16(3), ap.MaxMulticastUsers)
}

func TestFixtureAccessPassValidator(t *testing.T) {
	data, meta := loadFixture(t, "access_pass_validator")
	require.Equal(t, "AccessPassValidator", meta.Name)

	var ap serviceability.AccessPass
	serviceability.DeserializeAccessPass(serviceability.NewByteReader(data), &ap)

	assert.Equal(t, serviceability.AccessPassTypeSolanaValidator, ap.AccessPassTypeTag)
	assert.NotEqual(t, [32]byte{}, ap.AssociatedPubkey)
	assert.Equal(t, uint16(1), ap.ConnectionCount)
	assert.Equal(t, uint8(3), ap.Flags)
	assert.Equal(t, uint16(0), ap.UnicastUserCount)
	assert.Equal(t, uint16(5), ap.MaxUnicastUsers)
	assert.Equal(t, uint16(0), ap.MulticastUserCount)
	assert.Equal(t, uint16(2), ap.MaxMulticastUsers)
}

func TestFixtureAccessPassEdgeSeat(t *testing.T) {
	data, meta := loadFixture(t, "access_pass_edge_seat")
	require.Equal(t, "AccessPassEdgeSeat", meta.Name)

	var ap serviceability.AccessPass
	serviceability.DeserializeAccessPass(serviceability.NewByteReader(data), &ap)

	// EdgeSeat is Rust discriminant 4 and now carries a Vec<FeedSeat> payload.
	assert.Equal(t, serviceability.AccessPassTypeEdgeSeat, ap.AccessPassTypeTag)
	assert.Equal(t, [32]byte{}, ap.AssociatedPubkey)
	require.Len(t, ap.FeedSeats, 1)
	assert.Equal(t, byte(0xB2), ap.FeedSeats[0].FeedKey[0])
	assert.Equal(t, uint8(7), ap.FeedSeats[0].MaxUsers)
	assert.Equal(t, uint8(4), ap.FeedSeats[0].MaxFutureUsers)
	assert.Equal(t, uint8(3), ap.FeedSeats[0].CurrentUsers)
	assert.Equal(t, uint8(15), ap.FeedSeats[0].AnniversaryDay)
	assert.Equal(t, int64(1800000000), ap.FeedSeats[0].WindowEnd)
	assert.Equal(t, int64(1900000000), ap.FeedSeats[0].TerminatesAt)
	assert.Equal(t, uint8(2), ap.Flags) // ALLOW_MULTIPLE_IP
	assert.Equal(t, uint16(2), ap.UnicastUserCount)
	assert.Equal(t, uint16(4), ap.MaxUnicastUsers)
	assert.Equal(t, uint16(1), ap.MulticastUserCount)
	assert.Equal(t, uint16(3), ap.MaxMulticastUsers)
}

func TestFixtureFeed(t *testing.T) {
	data, meta := loadFixture(t, "feed")
	require.Equal(t, "Feed", meta.Name)

	var feed serviceability.Feed
	serviceability.DeserializeFeed(serviceability.NewByteReader(data), &feed)

	assert.Equal(t, serviceability.FeedType, feed.AccountType)
	assert.Equal(t, byte(0xE0), feed.Owner[0])
	assert.Equal(t, uint8(239), feed.BumpSeed)
	assert.Equal(t, "shreds", feed.Code)
	assert.Equal(t, "Shreds", feed.Name)
	assert.Equal(t, byte(0xE1), feed.Exchange[0])
	require.Len(t, feed.Groups, 2)
	assert.Equal(t, byte(0xE2), feed.Groups[0][0])
	assert.Equal(t, byte(0xE3), feed.Groups[1][0])
	assert.Equal(t, serviceability.FeedStatusRetiring, feed.Status)
	assert.Equal(t, int64(-1_764_547_200), feed.RetiresAt)
	assert.Equal(t, serviceability.FeedChainHyperliquid, feed.FeedChain)
}

func TestFixtureFeedWithoutChainByteDefaultsUnspecified(t *testing.T) {
	data, _ := loadFixture(t, "feed")
	data = data[:len(data)-1]

	var feed serviceability.Feed
	serviceability.DeserializeFeed(serviceability.NewByteReader(data), &feed)

	assert.Equal(t, serviceability.FeedStatusRetiring, feed.Status)
	assert.Equal(t, serviceability.FeedChainUnspecified, feed.FeedChain)
}

func TestFixtureFeedLegacy(t *testing.T) {
	data, meta := loadFixture(t, "feed_legacy")
	require.Equal(t, "FeedLegacy", meta.Name)

	var feed serviceability.Feed
	serviceability.DeserializeFeed(serviceability.NewByteReader(data), &feed)

	assert.Equal(t, "legacy", feed.Code)
	assert.Equal(t, "Legacy", feed.Name)
	require.Len(t, feed.Groups, 1)
	assert.Equal(t, serviceability.FeedStatusActive, feed.Status)
	assert.Equal(t, [32]byte{}, feed.Builder)
	assert.Equal(t, [32]byte{}, feed.BondRef)
	assert.Equal(t, "", feed.SpecId)
	assert.Equal(t, [32]byte{}, feed.SlaHash)
	assert.Equal(t, uint64(0), feed.CommittedRateBitsPerSec)
	assert.Equal(t, serviceability.FeedChainUnspecified, feed.FeedChain)
}

func fixtureFieldValue(t *testing.T, meta fixtureMeta, name string) string {
	t.Helper()
	for _, f := range meta.Fields {
		if f.Name == name {
			return f.Value
		}
	}
	t.Fatalf("fixture field %q not found", name)
	return ""
}

func TestFixtureUser(t *testing.T) {
	data, meta := loadFixture(t, "user")
	require.Equal(t, "User", meta.Name)
	require.Equal(t, uint8(serviceability.UserType), meta.AccountType)

	var u serviceability.User
	serviceability.DeserializeUser(serviceability.NewByteReader(data), &u)

	assert.Equal(t, serviceability.UserType, u.AccountType)
	assert.Equal(t, fixtureFieldValue(t, meta, "Owner"), base58.Encode(u.Owner[:]))
	assert.Equal(t, uint8(248), u.BumpSeed)
	assert.Equal(t, fixtureFieldValue(t, meta, "TenantPk"), base58.Encode(u.TenantPubKey[:]))
	assert.Equal(t, fixtureFieldValue(t, meta, "DevicePk"), base58.Encode(u.DevicePubKey[:]))
	assert.Equal(t, [4]uint8{198, 51, 100, 10}, u.ClientIp)
	assert.Equal(t, [4]uint8{10, 200, 0, 1}, u.DzIp)
	assert.Equal(t, uint16(100), u.TunnelId)
	require.Len(t, u.Publishers, 1)
	assert.Equal(t, fixtureFieldValue(t, meta, "Publishers0"), base58.Encode(u.Publishers[0][:]))
	require.Len(t, u.Subscribers, 1)
	assert.Equal(t, fixtureFieldValue(t, meta, "Subscribers0"), base58.Encode(u.Subscribers[0][:]))
	assert.Equal(t, fixtureFieldValue(t, meta, "ValidatorPubkey"), base58.Encode(u.ValidatorPubKey[:]))
	assert.Equal(t, uint8(1), u.BgpStatus)
	assert.Equal(t, uint64(1700000000), u.LastBgpUpAt)
	assert.Equal(t, uint64(1700000100), u.LastBgpReportedAt)
	assert.Equal(t, uint64(5500000), u.BgpRttNs)

	// feed_pks is the trailing pubkey vec, in the former scalar feed_pk slot. Asserting against the
	// fixture pins the field order.
	require.Len(t, u.FeedPks, 2)
	assert.Equal(t, fixtureFieldValue(t, meta, "FeedPks0"), base58.Encode(u.FeedPks[0][:]))
	assert.Equal(t, fixtureFieldValue(t, meta, "FeedPks1"), base58.Encode(u.FeedPks[1][:]))
	assert.Equal(t, fixtureFieldValue(t, meta, "AccessPassPk"), base58.Encode(u.AccessPassPubKey[:]))
	assert.Equal(t, fixtureFieldValue(t, meta, "HoldsPassSeat"), strconv.FormatBool(u.HoldsPassSeat))
}

// Old on-disk layout: account ends after tunnel_flags — no bgp fields, no feed_pks. New fields
// must decode to zero values.
func TestFixtureUserLegacyDefaults(t *testing.T) {
	data, _ := loadFixture(t, "user")
	// Strip feed_pks (4 + 2*32 = 68) + bgp_rtt_ns (8) + last_bgp_reported_at (8)
	// + last_bgp_up_at (8) + bgp_status (1) + accesspass_pk (32) + holds_pass_seat (1) = 126 bytes.
	legacy := data[:len(data)-126]

	var u serviceability.User
	serviceability.DeserializeUser(serviceability.NewByteReader(legacy), &u)

	assert.Equal(t, uint8(0), u.BgpStatus)
	assert.Equal(t, uint64(0), u.LastBgpUpAt)
	assert.Equal(t, uint64(0), u.LastBgpReportedAt)
	assert.Equal(t, uint64(0), u.BgpRttNs)
	assert.Empty(t, u.FeedPks)
	assert.Equal(t, [32]byte{}, u.AccessPassPubKey)
	assert.True(t, u.HoldsPassSeat)
}

// Every user on mainnet has the access pass key and no holds_pass_seat byte. The decoder reads
// the real access pass key, and it reads a missing holds_pass_seat byte as true.
func TestFixtureUserWithoutHoldsPassSeat(t *testing.T) {
	data, meta := loadFixture(t, "user")
	old := data[:len(data)-1]

	var u serviceability.User
	serviceability.DeserializeUser(serviceability.NewByteReader(old), &u)

	assert.Equal(t, fixtureFieldValue(t, meta, "AccessPassPk"), base58.Encode(u.AccessPassPubKey[:]))
	assert.True(t, u.HoldsPassSeat)
}

// An account written by the previous layout carries a 32-zero-byte scalar feed_pk slot where
// feed_pks now lives (never written with a real feed on any cluster). Those bytes must decode as
// an empty slice, with the 28 leftover zero bytes ignored as trailing data.
func TestFixtureUserOldLayoutZeroFeedSlot(t *testing.T) {
	data, _ := loadFixture(t, "user")
	// Remove holds_pass_seat and accesspass_pk, and replace feed_pks with the old 32-zero-byte
	// scalar slot.
	old := append([]byte{}, data[:len(data)-101]...)
	old = append(old, make([]byte, 32)...)

	var u serviceability.User
	serviceability.DeserializeUser(serviceability.NewByteReader(old), &u)

	assert.Empty(t, u.FeedPks)
	assert.Equal(t, [32]byte{}, u.AccessPassPubKey)
	assert.True(t, u.HoldsPassSeat)
}

// A pre-migration account (lacking the 8 trailing cap bytes) decodes with counts 0 and caps 1,
// matching the Rust program's TryFrom unwrap_or defaults.
func TestFixtureAccessPassLegacyCapDefaults(t *testing.T) {
	data, _ := loadFixture(t, "access_pass")
	legacy := data[:len(data)-8] // drop the four u16 cap fields

	var ap serviceability.AccessPass
	serviceability.DeserializeAccessPass(serviceability.NewByteReader(legacy), &ap)

	assert.Equal(t, uint16(0), ap.UnicastUserCount)
	assert.Equal(t, uint16(1), ap.MaxUnicastUsers)
	assert.Equal(t, uint16(0), ap.MulticastUserCount)
	assert.Equal(t, uint16(1), ap.MaxMulticastUsers)
}

func TestFixtureGlobalState(t *testing.T) {
	data, meta := loadFixture(t, "global_state")
	require.Equal(t, "GlobalState", meta.Name)
	require.Equal(t, uint8(serviceability.GlobalStateType), meta.AccountType)

	var gs serviceability.GlobalState
	serviceability.DeserializeGlobalState(serviceability.NewByteReader(data), &gs)

	assert.Equal(t, serviceability.GlobalStateType, gs.AccountType)
	assert.Equal(t, uint8(254), gs.BumpSeed)
	require.Len(t, gs.FoundationAllowlist, 1)
	assert.Equal(t, fixtureFieldValue(t, meta, "FoundationAllowlist0"), base58.Encode(gs.FoundationAllowlist[0][:]))
	assert.Equal(t, fixtureFieldValue(t, meta, "ActivatorAuthorityPk"), base58.Encode(gs.ActivatorAuthorityPK[:]))
	assert.Equal(t, fixtureFieldValue(t, meta, "SentinelAuthorityPk"), base58.Encode(gs.SentinelAuthorityPK[:]))
	assert.Equal(t, uint64(1000000000), gs.ContributorAirdropLamports)
	assert.Equal(t, uint64(50000), gs.UserAirdropLamports)
	assert.Equal(t, fixtureFieldValue(t, meta, "HealthOraclePk"), base58.Encode(gs.HealthOraclePK[:]))
	require.Len(t, gs.QAAllowlist, 1)
	assert.Equal(t, fixtureFieldValue(t, meta, "QaAllowlist0"), base58.Encode(gs.QAAllowlist[0][:]))
	assert.Equal(t, fixtureFieldValue(t, meta, "FeedAuthorityPk"), base58.Encode(gs.FeedAuthorityPK[:]))

	// ip_verifier_authority_pk is the trailing field; asserting it against the
	// fixture pins the field order as well as the value.
	assert.Equal(t, fixtureFieldValue(t, meta, "IpVerifierAuthorityPk"), base58.Encode(gs.IpVerifierAuthorityPK[:]))
}

// An account written before ip_verifier_authority_pk existed ends after
// feed_authority_pk. The absent field must read as the all-zero sentinel, which
// enforcement treats as "no verifier configured".
func TestFixtureGlobalStateLegacyNoIpVerifier(t *testing.T) {
	data, meta := loadFixture(t, "global_state")
	legacy := data[:len(data)-32] // drop ip_verifier_authority_pk

	var gs serviceability.GlobalState
	serviceability.DeserializeGlobalState(serviceability.NewByteReader(legacy), &gs)

	// Everything before the dropped field still decodes.
	assert.Equal(t, serviceability.GlobalStateType, gs.AccountType)
	assert.Equal(t, fixtureFieldValue(t, meta, "FeedAuthorityPk"), base58.Encode(gs.FeedAuthorityPK[:]))
	assert.Equal(t, [32]byte{}, gs.IpVerifierAuthorityPK)
}

func TestFixtureMulticastGroup(t *testing.T) {
	data, meta := loadFixture(t, "multicast_group")
	require.Equal(t, "MulticastGroup", meta.Name)

	var mg serviceability.MulticastGroup
	serviceability.DeserializeMulticastGroup(serviceability.NewByteReader(data), &mg)

	assert.Equal(t, fixtureFieldValue(t, meta, "Owner"), base58.Encode(mg.Owner[:]))
	assert.Equal(t, uint8(247), mg.BumpSeed)
	assert.Equal(t, fixtureFieldValue(t, meta, "TenantPk"), base58.Encode(mg.TenantPubKey[:]))
	assert.Equal(t, [4]uint8{239, 1, 1, 1}, mg.MulticastIp)
	assert.Equal(t, uint64(1000000000), mg.MaxBandwidth)
	assert.Equal(t, "demo", mg.Code)
	assert.Equal(t, uint32(2), mg.PublisherCount)
	assert.Equal(t, uint32(10), mg.SubscriberCount)
	assert.Equal(t, fixtureFieldValue(t, meta, "BondRef"), base58.Encode(mg.BondRef[:]))
	assert.True(t, mg.Private)
	assert.Equal(t, uint32(2), mg.MaxPublishers)
	assert.Equal(t, uint32(10), mg.MaxSubscribers)
	assert.Equal(t, uint32(3), mg.FeedCount)
	assert.Equal(t, uint8(3), mg.Autosubscribe)
}

// A group account from before the private flag has no flag, no caps, no feed count and no
// autosubscribe flag, so it is 14 bytes shorter. The decoder reads that account as a group that
// is not private and has no caps.
func TestFixtureMulticastGroupBeforePrivateCaps(t *testing.T) {
	data, meta := loadFixture(t, "multicast_group")
	old := data[:len(data)-14]

	var mg serviceability.MulticastGroup
	serviceability.DeserializeMulticastGroup(serviceability.NewByteReader(old), &mg)

	assert.Equal(t, fixtureFieldValue(t, meta, "BondRef"), base58.Encode(mg.BondRef[:]))
	assert.False(t, mg.Private)
	assert.Equal(t, uint32(0), mg.MaxPublishers)
	assert.Equal(t, uint32(0), mg.MaxSubscribers)
	assert.Equal(t, uint32(0), mg.FeedCount)
}

// A group account from before the feed count is 5 bytes shorter. The decoder reads its count as 0.
func TestFixtureMulticastGroupBeforeFeedCount(t *testing.T) {
	data, _ := loadFixture(t, "multicast_group")
	old := data[:len(data)-5]

	var mg serviceability.MulticastGroup
	serviceability.DeserializeMulticastGroup(serviceability.NewByteReader(old), &mg)

	assert.True(t, mg.Private)
	assert.Equal(t, uint32(10), mg.MaxSubscribers)
	assert.Equal(t, uint32(0), mg.FeedCount)
	assert.Equal(t, uint8(0), mg.Autosubscribe)
}

// A group account from before the autosubscribe flag is 1 byte shorter. The decoder reads the
// flag as 0, so connect joins no role of the group automatically.
func TestFixtureMulticastGroupBeforeAutosubscribe(t *testing.T) {
	data, _ := loadFixture(t, "multicast_group")
	old := data[:len(data)-1]

	var mg serviceability.MulticastGroup
	serviceability.DeserializeMulticastGroup(serviceability.NewByteReader(old), &mg)

	assert.Equal(t, uint32(3), mg.FeedCount)
	assert.Equal(t, uint8(0), mg.Autosubscribe)
}
