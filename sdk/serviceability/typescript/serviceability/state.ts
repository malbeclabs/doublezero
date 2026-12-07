/** Account state types and Borsh deserialization for the serviceability program. */

import { PublicKey } from "@solana/web3.js";
import { DefensiveReader } from "borsh-incremental";

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

function readPubkey(r: DefensiveReader): PublicKey {
  return new PublicKey(r.readPubkeyRaw());
}

function readPubkeyVec(r: DefensiveReader): PublicKey[] {
  return r.readPubkeyRawVec().map((b) => new PublicKey(b));
}

// ---------------------------------------------------------------------------
// Account type discriminants
// ---------------------------------------------------------------------------

export const ACCOUNT_TYPE_GLOBAL_STATE = 1;
export const ACCOUNT_TYPE_GLOBAL_CONFIG = 2;
export const ACCOUNT_TYPE_LOCATION = 3;
export const ACCOUNT_TYPE_EXCHANGE = 4;
export const ACCOUNT_TYPE_DEVICE = 5;
export const ACCOUNT_TYPE_LINK = 6;
export const ACCOUNT_TYPE_USER = 7;
export const ACCOUNT_TYPE_MULTICAST_GROUP = 8;
export const ACCOUNT_TYPE_PROGRAM_CONFIG = 9;
export const ACCOUNT_TYPE_CONTRIBUTOR = 10;
export const ACCOUNT_TYPE_ACCESS_PASS = 11;
export const ACCOUNT_TYPE_TENANT = 13;
export const ACCOUNT_TYPE_PERMISSION = 15;
export const ACCOUNT_TYPE_FEED = 18;

// ---------------------------------------------------------------------------
// Enum string mappings
// ---------------------------------------------------------------------------

const LOCATION_STATUS_NAMES: Record<number, string> = {
  0: "pending (deprecated)",
  1: "activated",
  2: "suspended",
};
export function locationStatusString(v: number): string {
  return LOCATION_STATUS_NAMES[v] ?? "unknown";
}

const EXCHANGE_STATUS_NAMES: Record<number, string> = {
  0: "pending (deprecated)",
  1: "activated",
  2: "suspended",
};
export function exchangeStatusString(v: number): string {
  return EXCHANGE_STATUS_NAMES[v] ?? "unknown";
}

const DEVICE_DEVICE_TYPE_NAMES: Record<number, string> = {
  0: "hybrid",
  1: "transit",
  2: "edge",
};
export function deviceDeviceTypeString(v: number): string {
  return DEVICE_DEVICE_TYPE_NAMES[v] ?? "unknown";
}

const DEVICE_STATUS_NAMES: Record<number, string> = {
  0: "pending (deprecated)",
  1: "activated",
  2: "deleting",
  3: "rejected (deprecated)",
  4: "drained",
  5: "device-provisioning",
  6: "link-provisioning",
};
export function deviceStatusString(v: number): string {
  return DEVICE_STATUS_NAMES[v] ?? "unknown";
}

const DEVICE_HEALTH_NAMES: Record<number, string> = {
  0: "unknown",
  1: "pending",
  2: "ready_for_links",
  3: "ready_for_users",
  4: "impaired",
};
export function deviceHealthString(v: number): string {
  return DEVICE_HEALTH_NAMES[v] ?? "unknown";
}

const DEVICE_DESIRED_STATUS_NAMES: Record<number, string> = {
  0: "pending",
  1: "activated",
  6: "drained",
};
export function deviceDesiredStatusString(v: number): string {
  return DEVICE_DESIRED_STATUS_NAMES[v] ?? "unknown";
}

const INTERFACE_STATUS_NAMES: Record<number, string> = {
  0: "invalid",
  1: "unmanaged",
  2: "pending",
  3: "activated",
  4: "deleting",
  5: "rejecting",
  6: "unlinked",
};
export function interfaceStatusString(v: number): string {
  return INTERFACE_STATUS_NAMES[v] ?? "unknown";
}

const INTERFACE_TYPE_NAMES: Record<number, string> = {
  0: "invalid",
  1: "loopback",
  2: "physical",
};
export function interfaceTypeString(v: number): string {
  return INTERFACE_TYPE_NAMES[v] ?? "unknown";
}

const LOOPBACK_TYPE_NAMES: Record<number, string> = {
  0: "none",
  1: "vpnv4",
  2: "ipv4",
  3: "pim_rp_addr",
  4: "reserved",
};
export function loopbackTypeString(v: number): string {
  return LOOPBACK_TYPE_NAMES[v] ?? "unknown";
}

const INTERFACE_CYOA_NAMES: Record<number, string> = {
  0: "none",
  1: "gre_over_dia",
  2: "gre_over_fabric",
  3: "gre_over_private_peering",
  4: "gre_over_public_peering",
  5: "gre_over_cable",
};
export function interfaceCYOAString(v: number): string {
  return INTERFACE_CYOA_NAMES[v] ?? "unknown";
}

const INTERFACE_DIA_NAMES: Record<number, string> = {
  0: "none",
  1: "dia",
};
export function interfaceDIAString(v: number): string {
  return INTERFACE_DIA_NAMES[v] ?? "unknown";
}

const ROUTING_MODE_NAMES: Record<number, string> = {
  0: "static",
  1: "bgp",
};
export function routingModeString(v: number): string {
  return ROUTING_MODE_NAMES[v] ?? "unknown";
}

const LINK_LINK_TYPE_NAMES: Record<number, string> = {
  1: "WAN",
  127: "DZX",
};
export function linkLinkTypeString(v: number): string {
  return LINK_LINK_TYPE_NAMES[v] ?? "";
}

