"""On-chain account data structures for the serviceability program.

Binary layout uses Borsh serialization with a 1-byte AccountType discriminator
as the first byte. Deserialization uses cursor-based DefensiveReader from
borsh_incremental which returns defaults on missing data.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from enum import IntEnum

from borsh_incremental import DefensiveReader
from solders.pubkey import Pubkey  # type: ignore[import-untyped]


def _read_pubkey(r: DefensiveReader) -> Pubkey:
    return Pubkey.from_bytes(r.read_pubkey_raw())


def _read_pubkey_vec(r: DefensiveReader) -> list[Pubkey]:
    raw = r.read_pubkey_raw_vec()
    return [Pubkey.from_bytes(b) for b in raw]


def _read_i64(r: DefensiveReader) -> int:
    """Read a borsh i64 (the reader only exposes unsigned reads, so reinterpret the sign bit)."""
    v = r.read_u64()
    return v - (1 << 64) if v >= (1 << 63) else v


# ---------------------------------------------------------------------------
# Account type discriminants
# ---------------------------------------------------------------------------


class AccountTypeEnum(IntEnum):
    GLOBAL_STATE = 1
    GLOBAL_CONFIG = 2
    LOCATION = 3
    EXCHANGE = 4
    DEVICE = 5
    LINK = 6
    USER = 7
    MULTICAST_GROUP = 8
    PROGRAM_CONFIG = 9
    CONTRIBUTOR = 10
    ACCESS_PASS = 11
    TENANT = 13
    PERMISSION = 15
    TOPOLOGY = 16
    FEED = 18


# ---------------------------------------------------------------------------
# Status / type enums
# ---------------------------------------------------------------------------


class LocationStatus(IntEnum):
    PENDING_DEPRECATED = 0  # deprecated; unreachable for new accounts
    ACTIVATED = 1
    SUSPENDED = 2

    def __str__(self) -> str:
        _names = {0: "pending (deprecated)", 1: "activated", 2: "suspended"}
        return _names.get(self.value, "unknown")


class ExchangeStatus(IntEnum):
    PENDING_DEPRECATED = 0  # deprecated; unreachable for new accounts
    ACTIVATED = 1
    SUSPENDED = 2

    def __str__(self) -> str:
        _names = {0: "pending (deprecated)", 1: "activated", 2: "suspended"}
        return _names.get(self.value, "unknown")


class DeviceDeviceType(IntEnum):
    HYBRID = 0
    TRANSIT = 1
    EDGE = 2

    def __str__(self) -> str:
        _names = {0: "hybrid", 1: "transit", 2: "edge"}
        return _names.get(self.value, "unknown")


class DeviceStatus(IntEnum):
    PENDING_DEPRECATED = 0  # deprecated; unreachable for new accounts
    ACTIVATED = 1
    DELETING = 2
    REJECTED_DEPRECATED = 3  # deprecated; unreachable for new accounts
    DRAINED = 4
    DEVICE_PROVISIONING = 5
    LINK_PROVISIONING = 6

    def __str__(self) -> str:
        _names = {
            0: "pending (deprecated)",
            1: "activated",
            2: "deleting",
            3: "rejected (deprecated)",
            4: "drained",
            5: "device-provisioning",
            6: "link-provisioning",
        }
        return _names.get(self.value, "unknown")


class DeviceHealth(IntEnum):
    UNKNOWN = 0
    PENDING = 1
    READY_FOR_LINKS = 2
    READY_FOR_USERS = 3
    IMPAIRED = 4

    def __str__(self) -> str:
        _names = {
            0: "unknown",
            1: "pending",
            2: "ready_for_links",
            3: "ready_for_users",
            4: "impaired",
        }
        return _names.get(self.value, "unknown")


class DeviceDesiredStatus(IntEnum):
    PENDING = 0
    ACTIVATED = 1
    DRAINED = 6

    def __str__(self) -> str:
        _names = {0: "pending", 1: "activated", 6: "drained"}
        return _names.get(self.value, "unknown")


class InterfaceStatus(IntEnum):
    INVALID = 0
    UNMANAGED = 1
    PENDING = 2
    ACTIVATED = 3
    DELETING = 4
    REJECTING = 5
    UNLINKED = 6

    def __str__(self) -> str:
        _names = {
            0: "invalid",
            1: "unmanaged",
            2: "pending",
            3: "activated",
            4: "deleting",
            5: "rejecting",
            6: "unlinked",
        }
        return _names.get(self.value, "unknown")


class InterfaceType(IntEnum):
    INVALID = 0
    LOOPBACK = 1
    PHYSICAL = 2

    def __str__(self) -> str:
        _names = {0: "invalid", 1: "loopback", 2: "physical"}
        return _names.get(self.value, "unknown")


class LoopbackType(IntEnum):
    NONE = 0
    VPNV4 = 1
    IPV4 = 2
    PIM_RP_ADDR = 3
    RESERVED = 4

    def __str__(self) -> str:
        _names = {0: "none", 1: "vpnv4", 2: "ipv4", 3: "pim_rp_addr", 4: "reserved"}
        return _names.get(self.value, "unknown")


class InterfaceCYOA(IntEnum):
    NONE = 0
    GRE_OVER_DIA = 1
    GRE_OVER_FABRIC = 2
    GRE_OVER_PRIVATE_PEER = 3
    GRE_OVER_PUBLIC_PEER = 4
    GRE_OVER_CABLE = 5

    def __str__(self) -> str:
        _names = {
            0: "none",
            1: "gre_over_dia",
            2: "gre_over_fabric",
            3: "gre_over_private_peering",
            4: "gre_over_public_peering",
            5: "gre_over_cable",
        }
        return _names.get(self.value, "unknown")


class InterfaceDIA(IntEnum):
    NONE = 0
    DIA = 1

    def __str__(self) -> str:
        _names = {0: "none", 1: "dia"}
        return _names.get(self.value, "unknown")


class RoutingMode(IntEnum):
    STATIC = 0
    BGP = 1

    def __str__(self) -> str:
        _names = {0: "static", 1: "bgp"}
        return _names.get(self.value, "unknown")


class LinkLinkType(IntEnum):
    WAN = 1
    DZX = 127

    def __str__(self) -> str:
        _names = {1: "WAN", 127: "DZX"}
        return _names.get(self.value, "")


class LinkStatus(IntEnum):
    PENDING_DEPRECATED = 0  # deprecated; unreachable for new accounts
    ACTIVATED = 1
    DELETING = 3
    REJECTED_DEPRECATED = 4  # deprecated; unreachable for new accounts
    REQUESTED = 5
    HARD_DRAINED = 6
    SOFT_DRAINED = 7
    PROVISIONING = 8

    def __str__(self) -> str:
        _names = {
            0: "pending (deprecated)",
            1: "activated",
            3: "deleting",
            4: "rejected (deprecated)",
            5: "requested",
            6: "hard-drained",
            7: "soft-drained",
            8: "provisioning",
        }
        return _names.get(self.value, "unknown")


class LinkHealth(IntEnum):
    UNKNOWN = 0
    PENDING = 1
    READY_FOR_SERVICE = 2
    IMPAIRED = 3

    def __str__(self) -> str:
        _names = {0: "unknown", 1: "pending", 2: "ready_for_service", 3: "impaired"}
        return _names.get(self.value, "unknown")


class LinkDesiredStatus(IntEnum):
    PENDING = 0
    ACTIVATED = 1
    HARD_DRAINED = 6
    SOFT_DRAINED = 7

    def __str__(self) -> str:
        _names = {0: "pending", 1: "activated", 6: "hard-drained", 7: "soft-drained"}
        return _names.get(self.value, "unknown")


class ContributorStatus(IntEnum):
    NONE = 0
    ACTIVATED = 1
    SUSPENDED = 2
    DELETING = 3

    def __str__(self) -> str:
        _names = {0: "none", 1: "activated", 2: "suspended", 3: "deleting"}
        return _names.get(self.value, "unknown")


class UserUserType(IntEnum):
    IBRL = 0
    IBRL_WITH_ALLOC_IP = 1
    EDGE_FILTERING = 2
    MULTICAST = 3

    def __str__(self) -> str:
        _names = {
            0: "ibrl",
            1: "ibrl_with_allocated_ip",
            2: "edge_filtering",
            3: "multicast",
        }
        return _names.get(self.value, "unknown")


class CyoaType(IntEnum):
    NONE = 0
    GRE_OVER_DIA = 1
    GRE_OVER_FABRIC = 2
    GRE_OVER_PRIVATE_PEER = 3
    GRE_OVER_PUBLIC_PEER = 4
    GRE_OVER_CABLE = 5

    def __str__(self) -> str:
        _names = {
            0: "none",
            1: "gre_over_dia",
            2: "gre_over_fabric",
            3: "gre_over_private_peering",
            4: "gre_over_public_peering",
            5: "gre_over_cable",
        }
        return _names.get(self.value, "unknown")


class UserStatus(IntEnum):
    PENDING_DEPRECATED = 0  # deprecated; unreachable for new accounts
    ACTIVATED = 1
    DELETING = 3
    REJECTED_DEPRECATED = 4  # deprecated; unreachable for new accounts
    PENDING_BAN_DEPRECATED = 5  # deprecated
    BANNED = 6
    UPDATING_DEPRECATED = 7  # deprecated intermediate state
    OUT_OF_CREDITS = 8

    def __str__(self) -> str:
        _names = {
            0: "pending (deprecated)",
            1: "activated",
            3: "deleting",
            4: "rejected (deprecated)",
            5: "pending_ban (deprecated)",
            6: "banned",
            7: "updating (deprecated)",
            8: "out_of_credits",
        }
        return _names.get(self.value, "unknown")


class BGPStatus(IntEnum):
    UNKNOWN = 0
    UP = 1
    DOWN = 2

    def __str__(self) -> str:
        _names = {0: "unknown", 1: "up", 2: "down"}
        return _names.get(self.value, "unknown")


class MulticastGroupStatus(IntEnum):
    PENDING_DEPRECATED = 0  # deprecated; unreachable for new accounts
    ACTIVATED = 1
    SUSPENDED = 2
    DELETING = 3
    REJECTED_DEPRECATED = 4  # deprecated; unreachable for new accounts

    def __str__(self) -> str:
        _names = {
            0: "pending (deprecated)",
            1: "activated",
            2: "suspended",
            3: "deleting",
            4: "rejected (deprecated)",
        }
        return _names.get(self.value, "unknown")


class AccessPassTypeTag(IntEnum):
    PREPAID = 0
    SOLANA_VALIDATOR = 1
    SOLANA_RPC = 2
    OTHERS = 3
    EDGE_SEAT = 4

    def __str__(self) -> str:
        _names = {
            0: "prepaid",
            1: "solana_validator",
            2: "solana_rpc",
            3: "others",
            4: "edge_seat",
        }
        return _names.get(self.value, "unknown")


class AccessPassStatus(IntEnum):
    REQUESTED = 0
    CONNECTED = 1
    DISCONNECTED = 2
    EXPIRED_DEPRECATED = 3  # deprecated; epoch expiry no longer demotes access passes

    def __str__(self) -> str:
        _names = {
            0: "requested",
            1: "connected",
            2: "disconnected",
            3: "expired (deprecated)",
        }
        return _names.get(self.value, "unknown")


# ---------------------------------------------------------------------------
# Account dataclasses
# ---------------------------------------------------------------------------

# On-wire schema version for the size-prefixed Interface format
# (matches Rust's CURRENT_INTERFACE_SCHEMA_VERSION). Note: prior to issue #3660
# this constant gated the legacy enum reader at value 2 (max known disc=1); it
# is now bumped to 4 to match the size-prefixed schema. Legacy enum reads only
# handle version 0 (V1) and 1 (V2); discriminant 3 was a transient V3 format
# that never reached production and is no longer recognized.
CURRENT_INTERFACE_VERSION = 4


@dataclass
class FlexAlgoNodeSegment:
    topology: Pubkey = Pubkey.default()
    node_segment_idx: int = 0


@dataclass
class Interface:
    # size is the on-disk byte length of the size-prefixed encoding (u16 size +
    # u8 version + body). Populated only when read via from_reader_sized; zero
    # for legacy enum reads.
    size: int = 0
    version: int = 0
    status: InterfaceStatus = InterfaceStatus.INVALID
    name: str = ""
    interface_type: InterfaceType = InterfaceType.INVALID
    interface_cyoa: InterfaceCYOA = InterfaceCYOA.NONE
    interface_dia: InterfaceDIA = InterfaceDIA.NONE
    loopback_type: LoopbackType = LoopbackType.NONE
    bandwidth: int = 0
    cir: int = 0
    mtu: int = 0
    routing_mode: RoutingMode = RoutingMode.STATIC
    vlan_id: int = 0
    ip_net: bytes = b"\x00" * 5
    node_segment_idx: int = 0
    user_tunnel_endpoint: bool = False
    flex_algo_node_segments: list[FlexAlgoNodeSegment] = field(default_factory=list)

    @classmethod
    def from_reader(cls, r: DefensiveReader) -> Interface:
        iface = cls()
        iface.version = r.read_u8()
        if iface.version > CURRENT_INTERFACE_VERSION - 1:
            return iface
        # Discriminants: 0=V1, 1 or 2=V2. Discriminant 3 was a transient V3
        # format (V2 body + flex_algo_node_segments vec); the type is gone but
        # pre-existing on-chain accounts still contain V3 entries, so we consume
        # the bytes and project to V2 (segments dropped).
        if iface.version == 0:
            iface.status = InterfaceStatus(r.read_u8())
            iface.name = r.read_string()
            iface.interface_type = InterfaceType(r.read_u8())
            iface.loopback_type = LoopbackType(r.read_u8())
            iface.vlan_id = r.read_u16()
            iface.ip_net = r.read_network_v4()
            iface.node_segment_idx = r.read_u16()
            iface.user_tunnel_endpoint = r.read_bool()
        elif iface.version in (1, 2, 3):
            iface.status = InterfaceStatus(r.read_u8())
            iface.name = r.read_string()
            iface.interface_type = InterfaceType(r.read_u8())
            iface.interface_cyoa = InterfaceCYOA(r.read_u8())
            iface.interface_dia = InterfaceDIA(r.read_u8())
            iface.loopback_type = LoopbackType(r.read_u8())
            iface.bandwidth = r.read_u64()
            iface.cir = r.read_u64()
            iface.mtu = r.read_u16()
            iface.routing_mode = RoutingMode(r.read_u8())
            iface.vlan_id = r.read_u16()
            iface.ip_net = r.read_network_v4()
            iface.node_segment_idx = r.read_u16()
            iface.user_tunnel_endpoint = r.read_bool()
            if iface.version == 3:
                seg_count = r.read_u32()
                for _ in range(seg_count):
                    _read_pubkey(r)
                    r.read_u16()
        return iface

    @classmethod
    def from_reader_sized(cls, r: DefensiveReader) -> Interface:
        """Read a single size-prefixed Interface element.

        Wire format: u16 size (incl. 3-byte prefix) + u8 version + body. After
        reading the known body fields, the reader is advanced to start+size so
        unknown future versions are skipped in O(1).
        """
        iface = cls()
        start = r.offset
        iface.size = r.read_u16()
        iface.version = r.read_u8()

        # Body fields (current schema, version 4): same order as InterfaceV2,
        # plus a trailing flex_algo_node_segments vec.
        iface.status = InterfaceStatus(r.read_u8())
        iface.name = r.read_string()
        iface.interface_type = InterfaceType(r.read_u8())
        iface.interface_cyoa = InterfaceCYOA(r.read_u8())
        iface.interface_dia = InterfaceDIA(r.read_u8())
        iface.loopback_type = LoopbackType(r.read_u8())
        iface.bandwidth = r.read_u64()
        iface.cir = r.read_u64()
        iface.mtu = r.read_u16()
        iface.routing_mode = RoutingMode(r.read_u8())
        iface.vlan_id = r.read_u16()
        iface.ip_net = r.read_network_v4()
        iface.node_segment_idx = r.read_u16()
        iface.user_tunnel_endpoint = r.read_bool()
        seg_count = r.read_u32()
        for _ in range(seg_count):
            # Defensive guard against garbage seg_count when the body is shorter
            # than expected (e.g. older size-prefixed encoding).
            if r.remaining < 34:  # 32 (pubkey) + 2 (u16)
                break
            seg = FlexAlgoNodeSegment()
            seg.topology = _read_pubkey(r)
            seg.node_segment_idx = r.read_u16()
            iface.flex_algo_node_segments.append(seg)

        # Advance the reader to start+size regardless of how many body bytes
        # we consumed.
        target = start + iface.size
        if r.offset < target:
            r.read_bytes(target - r.offset)
        return iface


@dataclass
class GlobalState:
    account_type: int = 0
    bump_seed: int = 0
    account_index: int = 0
    foundation_allowlist: list[Pubkey] = field(default_factory=list)
    activator_authority_pk: Pubkey = Pubkey.default()
    sentinel_authority_pk: Pubkey = Pubkey.default()
    contributor_airdrop_lamports: int = 0
    user_airdrop_lamports: int = 0
    health_oracle_pk: Pubkey = Pubkey.default()
    qa_allowlist: list[Pubkey] = field(default_factory=list)
    feature_flags: int = 0
    feed_authority_pk: Pubkey = Pubkey.default()
    # RFC-27 trust root for IP ownership proof validation. The default pubkey means no verifier
    # is configured, which enforcement must treat as a hard reject rather than "any signature
    # passes".
    ip_verifier_authority_pk: Pubkey = Pubkey.default()

    @classmethod
    def from_bytes(cls, data: bytes) -> GlobalState:
        r = DefensiveReader(data)
        gs = cls()
        gs.account_type = r.read_u8()
        gs.bump_seed = r.read_u8()
        gs.account_index = r.read_u128()
        gs.foundation_allowlist = _read_pubkey_vec(r)
        _read_pubkey_vec(r)  # deprecated device_allowlist
        _read_pubkey_vec(r)  # deprecated user_allowlist
        gs.activator_authority_pk = _read_pubkey(r)
        gs.sentinel_authority_pk = _read_pubkey(r)
        gs.contributor_airdrop_lamports = r.read_u64()
        gs.user_airdrop_lamports = r.read_u64()
        gs.health_oracle_pk = _read_pubkey(r)
        gs.qa_allowlist = _read_pubkey_vec(r)
        gs.feature_flags = r.read_u128()
        gs.feed_authority_pk = _read_pubkey(r)
        # Appended after feed_authority_pk: account data written before RFC-27 stops here, and
        # the defensive reader yields the default pubkey rather than raising.
        gs.ip_verifier_authority_pk = _read_pubkey(r)
        return gs


@dataclass
class GlobalConfig:
    account_type: int = 0
    owner: Pubkey = Pubkey.default()
    bump_seed: int = 0
    local_asn: int = 0
    remote_asn: int = 0
    device_tunnel_block: bytes = b"\x00" * 5
    user_tunnel_block: bytes = b"\x00" * 5
    multicast_group_block: bytes = b"\x00" * 5
    next_bgp_community: int = 0
    multicast_publisher_block: bytes = b"\x00" * 5

    @classmethod
    def from_bytes(cls, data: bytes) -> GlobalConfig:
        r = DefensiveReader(data)
        gc = cls()
        gc.account_type = r.read_u8()
        gc.owner = _read_pubkey(r)
        gc.bump_seed = r.read_u8()
        gc.local_asn = r.read_u32()
        gc.remote_asn = r.read_u32()
        gc.device_tunnel_block = r.read_network_v4()
        gc.user_tunnel_block = r.read_network_v4()
        gc.multicast_group_block = r.read_network_v4()
        gc.next_bgp_community = r.read_u16()
        gc.multicast_publisher_block = r.read_network_v4()
        return gc


@dataclass
class Location:
    account_type: int = 0
    owner: Pubkey = Pubkey.default()
    index: int = 0
    bump_seed: int = 0
    lat: float = 0.0
    lng: float = 0.0
    loc_id: int = 0
    status: LocationStatus = LocationStatus.PENDING_DEPRECATED
    code: str = ""
    name: str = ""
    country: str = ""
    reference_count: int = 0

    @classmethod
    def from_bytes(cls, data: bytes) -> Location:
        r = DefensiveReader(data)
        loc = cls()
        loc.account_type = r.read_u8()
        loc.owner = _read_pubkey(r)
        loc.index = r.read_u128()
        loc.bump_seed = r.read_u8()
        loc.lat = r.read_f64()
        loc.lng = r.read_f64()
        loc.loc_id = r.read_u32()
        loc.status = LocationStatus(r.read_u8())
        loc.code = r.read_string()
        loc.name = r.read_string()
        loc.country = r.read_string()
        loc.reference_count = r.read_u32()
        return loc


@dataclass
class Exchange:
    account_type: int = 0
    owner: Pubkey = Pubkey.default()
    index: int = 0
    bump_seed: int = 0
    lat: float = 0.0
    lng: float = 0.0
    bgp_community: int = 0
    status: ExchangeStatus = ExchangeStatus.PENDING_DEPRECATED
    code: str = ""
    name: str = ""
    reference_count: int = 0
    device1_pk: Pubkey = Pubkey.default()
    device2_pk: Pubkey = Pubkey.default()

    @classmethod
    def from_bytes(cls, data: bytes) -> Exchange:
        r = DefensiveReader(data)
        ex = cls()
        ex.account_type = r.read_u8()
        ex.owner = _read_pubkey(r)
        ex.index = r.read_u128()
        ex.bump_seed = r.read_u8()
        ex.lat = r.read_f64()
        ex.lng = r.read_f64()
        ex.bgp_community = r.read_u16()
        r.read_u16()  # reserved padding
        ex.status = ExchangeStatus(r.read_u8())
        ex.code = r.read_string()
        ex.name = r.read_string()
        ex.reference_count = r.read_u32()
        ex.device1_pk = _read_pubkey(r)
        ex.device2_pk = _read_pubkey(r)
        return ex


@dataclass
class Device:
    account_type: int = 0
    owner: Pubkey = Pubkey.default()
    index: int = 0
    bump_seed: int = 0
    location_pub_key: Pubkey = Pubkey.default()
    exchange_pub_key: Pubkey = Pubkey.default()
    device_type: DeviceDeviceType = DeviceDeviceType.HYBRID
    public_ip: bytes = b"\x00" * 4
    status: DeviceStatus = DeviceStatus.PENDING_DEPRECATED
    code: str = ""
    dz_prefixes: list[bytes] = field(default_factory=list)
    metrics_publisher_pub_key: Pubkey = Pubkey.default()
    contributor_pub_key: Pubkey = Pubkey.default()
    mgmt_vrf: str = ""
    deprecated_interfaces: list[Interface] = field(default_factory=list)
    reference_count: int = 0
    users_count: int = 0
    max_users: int = 0
    device_health: DeviceHealth = DeviceHealth.UNKNOWN
    device_desired_status: DeviceDesiredStatus = DeviceDesiredStatus.PENDING
    unicast_users_count: int = 0
    multicast_subscribers_count: int = 0
    max_unicast_users: int = 0
    max_multicast_subscribers: int = 0
    reserved_seats: int = 0
    multicast_publishers_count: int = 0
    max_multicast_publishers: int = 0
    # interfaces is the trailing size-prefixed vec parallel to deprecated_interfaces.
    # For legacy accounts (no trailing bytes), this is rebuilt from deprecated_interfaces
    # by from_bytes. When populated from the wire, len(interfaces) ==
    # len(deprecated_interfaces) is enforced.
    interfaces: list[Interface] = field(default_factory=list)
    # agent_ip is the public address the device's agents connect from, when it
    # is neither public_ip nor an interface address. All zeros means unset, and
    # accounts written before the field existed read as zeros.
    agent_ip: bytes = b"\x00" * 4

    @classmethod
    def from_bytes(cls, data: bytes) -> Device:
        r = DefensiveReader(data)
        dev = cls()
        dev.account_type = r.read_u8()
        dev.owner = _read_pubkey(r)
        dev.index = r.read_u128()
        dev.bump_seed = r.read_u8()
        dev.location_pub_key = _read_pubkey(r)
        dev.exchange_pub_key = _read_pubkey(r)
        dev.device_type = DeviceDeviceType(r.read_u8())
        dev.public_ip = r.read_ipv4()
        dev.status = DeviceStatus(r.read_u8())
        dev.code = r.read_string()
        dev.dz_prefixes = r.read_network_v4_vec()
        dev.metrics_publisher_pub_key = _read_pubkey(r)
        dev.contributor_pub_key = _read_pubkey(r)
        dev.mgmt_vrf = r.read_string()
        iface_len = r.read_u32()
        dev.deprecated_interfaces = [Interface.from_reader(r) for _ in range(iface_len)]
        dev.reference_count = r.read_u32()
        dev.users_count = r.read_u16()
        dev.max_users = r.read_u16()
        dev.device_health = DeviceHealth(r.read_u8())
        dev.device_desired_status = DeviceDesiredStatus(r.read_u8())
        dev.unicast_users_count = r.read_u16()
        dev.multicast_subscribers_count = r.read_u16()
        dev.max_unicast_users = r.read_u16()
        dev.max_multicast_subscribers = r.read_u16()
        dev.reserved_seats = r.read_u16()
        dev.multicast_publishers_count = r.read_u16()
        dev.max_multicast_publishers = r.read_u16()

        # Trailing interfaces vec (size-prefixed). Empty trailing => rebuild
        # from deprecated_interfaces. Non-empty trailing whose declared length
        # differs from the deprecated_interfaces length is a corrupt-account
        # condition; raise per Rust device-reader semantics (length mismatch is fatal).
        if r.remaining == 0:
            dev.interfaces = []
            for legacy in dev.deprecated_interfaces:
                rebuilt = Interface(
                    size=0,
                    version=CURRENT_INTERFACE_VERSION,
                    status=legacy.status,
                    name=legacy.name,
                    interface_type=legacy.interface_type,
                    interface_cyoa=legacy.interface_cyoa,
                    interface_dia=legacy.interface_dia,
                    loopback_type=legacy.loopback_type,
                    bandwidth=legacy.bandwidth,
                    cir=legacy.cir,
                    mtu=legacy.mtu,
                    routing_mode=legacy.routing_mode,
                    vlan_id=legacy.vlan_id,
                    ip_net=legacy.ip_net,
                    node_segment_idx=legacy.node_segment_idx,
                    user_tunnel_endpoint=legacy.user_tunnel_endpoint,
                    flex_algo_node_segments=list(legacy.flex_algo_node_segments),
                )
                dev.interfaces.append(rebuilt)
        else:
            new_len = r.read_u32()
            if new_len != len(dev.deprecated_interfaces):
                raise ValueError(
                    f"Device interfaces length {new_len} != "
                    f"deprecated_interfaces length {len(dev.deprecated_interfaces)}"
                )
            dev.interfaces = [
                Interface.from_reader_sized(r) for _ in range(new_len)
            ]
        dev.agent_ip = r.read_ipv4()

        return dev


@dataclass
class Link:
    account_type: int = 0
    owner: Pubkey = Pubkey.default()
    index: int = 0
    bump_seed: int = 0
    side_a_pub_key: Pubkey = Pubkey.default()
    side_z_pub_key: Pubkey = Pubkey.default()
    link_type: LinkLinkType = LinkLinkType.WAN
    bandwidth: int = 0
    mtu: int = 0
    delay_ns: int = 0
    jitter_ns: int = 0
    tunnel_id: int = 0
    tunnel_net: bytes = b"\x00" * 5
    status: LinkStatus = LinkStatus.PENDING_DEPRECATED
    code: str = ""
    contributor_pub_key: Pubkey = Pubkey.default()
    side_a_iface_name: str = ""
    side_z_iface_name: str = ""
    delay_override_ns: int = 0
    link_health: LinkHealth = LinkHealth.UNKNOWN
    link_desired_status: LinkDesiredStatus = LinkDesiredStatus.PENDING
    link_topologies: list[Pubkey] = field(default_factory=list)
    link_flags: int = 0

    @classmethod
    def from_bytes(cls, data: bytes) -> Link:
        r = DefensiveReader(data)
        lk = cls()
        lk.account_type = r.read_u8()
        lk.owner = _read_pubkey(r)
        lk.index = r.read_u128()
        lk.bump_seed = r.read_u8()
        lk.side_a_pub_key = _read_pubkey(r)
        lk.side_z_pub_key = _read_pubkey(r)
        lk.link_type = LinkLinkType(r.read_u8())
        lk.bandwidth = r.read_u64()
        lk.mtu = r.read_u32()
        lk.delay_ns = r.read_u64()
        lk.jitter_ns = r.read_u64()
        lk.tunnel_id = r.read_u16()
        lk.tunnel_net = r.read_network_v4()
        lk.status = LinkStatus(r.read_u8())
        lk.code = r.read_string()
        lk.contributor_pub_key = _read_pubkey(r)
        lk.side_a_iface_name = r.read_string()
        lk.side_z_iface_name = r.read_string()
        lk.delay_override_ns = r.read_u64()
        lk.link_health = LinkHealth(r.read_u8())
        lk.link_desired_status = LinkDesiredStatus(r.read_u8())
        lk.link_topologies = _read_pubkey_vec(r)
        lk.link_flags = r.read_u8()
        return lk


@dataclass
class User:
    account_type: int = 0
    owner: Pubkey = Pubkey.default()
    index: int = 0
    bump_seed: int = 0
    user_type: UserUserType = UserUserType.IBRL
    tenant_pub_key: Pubkey = Pubkey.default()
    device_pub_key: Pubkey = Pubkey.default()
    cyoa_type: CyoaType = CyoaType.NONE
    client_ip: bytes = b"\x00" * 4
    dz_ip: bytes = b"\x00" * 4
    tunnel_id: int = 0
    tunnel_net: bytes = b"\x00" * 5
    status: UserStatus = UserStatus.PENDING_DEPRECATED
    publishers: list[Pubkey] = field(default_factory=list)
    subscribers: list[Pubkey] = field(default_factory=list)
    validator_pub_key: Pubkey = Pubkey.default()
    tunnel_endpoint: bytes = b"\x00" * 4
    tunnel_flags: int = 0
    bgp_status: BGPStatus = BGPStatus.UNKNOWN
    last_bgp_up_at: int = 0
    last_bgp_reported_at: int = 0
    # Smoothed BGP TCP RTT in nanoseconds, as last reported by the device agent.
    # 0 means no sample. Same unit as Link.delay_ns.
    bgp_rtt_ns: int = 0
    # EdgeSeat Feeds whose per-feed seats this user consumed at connect (empty if none). Occupies
    # the former scalar feed_pk slot, which was never written with a real feed on any cluster.
    feed_pks: list[Pubkey] = field(default_factory=list)
    access_pass_pub_key: Pubkey = Pubkey.default()
    holds_pass_seat: bool = True

    @classmethod
    def from_bytes(cls, data: bytes) -> User:
        r = DefensiveReader(data)
        u = cls()
        u.account_type = r.read_u8()
        u.owner = _read_pubkey(r)
        u.index = r.read_u128()
        u.bump_seed = r.read_u8()
        u.user_type = UserUserType(r.read_u8())
        u.tenant_pub_key = _read_pubkey(r)
        u.device_pub_key = _read_pubkey(r)
        u.cyoa_type = CyoaType(r.read_u8())
        u.client_ip = r.read_ipv4()
        u.dz_ip = r.read_ipv4()
        u.tunnel_id = r.read_u16()
        u.tunnel_net = r.read_network_v4()
        u.status = UserStatus(r.read_u8())
        u.publishers = _read_pubkey_vec(r)
        u.subscribers = _read_pubkey_vec(r)
        u.validator_pub_key = _read_pubkey(r)
        u.tunnel_endpoint = r.read_ipv4()
        u.tunnel_flags = r.read_u8()
        u.bgp_status = BGPStatus(r.read_u8())
        u.last_bgp_up_at = r.read_u64()
        u.last_bgp_reported_at = r.read_u64()
        # DefensiveReader returns 0 on EOF, so old accounts that predate
        # bgp_rtt_ns deserialize with the field defaulted to 0.
        u.bgp_rtt_ns = r.read_u64()
        # Old-layout accounts carry 32 zero bytes here (the never-written scalar feed_pk slot),
        # which read as an empty vec with the leftover zero bytes ignored as trailing data.
        # _read_pubkey_vec returns [] on EOF, so accounts predating the slot default to empty too.
        u.feed_pks = _read_pubkey_vec(r)
        # When fewer than 32 bytes remain, the program skips the rest of the account. It then
        # reads holds_pass_seat as true. An account in the old feed_pk layout ends with 28 zero
        # bytes here.
        if r.remaining >= 32:
            u.access_pass_pub_key = _read_pubkey(r)
            if r.remaining >= 1:
                u.holds_pass_seat = r.read_u8() != 0
        return u


@dataclass
class MulticastGroup:
    account_type: int = 0
    owner: Pubkey = Pubkey.default()
    index: int = 0
    bump_seed: int = 0
    tenant_pub_key: Pubkey = Pubkey.default()
    multicast_ip: bytes = b"\x00" * 4
    max_bandwidth: int = 0
    status: MulticastGroupStatus = MulticastGroupStatus.PENDING_DEPRECATED
    code: str = ""
    publisher_count: int = 0
    subscriber_count: int = 0
    # The BuilderBond that created the group, or the default key for a group an admin created.
    bond_ref: Pubkey = Pubkey.default()
    private: bool = False
    max_publishers: int = 0
    max_subscribers: int = 0
    feed_count: int = 0
    # The roles that `doublezero connect ibrl` joins automatically, as MULTICAST_GROUP_AUTOSUBSCRIBE_* bits.
    autosubscribe: int = 0

    @classmethod
    def from_bytes(cls, data: bytes) -> MulticastGroup:
        r = DefensiveReader(data)
        mg = cls()
        mg.account_type = r.read_u8()
        mg.owner = _read_pubkey(r)
        mg.index = r.read_u128()
        mg.bump_seed = r.read_u8()
        mg.tenant_pub_key = _read_pubkey(r)
        mg.multicast_ip = r.read_ipv4()
        mg.max_bandwidth = r.read_u64()
        mg.status = MulticastGroupStatus(r.read_u8())
        mg.code = r.read_string()
        mg.publisher_count = r.read_u32()
        mg.subscriber_count = r.read_u32()
        # A group created before the field existed ends here, and the reader raises past the end.
        if r.remaining >= 32:
            mg.bond_ref = _read_pubkey(r)
        if r.remaining >= 9:
            mg.private = r.read_u8() != 0
            mg.max_publishers = r.read_u32()
            mg.max_subscribers = r.read_u32()
        if r.remaining >= 4:
            mg.feed_count = r.read_u32()
        if r.remaining >= 1:
            mg.autosubscribe = r.read_u8()
        return mg


# MulticastGroup.autosubscribe bits.
MULTICAST_GROUP_AUTOSUBSCRIBE_SUBSCRIBER = 0x01
MULTICAST_GROUP_AUTOSUBSCRIBE_PUBLISHER = 0x02


@dataclass
class ProgramVersion:
    major: int = 0
    minor: int = 0
    patch: int = 0


@dataclass
class ProgramConfig:
    account_type: int = 0
    bump_seed: int = 0
    version: ProgramVersion = field(default_factory=ProgramVersion)
    min_compat_version: ProgramVersion = field(default_factory=ProgramVersion)

    @classmethod
    def from_bytes(cls, data: bytes) -> ProgramConfig:
        r = DefensiveReader(data)
        pc = cls()
        pc.account_type = r.read_u8()
        pc.bump_seed = r.read_u8()
        pc.version = ProgramVersion(r.read_u32(), r.read_u32(), r.read_u32())
        pc.min_compat_version = ProgramVersion(r.read_u32(), r.read_u32(), r.read_u32())
        return pc


@dataclass
class Contributor:
    account_type: int = 0
    owner: Pubkey = Pubkey.default()
    index: int = 0
    bump_seed: int = 0
    status: ContributorStatus = ContributorStatus.NONE
    code: str = ""
    reference_count: int = 0
    ops_manager_pk: Pubkey = Pubkey.default()

    @classmethod
    def from_bytes(cls, data: bytes) -> Contributor:
        r = DefensiveReader(data)
        c = cls()
        c.account_type = r.read_u8()
        c.owner = _read_pubkey(r)
        c.index = r.read_u128()
        c.bump_seed = r.read_u8()
        c.status = ContributorStatus(r.read_u8())
        c.code = r.read_string()
        c.reference_count = r.read_u32()
        c.ops_manager_pk = _read_pubkey(r)
        return c


class TenantPaymentStatus(IntEnum):
    DELINQUENT = 0
    PAID = 1

    def __str__(self) -> str:
        _names = {0: "delinquent", 1: "paid"}
        return _names.get(self.value, "unknown")


@dataclass
class Tenant:
    account_type: int = 0
    owner: Pubkey = Pubkey.default()
    bump_seed: int = 0
    code: str = ""
    vrf_id: int = 0
    reference_count: int = 0
    administrators: list[Pubkey] = field(default_factory=list)
    payment_status: int = 0
    token_account: Pubkey = Pubkey.default()
    metro_routing: bool = False
    route_liveness: bool = False
    billing_discriminant: int = 0
    billing_rate: int = 0
    billing_last_deduction_dz_epoch: int = 0
    include_topologies: list[Pubkey] = field(default_factory=list)

    @classmethod
    def from_bytes(cls, data: bytes) -> Tenant:
        r = DefensiveReader(data)
        t = cls()
        t.account_type = r.read_u8()
        t.owner = _read_pubkey(r)
        t.bump_seed = r.read_u8()
        t.code = r.read_string()
        t.vrf_id = r.read_u16()
        t.reference_count = r.read_u32()
        t.administrators = _read_pubkey_vec(r)
        t.payment_status = r.read_u8()
        t.token_account = _read_pubkey(r)
        t.metro_routing = r.read_u8() != 0
        t.route_liveness = r.read_u8() != 0
        t.billing_discriminant = r.read_u8()
        t.billing_rate = r.read_u64()
        t.billing_last_deduction_dz_epoch = r.read_u64()
        t.include_topologies = _read_pubkey_vec(r)
        return t


@dataclass
class FeedSeat:
    """One purchased SKU seat on an EdgeSeat access pass, carrying a feed's whole billing state.

    The cap is ``max_users`` before ``window_end`` and ``max_future_users`` from ``window_end``
    until ``terminates_at``, when the feed is removed from the pass. ``current_users`` is the live
    count. ``anniversary_day`` is the original start day-of-month (1..=31) for drift-free renewals.
    ``window_end`` and ``terminates_at`` are unix seconds.
    """

    feed_key: Pubkey = Pubkey.default()
    max_users: int = 0
    max_future_users: int = 0
    current_users: int = 0
    anniversary_day: int = 0
    window_end: int = 0
    terminates_at: int = 0


@dataclass
class AccessPass:
    account_type: int = 0
    owner: Pubkey = Pubkey.default()
    bump_seed: int = 0
    access_pass_type_tag: AccessPassTypeTag = AccessPassTypeTag.PREPAID
    associated_pubkey: Pubkey | None = None  # for SolanaValidator, SolanaRPC
    others_type_name: str = ""  # for Others variant
    others_key: str = ""  # for Others variant
    feed_seats: list[FeedSeat] = field(default_factory=list)  # for EdgeSeat variant
    client_ip: bytes = b"\x00" * 4
    user_payer: Pubkey = Pubkey.default()
    last_access_epoch: int = 0
    connection_count: int = 0
    status: AccessPassStatus = AccessPassStatus.REQUESTED
    mgroup_pub_allowlist: list[Pubkey] = field(default_factory=list)
    mgroup_sub_allowlist: list[Pubkey] = field(default_factory=list)
    flags: int = 0
    tenant_allowlist: list[Pubkey] = field(default_factory=list)
    unicast_user_count: int = 0
    max_unicast_users: int = 1
    # The program names this field public_multicast_user_count. It leaves out the users that
    # hold no pass seat.
    multicast_user_count: int = 0
    # The program names this field max_public_multicast_users. It caps the users that hold a pass seat.
    max_multicast_users: int = 1

    @classmethod
    def from_bytes(cls, data: bytes) -> AccessPass:
        r = DefensiveReader(data)
        ap = cls()
        ap.account_type = r.read_u8()
        ap.owner = _read_pubkey(r)
        ap.bump_seed = r.read_u8()
        tag = r.read_u8()
        try:
            ap.access_pass_type_tag = AccessPassTypeTag(tag)
        except ValueError:
            ap.access_pass_type_tag = AccessPassTypeTag.PREPAID
        # SolanaValidator and SolanaRPC carry an associated pubkey.
        if tag in (1, 2):
            ap.associated_pubkey = _read_pubkey(r)
        # Others carries two strings (type_name, key).
        elif tag == 3:
            ap.others_type_name = r.read_string()
            ap.others_key = r.read_string()
        # EdgeSeat carries a Vec<FeedSeat>: u32 count, then each FeedSeat is 52 bytes:
        # feed_key (32) + max_users (u8) + max_future_users (u8) + current_users (u8) +
        # anniversary_day (u8) + window_end (i64) + terminates_at (i64).
        elif tag == 4:
            count = r.read_u32()
            ap.feed_seats = [
                FeedSeat(
                    feed_key=_read_pubkey(r),
                    max_users=r.read_u8(),
                    max_future_users=r.read_u8(),
                    current_users=r.read_u8(),
                    anniversary_day=r.read_u8(),
                    window_end=_read_i64(r),
                    terminates_at=_read_i64(r),
                )
                for _ in range(count)
            ]
        # Prepaid (0) carries no associated data.
        ap.client_ip = r.read_ipv4()
        ap.user_payer = _read_pubkey(r)
        ap.last_access_epoch = r.read_u64()
        ap.connection_count = r.read_u16()
        ap.status = AccessPassStatus(r.read_u8())
        ap.mgroup_pub_allowlist = _read_pubkey_vec(r)
        ap.mgroup_sub_allowlist = _read_pubkey_vec(r)
        ap.flags = r.read_u8()
        ap.tenant_allowlist = _read_pubkey_vec(r)
        ap.unicast_user_count = r.read_u16()
        # Caps default to 1 when absent (pre-migration accounts), matching the program's unwrap_or(1).
        ap.max_unicast_users = r.read_u16() if r.remaining >= 2 else 1
        ap.multicast_user_count = r.read_u16()
        ap.max_multicast_users = r.read_u16() if r.remaining >= 2 else 1
        return ap


# ---------------------------------------------------------------------------
# Permission
# ---------------------------------------------------------------------------


class PermissionStatus(IntEnum):
    NONE = 0
    ACTIVATED = 1
    SUSPENDED = 2
    DELETING = 3

    def __str__(self) -> str:
        _names = {0: "none", 1: "activated", 2: "suspended", 3: "deleting"}
        return _names.get(self.value, "unknown")


# Permission flag bitmask constants (bit positions in the u128 permissions field).
PERMISSION_FLAG_FOUNDATION = 1 << 0
PERMISSION_FLAG_PERMISSION_ADMIN = 1 << 1
PERMISSION_FLAG_GLOBALSTATE_ADMIN = 1 << 13
PERMISSION_FLAG_CONTRIBUTOR_ADMIN = 1 << 14
PERMISSION_FLAG_INFRA_ADMIN = 1 << 2
PERMISSION_FLAG_NETWORK_ADMIN = 1 << 3
PERMISSION_FLAG_TENANT_ADMIN = 1 << 4
PERMISSION_FLAG_MULTICAST_ADMIN = 1 << 5
PERMISSION_FLAG_FEED_AUTHORITY = 1 << 6
PERMISSION_FLAG_ACTIVATOR = 1 << 7
PERMISSION_FLAG_SENTINEL = 1 << 8
PERMISSION_FLAG_USER_ADMIN = 1 << 9
PERMISSION_FLAG_ACCESS_PASS_ADMIN = 1 << 10
PERMISSION_FLAG_HEALTH_ORACLE = 1 << 11
PERMISSION_FLAG_QA = 1 << 12
PERMISSION_FLAG_TOPOLOGY_ADMIN = 1 << 15
PERMISSION_FLAG_RESOURCE_ADMIN = 1 << 16
PERMISSION_FLAG_INDEX_ADMIN = 1 << 17
PERMISSION_FLAG_BOND_ORACLE = 1 << 18


@dataclass
class Permission:
    account_type: int = 0
    owner: Pubkey = Pubkey.default()
    bump_seed: int = 0
    status: PermissionStatus = PermissionStatus.NONE
    user_payer: Pubkey = Pubkey.default()
    permissions: int = 0

    @classmethod
    def from_bytes(cls, data: bytes) -> Permission:
        r = DefensiveReader(data)
        p = cls()
        p.account_type = r.read_u8()
        p.owner = _read_pubkey(r)
        p.bump_seed = r.read_u8()
        p.status = PermissionStatus(r.read_u8())
        p.user_payer = _read_pubkey(r)
        # u128 stored as two u64 little-endian: lo then hi
        lo = r.read_u64()
        hi = r.read_u64()
        p.permissions = lo | (hi << 64)
        return p


# ---------------------------------------------------------------------------
# TopologyInfo
# ---------------------------------------------------------------------------


class TopologyConstraint(IntEnum):
    INCLUDE_ANY = 0
    EXCLUDE = 1

    def __str__(self) -> str:
        _names = {0: "include-any", 1: "exclude"}
        return _names.get(self.value, "unknown")


@dataclass
class TopologyInfo:
    account_type: int = 0
    owner: Pubkey = Pubkey.default()
    bump_seed: int = 0
    name: str = ""
    admin_group_bit: int = 0
    flex_algo_number: int = 0
    constraint: TopologyConstraint = TopologyConstraint.INCLUDE_ANY
    pub_key: Pubkey = Pubkey.default()  # set from account address after deserialization

    @classmethod
    def from_bytes(cls, data: bytes) -> TopologyInfo:
        r = DefensiveReader(data)
        t = cls()
        t.account_type = r.read_u8()
        t.owner = _read_pubkey(r)
        t.bump_seed = r.read_u8()
        t.name = r.read_string()
        t.admin_group_bit = r.read_u8()
        t.flex_algo_number = r.read_u8()
        t.constraint = TopologyConstraint(r.read_u8())
        return t


# ---------------------------------------------------------------------------
# Feed
# ---------------------------------------------------------------------------


# Feed lifecycle. Matches FeedStatus in the Rust program.
FEED_STATUS_PENDING = 0
FEED_STATUS_ACTIVE = 1
FEED_STATUS_HALTED = 2
FEED_STATUS_RETIRED = 3
FEED_STATUS_RETIRING = 4

FEED_CHAIN_UNSPECIFIED = 0
FEED_CHAIN_SOLANA = 1
FEED_CHAIN_HYPERLIQUID = 2


@dataclass
class Feed:
    """Serviceability catalog entry: one SKU scoped to a single metro (exchange), holding the
    multicast groups joinable there. One feed_key is one feed in one metro.
    """

    account_type: int = 0
    owner: Pubkey = Pubkey.default()
    bump_seed: int = 0
    code: str = ""
    name: str = ""
    exchange: Pubkey = Pubkey.default()
    groups: list[Pubkey] = field(default_factory=list)
    # RFC-29. Absent from feeds written before RFC-29, which decode with these defaulted and
    # status FEED_STATUS_ACTIVE.
    builder: Pubkey = Pubkey.default()
    bond_ref: Pubkey = Pubkey.default()
    spec_id: str = ""
    sla_hash: bytes = b"\x00" * 32
    committed_rate_bits_per_sec: int = 0
    status: int = 0
    # Who halted the feed, default when it is not halted. Appended after status, so a feed
    # written before it reads as halted by nobody, which is right: it cannot have been halted.
    halted_by: Pubkey = Pubkey.default()
    # When the retirement notice elapses, zero when the feed is not retiring. Appended after
    # halted_by, so a feed written before it reads as not retiring, which is right.
    retires_at: int = 0
    feed_chain: int = 0
    pub_key: Pubkey = Pubkey.default()  # set from account address after deserialization

    @classmethod
    def from_bytes(cls, data: bytes) -> Feed:
        r = DefensiveReader(data)
        f = cls()
        f.account_type = r.read_u8()
        f.owner = _read_pubkey(r)
        f.bump_seed = r.read_u8()
        f.code = r.read_string()
        f.name = r.read_string()
        # A feed serves one metro: an exchange pubkey followed by a Vec<Pubkey> of joinable groups.
        f.exchange = _read_pubkey(r)
        f.groups = _read_pubkey_vec(r)
        # RFC-29 tail. DefensiveReader returns zeros past EOF, so a feed written before RFC-29
        # lands here with every field defaulted. Read the flag before the tail, not after: the
        # tail reads themselves leave `remaining` at zero either way.
        has_rfc29_tail = r.remaining > 0
        f.builder = _read_pubkey(r)
        f.bond_ref = _read_pubkey(r)
        f.spec_id = r.read_string()
        f.sla_hash = r.read_bytes(32)
        f.committed_rate_bits_per_sec = r.read_u64()
        # Not pending: a feed written before RFC-29 has no status byte, and reading one as pending
        # would show every live catalog feed as out of service.
        f.status = r.read_u8() if has_rfc29_tail else FEED_STATUS_ACTIVE
        f.halted_by = _read_pubkey(r)
        f.retires_at = _read_i64(r)
        f.feed_chain = r.read_u8()
        return f
