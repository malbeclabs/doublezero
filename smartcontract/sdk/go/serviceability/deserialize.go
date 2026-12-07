package serviceability

import (
	"fmt"
	"log"
)

func DeserializeGlobalState(reader *ByteReader, gs *GlobalState) {
	gs.AccountType = AccountType(reader.ReadU8())
	gs.BumpSeed = reader.ReadU8()
	gs.AccountIndex = reader.ReadU128()
	gs.FoundationAllowlist = reader.ReadPubkeySlice()
	_ = reader.ReadPubkeySlice() // deprecated device_allowlist
	_ = reader.ReadPubkeySlice() // deprecated user_allowlist
	gs.ActivatorAuthorityPK = reader.ReadPubkey()
	gs.SentinelAuthorityPK = reader.ReadPubkey()
	gs.ContributorAirdropLamports = reader.ReadU64()
	gs.UserAirdropLamports = reader.ReadU64()
	gs.HealthOraclePK = reader.ReadPubkey()
	gs.QAAllowlist = reader.ReadPubkeySlice()
	gs.FeatureFlags = reader.ReadU128()
	gs.FeedAuthorityPK = reader.ReadPubkey()
	// Absent on accounts written before the field existed; ReadPubkey yields the
	// all-zero key at EOF, matching the program's Pubkey::default() sentinel.
	gs.IpVerifierAuthorityPK = reader.ReadPubkey()
}

func DeserializeGlobalConfig(reader *ByteReader, cfg *GlobalConfig) {
	cfg.AccountType = AccountType(reader.ReadU8())
	cfg.Owner = reader.ReadPubkey()
	cfg.BumpSeed = reader.ReadU8()
	cfg.LocalASN = reader.ReadU32()
	cfg.RemoteASN = reader.ReadU32()
	cfg.DeviceTunnelBlock = reader.ReadNetworkV4()
	cfg.UserTunnelBlock = reader.ReadNetworkV4()
	cfg.MulticastGroupBlock = reader.ReadNetworkV4()
	cfg.NextBGPCommunity = reader.ReadU16()
	cfg.MulticastPublisherBlock = reader.ReadNetworkV4()
}

// DeserializeConfig is a backward-compatible alias for DeserializeGlobalConfig.
func DeserializeConfig(reader *ByteReader, cfg *GlobalConfig) {
	DeserializeGlobalConfig(reader, cfg)
}

func DeserializeLocation(reader *ByteReader, loc *Location) {
	loc.AccountType = AccountType(reader.ReadU8())
	loc.Owner = reader.ReadPubkey()
	loc.Index = reader.ReadU128()
	loc.BumpSeed = reader.ReadU8()
	loc.Lat = reader.ReadF64()
	loc.Lng = reader.ReadF64()
	loc.LocId = reader.ReadU32()
	loc.Status = LocationStatus(reader.ReadU8())
	loc.Code = reader.ReadString()
	loc.Name = reader.ReadString()
	loc.Country = reader.ReadString()
	loc.ReferenceCount = reader.ReadU32()
}

func DeserializeExchange(reader *ByteReader, exchange *Exchange) {
	exchange.AccountType = AccountType(reader.ReadU8())
	exchange.Owner = reader.ReadPubkey()
	exchange.Index = reader.ReadU128()
	exchange.BumpSeed = reader.ReadU8()
	exchange.Lat = reader.ReadF64()
	exchange.Lng = reader.ReadF64()
	exchange.BgpCommunity = reader.ReadU16()
	_ = reader.ReadU16() // unused padding
	exchange.Status = ExchangeStatus(reader.ReadU8())
	exchange.Code = reader.ReadString()
	exchange.Name = reader.ReadString()
	exchange.ReferenceCount = reader.ReadU32()
	exchange.Device1PK = reader.ReadPubkey()
	exchange.Device2PK = reader.ReadPubkey()
}