const LINK_STATUS_NAMES: Record<number, string> = {
  0: "pending (deprecated)",
  1: "activated",
  3: "deleting",
  4: "rejected (deprecated)",
  5: "requested",
  6: "hard-drained",
  7: "soft-drained",
  8: "provisioning",
};
export function linkStatusString(v: number): string {
  return LINK_STATUS_NAMES[v] ?? "unknown";
}

const LINK_HEALTH_NAMES: Record<number, string> = {
  0: "unknown",
  1: "pending",
  2: "ready_for_service",
  3: "impaired",
};
export function linkHealthString(v: number): string {
  return LINK_HEALTH_NAMES[v] ?? "unknown";
}

const LINK_DESIRED_STATUS_NAMES: Record<number, string> = {
  0: "pending",
  1: "activated",
  6: "hard-drained",
  7: "soft-drained",
};
export function linkDesiredStatusString(v: number): string {
  return LINK_DESIRED_STATUS_NAMES[v] ?? "unknown";
}

const CONTRIBUTOR_STATUS_NAMES: Record<number, string> = {
  0: "none",
  1: "activated",
  2: "suspended",
  3: "deleting",
};
export function contributorStatusString(v: number): string {
  return CONTRIBUTOR_STATUS_NAMES[v] ?? "unknown";
}

const USER_USER_TYPE_NAMES: Record<number, string> = {
  0: "ibrl",
  1: "ibrl_with_allocated_ip",
  2: "edge_filtering",
  3: "multicast",
};
export function userUserTypeString(v: number): string {
  return USER_USER_TYPE_NAMES[v] ?? "unknown";
}

const CYOA_TYPE_NAMES: Record<number, string> = {
  0: "none",
  1: "gre_over_dia",
  2: "gre_over_fabric",
  3: "gre_over_private_peering",
  4: "gre_over_public_peering",
  5: "gre_over_cable",
};
export function cyoaTypeString(v: number): string {
  return CYOA_TYPE_NAMES[v] ?? "unknown";
}

const USER_STATUS_NAMES: Record<number, string> = {
  0: "pending (deprecated)",
  1: "activated",
  3: "deleting",
  4: "rejected (deprecated)",
  5: "pending_ban (deprecated)",
  6: "banned",
  7: "updating (deprecated)",
  8: "out_of_credits",
};
export function userStatusString(v: number): string {
  return USER_STATUS_NAMES[v] ?? "unknown";
}

export const BGP_STATUS_UNKNOWN = 0;
export const BGP_STATUS_UP = 1;
export const BGP_STATUS_DOWN = 2;

const BGP_STATUS_NAMES: Record<number, string> = {
  0: "unknown",
  1: "up",
  2: "down",
};
export function bgpStatusString(v: number): string {
  return BGP_STATUS_NAMES[v] ?? "unknown";
}

const MULTICAST_GROUP_STATUS_NAMES: Record<number, string> = {
  0: "pending (deprecated)",
  1: "activated",
  2: "suspended",
  3: "deleting",
  4: "rejected (deprecated)",
};
export function multicastGroupStatusString(v: number): string {
  return MULTICAST_GROUP_STATUS_NAMES[v] ?? "unknown";
}

const ACCESS_PASS_TYPE_TAG_NAMES: Record<number, string> = {
  0: "prepaid",
  1: "solana_validator",
  2: "solana_rpc",
  3: "others",
  4: "edge_seat",
};
export function accessPassTypeTagString(v: number): string {
  return ACCESS_PASS_TYPE_TAG_NAMES[v] ?? "unknown";
}

const ACCESS_PASS_STATUS_NAMES: Record<number, string> = {
  0: "requested",
  1: "connected",
  2: "disconnected",
  3: "expired (deprecated)",
};
export function accessPassStatusString(v: number): string {
  return ACCESS_PASS_STATUS_NAMES[v] ?? "unknown";
}

// ---------------------------------------------------------------------------
// GlobalState
// ---------------------------------------------------------------------------

export interface GlobalState {
  accountType: number;
  bumpSeed: number;
  accountIndex: bigint;
  foundationAllowlist: PublicKey[];
  activatorAuthorityPk: PublicKey;
  sentinelAuthorityPk: PublicKey;
  contributorAirdropLamports: bigint;
  userAirdropLamports: bigint;
  healthOraclePk: PublicKey;
  qaAllowlist: PublicKey[];
  featureFlags: bigint;
  feedAuthorityPk: PublicKey;
  // RFC-27 trust root for IP ownership proof validation. The default pubkey means no verifier
  // is configured, which enforcement must treat as a hard reject rather than "any signature
  // passes".
  ipVerifierAuthorityPk: PublicKey;
}

export function deserializeGlobalState(data: Uint8Array): GlobalState {
  const r = new DefensiveReader(data);
  const accountType = r.readU8();
  const bumpSeed = r.readU8();
  const accountIndex = r.readU128();
  const foundationAllowlist = readPubkeyVec(r);
  readPubkeyVec(r); // deprecated device_allowlist
  readPubkeyVec(r); // deprecated user_allowlist
  const activatorAuthorityPk = readPubkey(r);
  const sentinelAuthorityPk = readPubkey(r);
  const contributorAirdropLamports = r.readU64();
  const userAirdropLamports = r.readU64();
  const healthOraclePk = readPubkey(r);
  const qaAllowlist = readPubkeyVec(r);
  const featureFlags = r.readU128();
  const feedAuthorityPk = readPubkey(r);
  // Appended after feed_authority_pk: account data written before RFC-27 stops here, and the
  // defensive reader yields the default pubkey rather than throwing.
  const ipVerifierAuthorityPk = readPubkey(r);
  return {
    accountType,
    bumpSeed,
    accountIndex,
    foundationAllowlist,
    activatorAuthorityPk,
    sentinelAuthorityPk,
    contributorAirdropLamports,
    userAirdropLamports,
    healthOraclePk,
    qaAllowlist,
    featureFlags,
    feedAuthorityPk,
    ipVerifierAuthorityPk,
  };
}

// ---------------------------------------------------------------------------
// GlobalConfig
// ---------------------------------------------------------------------------

export interface GlobalConfig {
  accountType: number;
  owner: PublicKey;
  bumpSeed: number;
  localAsn: number;
  remoteAsn: number;
  deviceTunnelBlock: Uint8Array;
  userTunnelBlock: Uint8Array;
  multicastGroupBlock: Uint8Array;
  nextBgpCommunity: number;
  multicastPublisherBlock: Uint8Array;
}

export function deserializeGlobalConfig(data: Uint8Array): GlobalConfig {
  const r = new DefensiveReader(data);
  return {
    accountType: r.readU8(),
    owner: readPubkey(r),
    bumpSeed: r.readU8(),
    localAsn: r.readU32(),
    remoteAsn: r.readU32(),
    deviceTunnelBlock: r.readNetworkV4(),
    userTunnelBlock: r.readNetworkV4(),
    multicastGroupBlock: r.readNetworkV4(),
    nextBgpCommunity: r.readU16(),
    multicastPublisherBlock: r.readNetworkV4(),
  };
}

// ---------------------------------------------------------------------------
// Location
// ---------------------------------------------------------------------------

export interface Location {
  accountType: number;
  owner: PublicKey;
  index: bigint;
  bumpSeed: number;
  lat: number;
  lng: number;
  locId: number;
  status: number;
  code: string;
  name: string;
  country: string;
  referenceCount: number;
}

export function deserializeLocation(data: Uint8Array): Location {
  const r = new DefensiveReader(data);
  return {
    accountType: r.readU8(),
    owner: readPubkey(r),
    index: r.readU128(),
    bumpSeed: r.readU8(),
    lat: r.readF64(),
    lng: r.readF64(),
    locId: r.readU32(),
    status: r.readU8(),
    code: r.readString(),
    name: r.readString(),
    country: r.readString(),
    referenceCount: r.readU32(),
  };
}

// ---------------------------------------------------------------------------
// Exchange
// ---------------------------------------------------------------------------

export interface Exchange {
  accountType: number;
  owner: PublicKey;
  index: bigint;
  bumpSeed: number;
  lat: number;
  lng: number;
  bgpCommunity: number;
  status: number;
  code: string;
  name: string;
  referenceCount: number;
  device1Pk: PublicKey;
  device2Pk: PublicKey;
}

export function deserializeExchange(data: Uint8Array): Exchange {
  const r = new DefensiveReader(data);
  const accountType = r.readU8();
  const owner = readPubkey(r);
  const index = r.readU128();
  const bumpSeed = r.readU8();
  const lat = r.readF64();
  const lng = r.readF64();
  const bgpCommunity = r.readU16();
  r.readU16(); // unused padding
  const status = r.readU8();
  const code = r.readString();
  const name = r.readString();
  const referenceCount = r.readU32();
  const device1Pk = readPubkey(r);
  const device2Pk = readPubkey(r);
  return {
    accountType,
    owner,
    index,
    bumpSeed,
    lat,
    lng,
    bgpCommunity,
    status,
    code,
    name,
    referenceCount,
    device1Pk,
    device2Pk,
  };
}

// ---------------------------------------------------------------------------
// Interface (versioned, embedded in Device)
// ---------------------------------------------------------------------------

export interface FlexAlgoNodeSegment {
  topology: PublicKey;
  nodeSegmentIdx: number;
}

export interface DeviceInterface {
  // size is the on-disk byte length of the size-prefixed encoding (u16 size +
  // u8 version + body). Populated only when read via deserializeInterfaceSized;
  // zero for legacy enum reads.
  size: number;
  version: number;
  status: number;
  name: string;
  interfaceType: number;
  interfaceCyoa: number;
  interfaceDia: number;
  loopbackType: number;
  bandwidth: bigint;
  cir: bigint;
  mtu: number;
  routingMode: number;
  vlanId: number;
  ipNet: Uint8Array;
  nodeSegmentIdx: number;
  userTunnelEndpoint: boolean;
  flexAlgoNodeSegments?: FlexAlgoNodeSegment[];
}

// On-wire schema version for the size-prefixed Interface format
// (matches Rust's CURRENT_INTERFACE_SCHEMA_VERSION). Note: prior to issue #3660
// this constant gated the legacy enum reader at value 2 (max known disc=1); it
// is now bumped to 4 to match the size-prefixed schema.
const CURRENT_INTERFACE_VERSION = 4;

function deserializeInterface(r: DefensiveReader): DeviceInterface {
  const iface: DeviceInterface = {
    size: 0,
    version: 0,
    status: 0,
    name: "",
    interfaceType: 0,
    interfaceCyoa: 0,
    interfaceDia: 0,
    loopbackType: 0,
    bandwidth: 0n,
    cir: 0n,
    mtu: 0,
    routingMode: 0,
    vlanId: 0,
    ipNet: new Uint8Array(5),
    nodeSegmentIdx: 0,
    userTunnelEndpoint: false,
    flexAlgoNodeSegments: [],
  };

  iface.version = r.readU8();
  if (iface.version > CURRENT_INTERFACE_VERSION - 1) {
    return iface;
  }

  // Discriminants: 0=V1, 1 or 2=V2. Discriminant 3 was a transient V3 format
  // (V2 body + flex_algo_node_segments vec); the type is gone but pre-existing
  // on-chain accounts still contain V3 entries, so we consume the bytes and
  // project to V2 (segments dropped).
  if (iface.version === 0) {
    iface.status = r.readU8();
    iface.name = r.readString();
    iface.interfaceType = r.readU8();
    iface.loopbackType = r.readU8();
    iface.vlanId = r.readU16();
    iface.ipNet = r.readNetworkV4();
    iface.nodeSegmentIdx = r.readU16();
    iface.userTunnelEndpoint = r.readBool();
  } else if (iface.version === 1 || iface.version === 2 || iface.version === 3) {
    iface.status = r.readU8();
    iface.name = r.readString();
    iface.interfaceType = r.readU8();
    iface.interfaceCyoa = r.readU8();
    iface.interfaceDia = r.readU8();
    iface.loopbackType = r.readU8();
    iface.bandwidth = r.readU64();
    iface.cir = r.readU64();
    iface.mtu = r.readU16();
    iface.routingMode = r.readU8();
    iface.vlanId = r.readU16();
    iface.ipNet = r.readNetworkV4();
    iface.nodeSegmentIdx = r.readU16();
    iface.userTunnelEndpoint = r.readBool();
    if (iface.version === 3) {
      const segCount = r.readU32();
      for (let i = 0; i < segCount; i++) {
        if (r.remaining < 34) break;
        readPubkey(r);
        r.readU16();
      }
    }
  }

  return iface;
}