func DeserializeContributor(reader *ByteReader, contributor *Contributor) {
	contributor.AccountType = AccountType(reader.ReadU8())
	contributor.Owner = reader.ReadPubkey()
	contributor.Index = reader.ReadU128()
	contributor.BumpSeed = reader.ReadU8()
	contributor.Status = ContributorStatus(reader.ReadU8())
	contributor.Code = reader.ReadString()
	contributor.ReferenceCount = reader.ReadU32()
	contributor.OpsManagerPK = reader.ReadPubkey()
}

// DeserializeInterface reads an on-chain Interface account from reader.
//
// Interface version history (discriminant byte):
//
//	0 — V1: original format (no CYOA/DIA/Bandwidth fields)
//	1 — V2: adds CYOA, DIA, Bandwidth, Cir, Mtu, RoutingMode
//	2 — reserved, never written
//	3 — V3 (legacy): V2 body + a flex_algo_node_segments vec. No longer
//	    written, but pre-existing on-chain accounts still contain V3 entries
//	    in the legacy slot. We consume the bytes and surface as V2 — segments
//	    live in the trailing forward-compat interfaces vec on Device.
//
// The on-chain Device serializer projects the legacy deprecated_interfaces slot as V2
// (per #3653). flex_algo_node_segments lives only in the trailing forward-compat
// interfaces vec on Device (read via DeserializeInterfaceSized), not in this slot.
func DeserializeInterface(reader *ByteReader, iface *Interface) {
	iface.Version = reader.ReadU8()

	switch iface.Version {
	case 0: // V1
		DeserializeInterfaceV1(reader, iface)
	case 1, 2: // V2
		DeserializeInterfaceV2(reader, iface)
	case 3: // legacy V3 — consume V2 body + drop segments
		DeserializeInterfaceV2(reader, iface)
		segCount := reader.ReadU32()
		for i := uint32(0); i < segCount; i++ {
			_ = reader.ReadPubkey()
			_ = reader.ReadU16()
		}
	default:
		log.Println("DeserializeInterface: Unsupported interface version", iface.Version)
	}
}

func DeserializeInterfaceV1(reader *ByteReader, iface *Interface) {
	iface.Status = InterfaceStatus(reader.ReadU8())
	iface.Name = reader.ReadString()
	iface.InterfaceType = InterfaceType(reader.ReadU8())
	iface.LoopbackType = LoopbackType(reader.ReadU8())
	iface.VlanId = reader.ReadU16()
	iface.IpNet = reader.ReadNetworkV4()
	iface.NodeSegmentIdx = reader.ReadU16()
	iface.UserTunnelEndpoint = (reader.ReadU8() != 0)
}

func DeserializeInterfaceV2(reader *ByteReader, iface *Interface) {
	iface.Status = InterfaceStatus(reader.ReadU8())
	iface.Name = reader.ReadString()
	iface.InterfaceType = InterfaceType(reader.ReadU8())
	iface.InterfaceCYOA = InterfaceCYOA(reader.ReadU8())
	iface.InterfaceDIA = InterfaceDIA(reader.ReadU8())
	iface.LoopbackType = LoopbackType(reader.ReadU8())
	iface.Bandwidth = reader.ReadU64()
	iface.Cir = reader.ReadU64()
	iface.Mtu = reader.ReadU16()
	iface.RoutingMode = RoutingMode(reader.ReadU8())
	iface.VlanId = reader.ReadU16()
	iface.IpNet = reader.ReadNetworkV4()
	iface.NodeSegmentIdx = reader.ReadU16()
	iface.UserTunnelEndpoint = (reader.ReadU8() != 0)
}