// deserializeInterfaceSized reads a single size-prefixed Interface element.
//
// Wire format: u16 size + u8 version + body, where size includes the 3-byte
// prefix. Forward-compat readers always advance the cursor to start+size after
// reading the known body fields, so unknown future versions are skipped in O(1).
function deserializeInterfaceSized(r: DefensiveReader): DeviceInterface {
  const start = r.offset;
  const size = r.readU16();
  const version = r.readU8();

  // Body fields (current schema, version 4): same order as InterfaceV2, plus
  // a trailing flex_algo_node_segments vec.
  const status = r.readU8();
  const name = r.readString();
  const interfaceType = r.readU8();
  const interfaceCyoa = r.readU8();
  const interfaceDia = r.readU8();
  const loopbackType = r.readU8();
  const bandwidth = r.readU64();
  const cir = r.readU64();
  const mtu = r.readU16();
  const routingMode = r.readU8();
  const vlanId = r.readU16();
  const ipNet = r.readNetworkV4();
  const nodeSegmentIdx = r.readU16();
  const userTunnelEndpoint = r.readBool();
  const segCount = r.readU32();
  const flexAlgoNodeSegments: FlexAlgoNodeSegment[] = [];
  for (let i = 0; i < segCount; i++) {
    if (r.remaining < 34) break; // 32 (pubkey) + 2 (u16) — defensive guard
    flexAlgoNodeSegments.push({
      topology: readPubkey(r),
      nodeSegmentIdx: r.readU16(),
    });
  }

  // Advance to start+size regardless of how many body bytes we consumed.
  const target = start + size;
  if (r.offset < target) {
    r.readBytes(target - r.offset);
  }

  return {
    size,
    version,
    status,
    name,
    interfaceType,
    interfaceCyoa,
    interfaceDia,
    loopbackType,
    bandwidth,
    cir,
    mtu,
    routingMode,
    vlanId,
    ipNet,
    nodeSegmentIdx,
    userTunnelEndpoint,
    flexAlgoNodeSegments,
  };
}

// ---------------------------------------------------------------------------
// Device
// ---------------------------------------------------------------------------

export interface Device {
  accountType: number;
  owner: PublicKey;
  index: bigint;
  bumpSeed: number;
  locationPubKey: PublicKey;
  exchangePubKey: PublicKey;
  deviceType: number;
  publicIp: Uint8Array;
  status: number;
  code: string;
  dzPrefixes: Uint8Array[];
  metricsPublisherPubKey: PublicKey;
  contributorPubKey: PublicKey;
  mgmtVrf: string;
  deprecatedInterfaces: DeviceInterface[];
  referenceCount: number;
  usersCount: number;
  maxUsers: number;
  deviceHealth: number;
  deviceDesiredStatus: number;
  unicastUsersCount: number;
  multicastSubscribersCount: number;
  maxUnicastUsers: number;
  maxMulticastSubscribers: number;
  reservedSeats: number;
  multicastPublishersCount: number;
  maxMulticastPublishers: number;
  // interfaces is the trailing size-prefixed vec parallel to deprecatedInterfaces.
  // For legacy accounts (no trailing bytes), this is rebuilt from
  // deprecatedInterfaces by deserializeDevice. When populated from the wire,
  // length parity with deprecatedInterfaces is enforced.
  interfaces: DeviceInterface[];
  // agentIp is the public address the device's agents connect from, when it is
  // neither publicIp nor an interface address. All zeros means unset, and
  // accounts written before the field existed read as zeros.
  agentIp: Uint8Array;
}

export function deserializeDevice(data: Uint8Array): Device {
  const r = new DefensiveReader(data);
  const accountType = r.readU8();
  const owner = readPubkey(r);
  const index = r.readU128();
  const bumpSeed = r.readU8();
  const locationPubKey = readPubkey(r);
  const exchangePubKey = readPubkey(r);
  const deviceType = r.readU8();
  const publicIp = r.readIPv4();
  const status = r.readU8();
  const code = r.readString();
  const dzPrefixes = r.readNetworkV4Vec();
  const metricsPublisherPubKey = readPubkey(r);
  const contributorPubKey = readPubkey(r);
  const mgmtVrf = r.readString();

  const ifaceLen = r.readU32();
  const deprecatedInterfaces: DeviceInterface[] = [];
  for (let i = 0; i < ifaceLen; i++) {
    deprecatedInterfaces.push(deserializeInterface(r));
  }

  const referenceCount = r.readU32();
  const usersCount = r.readU16();
  const maxUsers = r.readU16();
  const deviceHealth = r.readU8();
  const deviceDesiredStatus = r.readU8();
  const unicastUsersCount = r.readU16();
  const multicastSubscribersCount = r.readU16();
  const maxUnicastUsers = r.readU16();
  const maxMulticastSubscribers = r.readU16();
  const reservedSeats = r.readU16();
  const multicastPublishersCount = r.readU16();
  const maxMulticastPublishers = r.readU16();

  // Trailing interfaces vec (size-prefixed). Empty trailing => rebuild from
  // deprecatedInterfaces. Non-empty trailing whose declared length differs from
  // deprecatedInterfaces length is a corrupt-account condition.
  let interfaces: DeviceInterface[];
  if (r.remaining === 0) {
    interfaces = deprecatedInterfaces.map((legacy) => ({
      ...legacy,
      size: 0,
      version: CURRENT_INTERFACE_VERSION,
      flexAlgoNodeSegments: legacy.flexAlgoNodeSegments
        ? [...legacy.flexAlgoNodeSegments]
        : [],
    }));
  } else {
    const newLen = r.readU32();
    if (newLen !== deprecatedInterfaces.length) {
      throw new Error(
        `Device interfaces length ${newLen} != deprecatedInterfaces length ${deprecatedInterfaces.length}`,
      );
    }
    interfaces = [];
    for (let i = 0; i < newLen; i++) {
      interfaces.push(deserializeInterfaceSized(r));
    }
  }
  const agentIp = r.readIPv4();

  return {
    accountType,
    owner,
    index,
    bumpSeed,
    locationPubKey,
    exchangePubKey,
    deviceType,
    publicIp,
    status,
    code,
    dzPrefixes,
    metricsPublisherPubKey,
    contributorPubKey,
    mgmtVrf,
    deprecatedInterfaces,
    referenceCount,
    usersCount,
    maxUsers,
    deviceHealth,
    deviceDesiredStatus,
    unicastUsersCount,
    multicastSubscribersCount,
    maxUnicastUsers,
    maxMulticastSubscribers,
    reservedSeats,
    multicastPublishersCount,
    maxMulticastPublishers,
    interfaces,
    agentIp,
  };
}

// ---------------------------------------------------------------------------
// Link
// ---------------------------------------------------------------------------

export interface Link {
  accountType: number;
  owner: PublicKey;
  index: bigint;
  bumpSeed: number;
  sideAPubKey: PublicKey;
  sideZPubKey: PublicKey;
  linkType: number;
  bandwidth: bigint;
  mtu: number;
  delayNs: bigint;
  jitterNs: bigint;
  tunnelId: number;
  tunnelNet: Uint8Array;
  status: number;
  code: string;
  contributorPubKey: PublicKey;
  sideAIfaceName: string;
  sideZIfaceName: string;
  delayOverrideNs: bigint;
  linkHealth: number;
  linkDesiredStatus: number;
}

export function deserializeLink(data: Uint8Array): Link {
  const r = new DefensiveReader(data);
  return {
    accountType: r.readU8(),
    owner: readPubkey(r),
    index: r.readU128(),
    bumpSeed: r.readU8(),
    sideAPubKey: readPubkey(r),
    sideZPubKey: readPubkey(r),
    linkType: r.readU8(),
    bandwidth: r.readU64(),
    mtu: r.readU32(),
    delayNs: r.readU64(),
    jitterNs: r.readU64(),
    tunnelId: r.readU16(),
    tunnelNet: r.readNetworkV4(),
    status: r.readU8(),
    code: r.readString(),
    contributorPubKey: readPubkey(r),
    sideAIfaceName: r.readString(),
    sideZIfaceName: r.readString(),
    delayOverrideNs: r.readU64(),
    linkHealth: r.readU8(),
    linkDesiredStatus: r.readU8(),
  };
}

// ---------------------------------------------------------------------------
// User
// ---------------------------------------------------------------------------

export interface User {
  accountType: number;
  owner: PublicKey;
  index: bigint;
  bumpSeed: number;
  userType: number;
  tenantPubKey: PublicKey;
  devicePubKey: PublicKey;
  cyoaType: number;
  clientIp: Uint8Array;
  dzIp: Uint8Array;
  tunnelId: number;
  tunnelNet: Uint8Array;
  status: number;
  publishers: PublicKey[];
  subscribers: PublicKey[];
  validatorPubKey: PublicKey;
  tunnelEndpoint: Uint8Array;
  tunnelFlags: number;
  bgpStatus: number;
  lastBgpUpAt: bigint;
  lastBgpReportedAt: bigint;
  /**
   * Smoothed BGP TCP RTT in nanoseconds, as last reported by the device agent.
   * 0 means no sample. Same unit as Link.delayNs.
   */
  bgpRttNs: bigint;
  /**
   * EdgeSeat Feeds whose per-feed seats this user consumed at connect (empty if none). Occupies
   * the former scalar feedPk slot, which was never written with a real feed on any cluster.
   */
  feedPks: PublicKey[];
  accessPassPubKey: PublicKey;
  holdsPassSeat: boolean;
}

export function deserializeUser(data: Uint8Array): User {
  const r = new DefensiveReader(data);
  const u: User = {
    accountType: r.readU8(),
    owner: readPubkey(r),
    index: r.readU128(),
    bumpSeed: r.readU8(),
    userType: r.readU8(),
    tenantPubKey: readPubkey(r),
    devicePubKey: readPubkey(r),
    cyoaType: r.readU8(),
    clientIp: r.readIPv4(),
    dzIp: r.readIPv4(),
    tunnelId: r.readU16(),
    tunnelNet: r.readNetworkV4(),
    status: r.readU8(),
    publishers: readPubkeyVec(r),
    subscribers: readPubkeyVec(r),
    validatorPubKey: readPubkey(r),
    tunnelEndpoint: r.readIPv4(),
    tunnelFlags: r.readU8(),
    bgpStatus: r.readU8(),
    lastBgpUpAt: r.readU64(),
    lastBgpReportedAt: r.readU64(),
    // DefensiveReader returns 0n on EOF, so old accounts that predate
    // bgpRttNs deserialize with the field defaulted to 0.
    bgpRttNs: r.readU64(),
    // Old-layout accounts carry 32 zero bytes here (the never-written scalar feedPk slot), which
    // read as an empty vec with the leftover zero bytes ignored as trailing data. readPubkeyVec
    // returns [] on EOF, so accounts predating the slot default to empty too.
    feedPks: readPubkeyVec(r),
    accessPassPubKey: PublicKey.default,
    holdsPassSeat: true,
  };
  // When fewer than 32 bytes remain, the program skips the rest of the account. It then reads
  // holdsPassSeat as true. An account in the old feed_pk layout ends with 28 zero bytes here.
  if (r.remaining >= 32) {
    u.accessPassPubKey = readPubkey(r);
    if (r.remaining >= 1) {
      u.holdsPassSeat = r.readU8() !== 0;
    }
  }
  return u;
}