// DeserializeInterfaceSized reads a single size-prefixed Interface element.
//
// Wire format: u16 size + u8 version + body, where size includes the 3-byte prefix.
// Forward-compat readers always advance the cursor to start+size after reading the
// known body fields, so unknown future versions are skipped in O(1).
func DeserializeInterfaceSized(reader *ByteReader, iface *Interface) {
	start := reader.GetOffset()
	iface.Size = reader.ReadU16()
	iface.Version = reader.ReadU8()

	// Body fields (current schema, version 4): same order as InterfaceV2, plus a
	// trailing flex_algo_node_segments vec.
	iface.Status = InterfaceStatus(reader.ReadU8())
	iface.Name = reader.ReadString()
	iface.InterfaceType = InterfaceType(reader.ReadU8())
	iface.InterfaceCYOA = InterfaceCYOA(reader.ReadU8())
	iface.InterfaceDIA = InterfaceDIA(reader.ReadU8())
	iface.LoopbackType = LoopbackType(reader.ReadU8())
	iface.Bandwidth = reader.ReadU64()
	iface.Cir = reader.ReadU64()
	iface.Mtu = reader.ReadU16()
	iface.RoutingMode = RoutingMode(reader.ReadU8())
	iface.VlanId = reader.ReadU16()
	iface.IpNet = reader.ReadNetworkV4()
	iface.NodeSegmentIdx = reader.ReadU16()
	iface.UserTunnelEndpoint = (reader.ReadU8() != 0)
	segCount := reader.ReadU32()
	iface.FlexAlgoNodeSegments = make([]FlexAlgoNodeSegment, 0, segCount)
	for i := uint32(0); i < segCount; i++ {
		// Defensive guard against garbage segCount when the body is shorter than
		// expected (e.g. older size-prefixed encoding without flex segments).
		if reader.Remaining() < 34 { // 32 (pubkey) + 2 (u16)
			break
		}
		iface.FlexAlgoNodeSegments = append(iface.FlexAlgoNodeSegments, FlexAlgoNodeSegment{
			Topology:       reader.ReadPubkey(),
			NodeSegmentIdx: reader.ReadU16(),
		})
	}

	// Advance to start+size regardless of how many body bytes we consumed.
	target := start + int(iface.Size)
	if cur := reader.GetOffset(); cur < target {
		reader.Skip(target - cur)
	}
}

func DeserializeDevice(reader *ByteReader, dev *Device) {
	dev.AccountType = AccountType(reader.ReadU8())
	dev.Owner = reader.ReadPubkey()
	dev.Index = reader.ReadU128()
	dev.BumpSeed = reader.ReadU8()
	dev.LocationPubKey = reader.ReadPubkey()
	dev.ExchangePubKey = reader.ReadPubkey()
	dev.DeviceType = DeviceDeviceType(reader.ReadU8())
	dev.PublicIp = reader.ReadIPv4()
	dev.Status = DeviceStatus(reader.ReadU8())
	dev.Code = reader.ReadString()
	dev.DzPrefixes = reader.ReadNetworkV4Slice()
	dev.MetricsPublisherPubKey = reader.ReadPubkey()
	dev.ContributorPubKey = reader.ReadPubkey()
	dev.MgmtVrf = reader.ReadString()
	dev.DeprecatedInterfaces = make([]Interface, 0)
	length := reader.ReadU32()
	if length > 0 && (length*18) > reader.Remaining() {
		log.Println("DeserializeDevice: Not enough data for interfaces (# of interfaces = ", length, ")")
		dev.DeserializeError = fmt.Errorf(
			"DeserializeDevice: %d interfaces need at least %d bytes, %d remain",
			length, length*18, reader.Remaining(),
		)
		return
	}
	for i := uint32(0); i < length; i++ {
		var iface Interface
		DeserializeInterface(reader, &iface)
		dev.DeprecatedInterfaces = append(dev.DeprecatedInterfaces, iface)
	}
	dev.ReferenceCount = reader.ReadU32()
	dev.UsersCount = reader.ReadU16()
	dev.MaxUsers = reader.ReadU16()
	dev.DeviceHealth = DeviceHealth(reader.ReadU8())
	dev.DeviceDesiredStatus = DeviceDesiredStatus(reader.ReadU8())
	dev.UnicastUsersCount = reader.ReadU16()
	dev.MulticastSubscribersCount = reader.ReadU16()
	dev.MaxUnicastUsers = reader.ReadU16()
	dev.MaxMulticastSubscribers = reader.ReadU16()
	dev.ReservedSeats = reader.ReadU16()
	dev.MulticastPublishersCount = reader.ReadU16()
	dev.MaxMulticastPublishers = reader.ReadU16()

	// Trailing interfaces vec (size-prefixed). Empty trailing => rebuild from deprecated_interfaces.
	// Length mismatch => surface via dev.DeserializeError without aborting earlier fields.
	if reader.Remaining() == 0 {
		dev.Interfaces = make([]Interface, len(dev.DeprecatedInterfaces))
		for i, legacy := range dev.DeprecatedInterfaces {
			ni := legacy
			ni.Version = CurrentInterfaceVersion
			ni.Size = 0
			dev.Interfaces[i] = ni
		}
	} else {
		newLen := reader.ReadU32()
		if int(newLen) != len(dev.DeprecatedInterfaces) {
			dev.DeserializeError = fmt.Errorf(
				"DeserializeDevice: interfaces length %d != deprecated_interfaces length %d",
				newLen, len(dev.DeprecatedInterfaces),
			)
			return
		}
		dev.Interfaces = make([]Interface, newLen)
		for i := uint32(0); i < newLen; i++ {
			DeserializeInterfaceSized(reader, &dev.Interfaces[i])
		}
	}
	// Agent IP follows the trailing interfaces vec. Absent (zero) on older accounts.
	dev.AgentIp = reader.ReadIPv4()
	// Note: dev.PubKey is set separately in client.go after deserialization
}