// ---------------------------------------------------------------------------
// MulticastGroup
// ---------------------------------------------------------------------------

export interface MulticastGroup {
  accountType: number;
  owner: PublicKey;
  index: bigint;
  bumpSeed: number;
  tenantPubKey: PublicKey;
  multicastIp: Uint8Array;
  maxBandwidth: bigint;
  status: number;
  code: string;
  publisherCount: number;
  subscriberCount: number;
  /** The BuilderBond that created the group, or the default key for a group an admin created. */
  bondRef: PublicKey;
  private: boolean;
  maxPublishers: number;
  maxSubscribers: number;
  feedCount: number;
  /** The roles that `doublezero connect ibrl` joins automatically, as MULTICAST_GROUP_AUTOSUBSCRIBE_* bits. */
  autosubscribe: number;
}

/** MulticastGroup.autosubscribe bit: subscribe a user that the access pass allows to subscribe. */
export const MULTICAST_GROUP_AUTOSUBSCRIBE_SUBSCRIBER = 0x01;
/** MulticastGroup.autosubscribe bit: publish for a user that the access pass allows to publish. */
export const MULTICAST_GROUP_AUTOSUBSCRIBE_PUBLISHER = 0x02;

export function deserializeMulticastGroup(data: Uint8Array): MulticastGroup {
  const r = new DefensiveReader(data);
  const mg: MulticastGroup = {
    accountType: r.readU8(),
    owner: readPubkey(r),
    index: r.readU128(),
    bumpSeed: r.readU8(),
    tenantPubKey: readPubkey(r),
    multicastIp: r.readIPv4(),
    maxBandwidth: r.readU64(),
    status: r.readU8(),
    code: r.readString(),
    publisherCount: r.readU32(),
    subscriberCount: r.readU32(),
    // A group created before the field existed ends here, and the reader throws past the end.
    bondRef: r.remaining >= 32 ? readPubkey(r) : PublicKey.default,
    private: false,
    maxPublishers: 0,
    maxSubscribers: 0,
    feedCount: 0,
    autosubscribe: 0,
  };
  if (r.remaining >= 9) {
    mg.private = r.readU8() !== 0;
    mg.maxPublishers = r.readU32();
    mg.maxSubscribers = r.readU32();
  }
  if (r.remaining >= 4) {
    mg.feedCount = r.readU32();
  }
  if (r.remaining >= 1) {
    mg.autosubscribe = r.readU8();
  }
  return mg;
}

// ---------------------------------------------------------------------------
// ProgramConfig
// ---------------------------------------------------------------------------

export interface ProgramVersion {
  major: number;
  minor: number;
  patch: number;
}

export interface ProgramConfig {
  accountType: number;
  bumpSeed: number;
  version: ProgramVersion;
  minCompatVersion: ProgramVersion;
}

function deserializeProgramVersion(r: DefensiveReader): ProgramVersion {
  return {
    major: r.readU32(),
    minor: r.readU32(),
    patch: r.readU32(),
  };
}

export function deserializeProgramConfig(data: Uint8Array): ProgramConfig {
  const r = new DefensiveReader(data);
  return {
    accountType: r.readU8(),
    bumpSeed: r.readU8(),
    version: deserializeProgramVersion(r),
    minCompatVersion: deserializeProgramVersion(r),
  };
}

// ---------------------------------------------------------------------------
// Contributor
// ---------------------------------------------------------------------------

export interface Contributor {
  accountType: number;
  owner: PublicKey;
  index: bigint;
  bumpSeed: number;
  status: number;
  code: string;
  referenceCount: number;
  opsManagerPk: PublicKey;
}

export function deserializeContributor(data: Uint8Array): Contributor {
  const r = new DefensiveReader(data);
  return {
    accountType: r.readU8(),
    owner: readPubkey(r),
    index: r.readU128(),
    bumpSeed: r.readU8(),
    status: r.readU8(),
    code: r.readString(),
    referenceCount: r.readU32(),
    opsManagerPk: readPubkey(r),
  };
}

// ---------------------------------------------------------------------------
// Tenant
// ---------------------------------------------------------------------------

export interface Tenant {
  accountType: number;
  owner: PublicKey;
  bumpSeed: number;
  code: string;
  vrfId: number;
  referenceCount: number;
  administrators: PublicKey[];
  paymentStatus: number;
  tokenAccount: PublicKey;
  metroRouting: boolean;
  routeLiveness: boolean;
  billingDiscriminant: number;
  billingRate: bigint;
  billingLastDeductionDzEpoch: bigint;
}

const TENANT_PAYMENT_STATUS_NAMES: Record<number, string> = {
  0: "delinquent",
  1: "paid",
};
export function tenantPaymentStatusString(v: number): string {
  return TENANT_PAYMENT_STATUS_NAMES[v] ?? "unknown";
}

export function deserializeTenant(data: Uint8Array): Tenant {
  const r = new DefensiveReader(data);
  return {
    accountType: r.readU8(),
    owner: readPubkey(r),
    bumpSeed: r.readU8(),
    code: r.readString(),
    vrfId: r.readU16(),
    referenceCount: r.readU32(),
    administrators: readPubkeyVec(r),
    paymentStatus: r.readU8(),
    tokenAccount: readPubkey(r),
    metroRouting: r.readU8() !== 0,
    routeLiveness: r.readU8() !== 0,
    billingDiscriminant: r.readU8(),
    billingRate: r.readU64(),
    billingLastDeductionDzEpoch: r.readU64(),
  };
}

// ---------------------------------------------------------------------------
// AccessPass
// ---------------------------------------------------------------------------

// AccessPassType discriminants
export const ACCESS_PASS_TYPE_PREPAID = 0;
export const ACCESS_PASS_TYPE_SOLANA_VALIDATOR = 1;
export const ACCESS_PASS_TYPE_SOLANA_RPC = 2;
export const ACCESS_PASS_TYPE_OTHERS = 3;
export const ACCESS_PASS_TYPE_EDGE_SEAT = 4;

// One purchased SKU seat on an EdgeSeat access pass, carrying a feed's whole billing state. The cap
// is maxUsers before windowEnd and maxFutureUsers from windowEnd until terminatesAt, when the feed
// is removed from the pass. currentUsers is the live count. anniversaryDay is the original start
// day-of-month (1..=31) for drift-free renewals. windowEnd and terminatesAt are unix seconds.
export interface FeedSeat {
  feedKey: PublicKey;
  maxUsers: number;
  maxFutureUsers: number;
  currentUsers: number;
  anniversaryDay: number;
  windowEnd: bigint;
  terminatesAt: bigint;
}

export interface AccessPass {
  accountType: number;
  owner: PublicKey;
  bumpSeed: number;
  accessPassType: number;
  associatedPubkey: PublicKey | null; // for SolanaValidator, SolanaRPC
  othersTypeName: string; // for Others variant
  othersKey: string; // for Others variant
  feedSeats: FeedSeat[]; // for EdgeSeat variant
  clientIp: Uint8Array;
  userPayer: PublicKey;
  lastAccessEpoch: bigint;
  connectionCount: number;
  status: number;
  mGroupPubAllowlist: PublicKey[];
  mGroupSubAllowlist: PublicKey[];
  flags: number;
  tenantAllowlist: PublicKey[];
  unicastUserCount: number;
  maxUnicastUsers: number;
  // The program names this field public_multicast_user_count. It leaves out the users that
  // hold no pass seat.
  multicastUserCount: number;
  // The program names this field max_public_multicast_users. It caps the users that hold a pass seat.
  maxMulticastUsers: number;
}

export function deserializeAccessPass(data: Uint8Array): AccessPass {
  const r = new DefensiveReader(data);
  const accountType = r.readU8();
  const owner = readPubkey(r);
  const bumpSeed = r.readU8();
  const accessPassType = r.readU8();
  let associatedPubkey: PublicKey | null = null;
  let othersTypeName = "";
  let othersKey = "";
  const feedSeats: FeedSeat[] = [];
  // SolanaValidator and SolanaRPC carry an associated pubkey.
  if (accessPassType === 1 || accessPassType === 2) {
    associatedPubkey = readPubkey(r);
  }
  // Others carries two strings (type_name, key).
  else if (accessPassType === 3) {
    othersTypeName = r.readString();
    othersKey = r.readString();
  }
  // EdgeSeat carries a Vec<FeedSeat>: u32 count, then each FeedSeat is 52 bytes:
  // feed_key (32) + max_users (u8) + max_future_users (u8) + current_users (u8) +
  // anniversary_day (u8) + window_end (i64) + terminates_at (i64).
  else if (accessPassType === 4) {
    const count = r.readU32();
    for (let i = 0; i < count; i++) {
      feedSeats.push({
        feedKey: readPubkey(r),
        maxUsers: r.readU8(),
        maxFutureUsers: r.readU8(),
        currentUsers: r.readU8(),
        anniversaryDay: r.readU8(),
        // readU64 is unsigned; reinterpret the sign bit for the i64 timestamps.
        windowEnd: BigInt.asIntN(64, r.readU64()),
        terminatesAt: BigInt.asIntN(64, r.readU64()),
      });
    }
  }
  // Prepaid (0) carries no associated data.
  const clientIp = r.readIPv4();
  const userPayer = readPubkey(r);
  const lastAccessEpoch = r.readU64();
  const connectionCount = r.readU16();
  const status = r.readU8();
  const mGroupPubAllowlist = readPubkeyVec(r);
  const mGroupSubAllowlist = readPubkeyVec(r);
  const flags = r.readU8();
  const tenantAllowlist = readPubkeyVec(r);
  const unicastUserCount = r.readU16();
  // Caps default to 1 when absent (pre-migration accounts), matching the program's unwrap_or(1).
  const maxUnicastUsers = r.remaining >= 2 ? r.readU16() : 1;
  const multicastUserCount = r.readU16();
  const maxMulticastUsers = r.remaining >= 2 ? r.readU16() : 1;
  return {
    accountType,
    owner,
    bumpSeed,
    accessPassType,
    associatedPubkey,
    othersTypeName,
    othersKey,
    feedSeats,
    clientIp,
    userPayer,
    lastAccessEpoch,
    connectionCount,
    status,
    mGroupPubAllowlist,
    mGroupSubAllowlist,
    flags,
    tenantAllowlist,
    unicastUserCount,
    maxUnicastUsers,
    multicastUserCount,
    maxMulticastUsers,
  };
}

// ---------------------------------------------------------------------------
// Permission
// ---------------------------------------------------------------------------