func DeserializeLink(reader *ByteReader, link *Link) {
	link.AccountType = AccountType(reader.ReadU8())
	link.Owner = reader.ReadPubkey()
	link.Index = reader.ReadU128()
	link.BumpSeed = reader.ReadU8()
	link.SideAPubKey = reader.ReadPubkey()
	link.SideZPubKey = reader.ReadPubkey()
	link.LinkType = LinkLinkType(reader.ReadU8())
	link.Bandwidth = reader.ReadU64()
	link.Mtu = reader.ReadU32()
	link.DelayNs = reader.ReadU64()
	link.JitterNs = reader.ReadU64()
	link.TunnelId = reader.ReadU16()
	link.TunnelNet = reader.ReadNetworkV4()
	link.Status = LinkStatus(reader.ReadU8())
	link.Code = reader.ReadString()
	link.ContributorPubKey = reader.ReadPubkey()
	link.SideAIfaceName = reader.ReadString()
	link.SideZIfaceName = reader.ReadString()
	link.DelayOverrideNs = reader.ReadU64()
	link.LinkHealth = LinkHealth(reader.ReadU8())
	link.LinkDesiredStatus = LinkDesiredStatus(reader.ReadU8())
	link.LinkTopologies = reader.ReadPubkeySlice()
	link.LinkFlags = reader.ReadU32()
}