// Permission flag bitmask constants (bit positions in the u128 permissions field).
export const PERMISSION_FLAG_FOUNDATION = 1n << 0n;
export const PERMISSION_FLAG_PERMISSION_ADMIN = 1n << 1n;
export const PERMISSION_FLAG_GLOBALSTATE_ADMIN = 1n << 13n;
export const PERMISSION_FLAG_CONTRIBUTOR_ADMIN = 1n << 14n;
export const PERMISSION_FLAG_INFRA_ADMIN = 1n << 2n;
export const PERMISSION_FLAG_NETWORK_ADMIN = 1n << 3n;
export const PERMISSION_FLAG_TENANT_ADMIN = 1n << 4n;
export const PERMISSION_FLAG_MULTICAST_ADMIN = 1n << 5n;
export const PERMISSION_FLAG_FEED_AUTHORITY = 1n << 6n;
export const PERMISSION_FLAG_ACTIVATOR = 1n << 7n;
export const PERMISSION_FLAG_SENTINEL = 1n << 8n;
export const PERMISSION_FLAG_USER_ADMIN = 1n << 9n;
export const PERMISSION_FLAG_ACCESS_PASS_ADMIN = 1n << 10n;
export const PERMISSION_FLAG_HEALTH_ORACLE = 1n << 11n;
export const PERMISSION_FLAG_QA = 1n << 12n;
export const PERMISSION_FLAG_TOPOLOGY_ADMIN = 1n << 15n;
export const PERMISSION_FLAG_RESOURCE_ADMIN = 1n << 16n;
export const PERMISSION_FLAG_INDEX_ADMIN = 1n << 17n;
export const PERMISSION_FLAG_BOND_ORACLE = 1n << 18n;

const PERMISSION_STATUS_NAMES: Record<number, string> = {
  0: "none",
  1: "activated",
  2: "suspended",
  3: "deleting",
};
export function permissionStatusString(v: number): string {
  return PERMISSION_STATUS_NAMES[v] ?? "unknown";
}

export interface Permission {
  accountType: number;
  owner: PublicKey;
  bumpSeed: number;
  status: number;
  userPayer: PublicKey;
  permissions: bigint;
}

export function deserializePermission(data: Uint8Array): Permission {
  const r = new DefensiveReader(data);
  const accountType = r.readU8();
  const owner = readPubkey(r);
  const bumpSeed = r.readU8();
  const status = r.readU8();
  const userPayer = readPubkey(r);
  // u128 stored as two u64 little-endian: lo then hi
  const lo = r.readU64();
  const hi = r.readU64();
  const permissions = lo | (hi << 64n);
  return {
    accountType,
    owner,
    bumpSeed,
    status,
    userPayer,
    permissions,
  };
}

// ---------------------------------------------------------------------------
// Feed
// ---------------------------------------------------------------------------

// Serviceability catalog entry: one SKU scoped to a single metro (exchange), holding the
// multicast groups joinable there. One feed_key is one feed in one metro.
export interface Feed {
  accountType: number;
  owner: PublicKey;
  bumpSeed: number;
  code: string;
  name: string;
  exchange: PublicKey;
  groups: PublicKey[];
  // RFC-29. Absent from feeds written before RFC-29, which decode with these defaulted and
  // status "active".
  builder: PublicKey;
  bondRef: PublicKey;
  specId: string;
  slaHash: Uint8Array;
  committedRateBitsPerSec: bigint;
  status: number;
  // Who halted the feed, the default key when it is not halted. Appended after status, so a feed
  // written before it reads as halted by nobody, which is right: it cannot have been halted.
  haltedBy: PublicKey;
  // When the retirement notice elapses, zero when the feed is not retiring. Appended after
  // haltedBy, so a feed written before it reads as not retiring, which is right.
  retiresAt: bigint;
  feedChain: number;
}

// Feed lifecycle. Matches FeedStatus in the Rust program.
export const FEED_STATUS_PENDING = 0;
export const FEED_STATUS_ACTIVE = 1;
export const FEED_STATUS_HALTED = 2;
export const FEED_STATUS_RETIRED = 3;
export const FEED_STATUS_RETIRING = 4;

export const FEED_CHAIN_UNSPECIFIED = 0;
export const FEED_CHAIN_SOLANA = 1;
export const FEED_CHAIN_HYPERLIQUID = 2;

export function deserializeFeed(data: Uint8Array): Feed {
  const r = new DefensiveReader(data);
  const accountType = r.readU8();
  const owner = readPubkey(r);
  const bumpSeed = r.readU8();
  const code = r.readString();
  const name = r.readString();
  // A feed serves one metro: an exchange pubkey followed by a Vec<Pubkey> of joinable groups.
  const exchange = readPubkey(r);
  const groups = readPubkeyVec(r);
  // RFC-29 tail. DefensiveReader returns zeros past EOF, so a feed written before RFC-29 lands
  // here with every field defaulted. Read the flag before the tail, not after: the tail reads
  // themselves leave `remaining` at zero either way.
  const hasRfc29Tail = r.remaining > 0;
  const builder = readPubkey(r);
  const bondRef = readPubkey(r);
  const specId = r.readString();
  const slaHash = r.readBytes(32);
  const committedRateBitsPerSec = r.readU64();
  // Not "pending": a feed written before RFC-29 has no status byte, and reading one as pending
  // would show every live catalog feed as out of service.
  const status = hasRfc29Tail ? r.readU8() : FEED_STATUS_ACTIVE;
  const haltedBy = readPubkey(r);
  // readU64 is unsigned; reinterpret the sign bit, as the seat timestamps above do.
  const retiresAt = BigInt.asIntN(64, r.readU64());
  const feedChain = r.readU8();
  return {
    accountType,
    owner,
    bumpSeed,
    code,
    name,
    exchange,
    groups,
    builder,
    bondRef,
    specId,
    slaHash,
    committedRateBitsPerSec,
    status,
    haltedBy,
    retiresAt,
    feedChain,
  };
}