func DeserializeUser(reader *ByteReader, user *User) {
	user.AccountType = AccountType(reader.ReadU8())
	user.Owner = reader.ReadPubkey()
	user.Index = reader.ReadU128()
	user.BumpSeed = reader.ReadU8()
	user.UserType = UserUserType(reader.ReadU8())
	user.TenantPubKey = reader.ReadPubkey()
	user.DevicePubKey = reader.ReadPubkey()
	user.CyoaType = CyoaType(reader.ReadU8())
	user.ClientIp = reader.ReadIPv4()
	user.DzIp = reader.ReadIPv4()
	user.TunnelId = reader.ReadU16()
	user.TunnelNet = reader.ReadNetworkV4()
	user.Status = UserStatus(reader.ReadU8())
	user.Publishers = reader.ReadPubkeySlice()
	user.Subscribers = reader.ReadPubkeySlice()
	user.ValidatorPubKey = reader.ReadPubkey()
	user.TunnelEndpoint = reader.ReadIPv4()
	user.TunnelFlags = reader.ReadU8()
	user.BgpStatus = reader.ReadU8()
	user.LastBgpUpAt = reader.ReadU64()
	user.LastBgpReportedAt = reader.ReadU64()
	// ReadU64 returns 0 on EOF, so old accounts that predate BgpRttNs deserialize
	// with the field defaulted to 0 — matches the Rust append-only contract.
	user.BgpRttNs = reader.ReadU64()
	// FeedPks occupies the former scalar feed_pk slot, which was never written with a real feed on
	// any cluster: accounts from the old layout carry 32 zero bytes here, which read as an empty
	// slice (the 28 leftover zero bytes are ignored as trailing data). ReadPubkeySlice returns nil
	// on EOF, so accounts predating the slot deserialize with the field absent — len 0 either way.
	user.FeedPks = reader.ReadPubkeySlice()
	// When fewer than 32 bytes remain, the program skips the rest of the account. It then reads
	// holds_pass_seat as true. An account in the old feed_pk layout ends with 28 zero bytes here.
	user.HoldsPassSeat = true
	if reader.Remaining() >= 32 {
		user.AccessPassPubKey = reader.ReadPubkey()
		if reader.Remaining() >= 1 {
			user.HoldsPassSeat = reader.ReadU8() != 0
		}
	}
	// Note: user.PubKey is set separately in client.go after deserialization
}

func DeserializeMulticastGroup(reader *ByteReader, mg *MulticastGroup) {
	mg.AccountType = AccountType(reader.ReadU8())
	mg.Owner = reader.ReadPubkey()
	mg.Index = reader.ReadU128()
	mg.BumpSeed = reader.ReadU8()
	mg.TenantPubKey = reader.ReadPubkey()
	mg.MulticastIp = reader.ReadIPv4()
	mg.MaxBandwidth = reader.ReadU64()
	mg.Status = MulticastGroupStatus(reader.ReadU8())
	mg.Code = reader.ReadString()
	mg.PublisherCount = reader.ReadU32()
	mg.SubscriberCount = reader.ReadU32()
	// Zero for a group an admin created, and for any group created before the field existed:
	// ReadPubkey returns zero bytes at EOF.
	mg.BondRef = reader.ReadPubkey()
	mg.Private = reader.ReadU8() != 0
	mg.MaxPublishers = reader.ReadU32()
	mg.MaxSubscribers = reader.ReadU32()
	mg.FeedCount = reader.ReadU32()
	mg.Autosubscribe = reader.ReadU8()
}

func DeserializeTenant(reader *ByteReader, tenant *Tenant) {
	tenant.AccountType = AccountType(reader.ReadU8())
	tenant.Owner = reader.ReadPubkey()
	tenant.BumpSeed = reader.ReadU8()
	tenant.Code = reader.ReadString()
	tenant.VrfId = reader.ReadU16()
	tenant.ReferenceCount = reader.ReadU32()
	tenant.Administrators = reader.ReadPubkeySlice()
	tenant.PaymentStatus = TenantPaymentStatus(reader.ReadU8())
	tenant.TokenAccount = reader.ReadPubkey()
	tenant.MetroRouting = (reader.ReadU8() != 0)
	tenant.RouteLiveness = (reader.ReadU8() != 0)
	tenant.BillingDiscriminant = reader.ReadU8()
	tenant.BillingRate = reader.ReadU64()
	tenant.BillingLastDeductionDzEpoch = reader.ReadU64()
	tenant.IncludeTopologies = reader.ReadPubkeySlice()
	// Note: tenant.PubKey is set separately in client.go after deserialization
}

func DeserializeProgramConfig(reader *ByteReader, pc *ProgramConfig) {
	pc.AccountType = AccountType(reader.ReadU8())
	pc.BumpSeed = reader.ReadU8()
	DeserializeProgramVersion(reader, &pc.Version)
	DeserializeProgramVersion(reader, &pc.MinCompatVersion)
}

func DeserializeProgramVersion(reader *ByteReader, pv *ProgramVersion) {
	pv.Major = reader.ReadU32()
	pv.Minor = reader.ReadU32()
	pv.Patch = reader.ReadU32()
}

func DeserializeAccessPass(reader *ByteReader, ap *AccessPass) {
	ap.AccountType = AccountType(reader.ReadU8())
	ap.Owner = reader.ReadPubkey()
	ap.BumpSeed = reader.ReadU8()
	// AccessPassType is a Borsh enum: 1-byte discriminant + optional data.
	ap.AccessPassTypeTag = AccessPassTypeTag(reader.ReadU8())
	switch ap.AccessPassTypeTag {
	case AccessPassTypeSolanaValidator, AccessPassTypeSolanaRPC:
		// SolanaValidator and SolanaRPC carry an associated pubkey.
		ap.AssociatedPubkey = reader.ReadPubkey()
	case AccessPassTypeOthers:
		// Others carries two strings (type_name, key).
		ap.OthersTypeName = reader.ReadString()
		ap.OthersKey = reader.ReadString()
	case AccessPassTypeEdgeSeat:
		// EdgeSeat carries a borsh Vec<FeedSeat>: u32 count, then each FeedSeat is 52 bytes:
		// feed_key (32) + max_users (u8) + max_future_users (u8) + current_users (u8) +
		// anniversary_day (u8) + window_end (i64) + terminates_at (i64).
		count := reader.ReadU32()
		// Divide rather than multiply so a huge count can't overflow the uint32 bound check
		// (count*52 could wrap); the program caps feeds well below this, so it's defensive only.
		if count > 0 && count <= reader.Remaining()/52 {
			ap.FeedSeats = make([]FeedSeat, count)
			for i := uint32(0); i < count; i++ {
				ap.FeedSeats[i] = FeedSeat{
					FeedKey:        reader.ReadPubkey(),
					MaxUsers:       reader.ReadU8(),
					MaxFutureUsers: reader.ReadU8(),
					CurrentUsers:   reader.ReadU8(),
					AnniversaryDay: reader.ReadU8(),
					WindowEnd:      reader.ReadI64(),
					TerminatesAt:   reader.ReadI64(),
				}
			}
		}
	}
	// Prepaid carries no associated data.
	ap.ClientIp = reader.ReadIPv4()
	ap.UserPayer = reader.ReadPubkey()
	ap.LastAccessEpoch = reader.ReadU64()
	ap.ConnectionCount = reader.ReadU16()
	ap.Status = AccessPassStatus(reader.ReadU8())
	ap.MGroupPubAllowlist = reader.ReadPubkeySlice()
	ap.MGroupSubAllowlist = reader.ReadPubkeySlice()
	ap.Flags = reader.ReadU8()
	ap.TenantAllowlist = reader.ReadPubkeySlice()
	ap.UnicastUserCount = reader.ReadU16()
	// Caps default to 1 when absent (pre-migration accounts), matching the program's unwrap_or(1).
	ap.MaxUnicastUsers = reader.ReadU16OrDefault(1)
	ap.MulticastUserCount = reader.ReadU16()
	ap.MaxMulticastUsers = reader.ReadU16OrDefault(1)
}

// ResourceExtension binary layout (from Rust):
// Header (84 bytes for IP allocator, 83 bytes for ID allocator):
//
//	[0]       account_type (u8) = 12
//	[1-32]    owner (Pubkey/[32]byte)
//	[33]      bump_seed (u8)
//	[34-65]   associated_with (Pubkey/[32]byte)
//	[66]      allocator discriminant (u8): 0=Ip, 1=Id
//	For Ip allocator (17 bytes):
//	  [67-71]   base_net IP (4 bytes)
//	  [72]      base_net prefix (1 byte)
//	  [73-80]   first_free_index (u64/usize)
//	For Id allocator (12 bytes):
//	  [67-68]   range_start (u16)
//	  [69-70]   range_end (u16)
//	  [71-78]   first_free_index (u64/usize)
//
// Bitmap starts at offset 88 (aligned to 8 bytes)
const resourceExtensionBitmapOffset = 88

func DeserializeResourceExtension(reader *ByteReader, ext *ResourceExtension) {
	ext.AccountType = AccountType(reader.ReadU8())
	ext.Owner = reader.ReadPubkey()
	ext.BumpSeed = reader.ReadU8()
	ext.AssociatedWith = reader.ReadPubkey()

	// Read allocator discriminant
	allocatorType := AllocatorType(reader.ReadU8())
	ext.Allocator.Type = allocatorType

	switch allocatorType {
	case AllocatorTypeIp:
		ext.Allocator.IpAllocator = &IpAllocator{
			BaseNet:        reader.ReadNetworkV4(),
			FirstFreeIndex: reader.ReadU64(),
		}
	case AllocatorTypeId:
		ext.Allocator.IdAllocator = &IdAllocator{
			RangeStart:     reader.ReadU16(),
			RangeEnd:       reader.ReadU16(),
			FirstFreeIndex: reader.ReadU64(),
		}
	default:
		log.Println("DeserializeResourceExtension: Unknown allocator type", allocatorType)
		return
	}

	// Skip to bitmap offset (header is padded to 88 bytes for alignment)
	currentOffset := reader.GetOffset()
	if currentOffset < resourceExtensionBitmapOffset {
		reader.Skip(resourceExtensionBitmapOffset - currentOffset)
	}

	// Read remaining bytes as storage bitmap
	remaining := int(reader.Remaining())
	if remaining > 0 {
		ext.Storage = reader.ReadBytes(remaining)
	}
}

func DeserializePermission(reader *ByteReader, perm *Permission) {
	perm.AccountType = AccountType(reader.ReadU8())
	perm.Owner = reader.ReadPubkey()
	perm.BumpSeed = reader.ReadU8()
	perm.Status = PermissionStatus(reader.ReadU8())
	perm.UserPayer = reader.ReadPubkey()
	perm.PermissionsLo = reader.ReadU64() // bits 0-63 (low u64 of u128)
	perm.PermissionsHi = reader.ReadU64() // bits 64-127 (high u64 of u128)
}

func DeserializeTopologyInfo(reader *ByteReader, t *TopologyInfo) {
	t.AccountType = AccountType(reader.ReadU8())
	t.Owner = reader.ReadPubkey()
	t.BumpSeed = reader.ReadU8()
	t.Name = reader.ReadString()
	t.AdminGroupBit = reader.ReadU8()
	t.FlexAlgoNumber = reader.ReadU8()
	t.Constraint = TopologyConstraint(reader.ReadU8())
	t.ReferenceCount = reader.ReadU32()
	// Note: t.PubKey is set from the account address in client.go after deserialization
}

func DeserializeFeed(reader *ByteReader, feed *Feed) {
	feed.AccountType = AccountType(reader.ReadU8())
	feed.Owner = reader.ReadPubkey()
	feed.BumpSeed = reader.ReadU8()
	feed.Code = reader.ReadString()
	feed.Name = reader.ReadString()
	// A feed serves one metro: an exchange pubkey followed by a borsh Vec<Pubkey> of joinable
	// groups.
	feed.Exchange = reader.ReadPubkey()
	feed.Groups = reader.ReadPubkeySlice()
	hasRfc29Tail := reader.Remaining() > 0
	feed.Builder = reader.ReadPubkey()
	feed.BondRef = reader.ReadPubkey()
	feed.SpecId = reader.ReadString()
	if slaHash := reader.ReadBytes(32); len(slaHash) == 32 {
		copy(feed.SlaHash[:], slaHash)
	}
	feed.CommittedRateBitsPerSec = reader.ReadU64()
	if hasRfc29Tail {
		feed.Status = FeedStatus(reader.ReadU8())
	} else {
		feed.Status = FeedStatusActive
	}
	feed.HaltedBy = reader.ReadPubkey()
	feed.RetiresAt = reader.ReadI64()
	feed.FeedChain = FeedChain(reader.ReadU8())
	// Note: feed.PubKey is set from the account address in client.go after deserialization
}
