/**
 * Fixture-based compatibility tests.
 */

import { describe, expect, test } from "bun:test";
import { readFileSync } from "fs";
import { join } from "path";
import { PublicKey } from "@solana/web3.js";
import {
  deserializeGlobalState,
  deserializeGlobalConfig,
  deserializeLocation,
  deserializeExchange,
  deserializeDevice,
  deserializeLink,
  deserializeUser,
  deserializeMulticastGroup,
  deserializeProgramConfig,
  deserializeContributor,
  deserializeAccessPass,
  deserializeTenant,
  deserializeFeed,
  FEED_CHAIN_HYPERLIQUID,
  FEED_CHAIN_UNSPECIFIED,
  FEED_STATUS_ACTIVE,
  FEED_STATUS_PENDING,
  FEED_STATUS_RETIRING,
} from "../state.js";

const FIXTURES_DIR = join(
  __dirname,
  "..",
  "..",
  "..",
  "testdata",
  "fixtures",
);

interface FieldValue {
  name: string;
  value: string;
  typ: string;
}

interface FixtureMeta {
  name: string;
  account_type: number;
  fields: FieldValue[];
}

function loadFixture(name: string): [Uint8Array, FixtureMeta] {
  const binData = new Uint8Array(
    readFileSync(join(FIXTURES_DIR, `${name}.bin`)),
  );
  const meta: FixtureMeta = JSON.parse(
    readFileSync(join(FIXTURES_DIR, `${name}.json`), "utf-8"),
  );
  return [binData, meta];
}

function formatIPv4(bytes: Uint8Array): string {
  return `${bytes[0]}.${bytes[1]}.${bytes[2]}.${bytes[3]}`;
}

function formatNetworkV4(bytes: Uint8Array): string {
  return `${bytes[0]}.${bytes[1]}.${bytes[2]}.${bytes[3]}/${bytes[4]}`;
}

function assertFields(
  fields: FieldValue[],
  got: Record<string, unknown>,
): void {
  for (const f of fields) {
    if (!(f.name in got)) continue;
    const actual = got[f.name];
    if (f.typ === "u8" || f.typ === "u16" || f.typ === "u32") {
      expect(actual).toBe(Number(f.value));
    } else if (f.typ === "u64" || f.typ === "u128" || f.typ === "i64") {
      expect(actual).toBe(BigInt(f.value));
    } else if (f.typ === "pubkey") {
      expect((actual as PublicKey).toBase58()).toBe(f.value);
    } else if (f.typ === "string") {
      expect(actual).toBe(f.value);
    } else if (f.typ === "bool") {
      expect(actual).toBe(f.value === "true");
    }
  }
}

describe("GlobalState fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("global_state");
    // assertFields skips a fixture field the object below does not name, so pin the fixture's
    // field list: a field added to GlobalState fails here until it is asserted or is
    // deliberately left out.
    expect(meta.fields.map((f) => f.name)).toEqual([
      "AccountType",
      "BumpSeed",
      "AccountIndex",
      "FoundationAllowlistLen",
      "FoundationAllowlist0",
      "DeviceAllowlistLen",
      "UserAllowlistLen",
      "ActivatorAuthorityPk",
      "SentinelAuthorityPk",
      "ContributorAirdropLamports",
      "UserAirdropLamports",
      "HealthOraclePk",
      "QaAllowlistLen",
      "QaAllowlist0",
      "FeatureFlags",
      "FeedAuthorityPk",
      "IpVerifierAuthorityPk",
    ]);
    const gs = deserializeGlobalState(data);
    assertFields(meta.fields, {
      AccountType: gs.accountType,
      BumpSeed: gs.bumpSeed,
      ContributorAirdropLamports: gs.contributorAirdropLamports,
      UserAirdropLamports: gs.userAirdropLamports,
      ActivatorAuthorityPk: gs.activatorAuthorityPk,
      SentinelAuthorityPk: gs.sentinelAuthorityPk,
      HealthOraclePk: gs.healthOraclePk,
      FeedAuthorityPk: gs.feedAuthorityPk,
      IpVerifierAuthorityPk: gs.ipVerifierAuthorityPk,
    });
  });

  test("pre-RFC-27 account decodes the verifier authority to the default pubkey", () => {
    // ip_verifier_authority_pk is appended, so account data written before RFC-27 simply ends
    // after feed_authority_pk. That must decode, not throw: the default pubkey is what "no
    // verifier configured" looks like everywhere else.
    const [data] = loadFixture("global_state");
    const preUpgrade = data.slice(0, data.length - 32);
    const gs = deserializeGlobalState(preUpgrade);
    expect(gs.ipVerifierAuthorityPk.equals(PublicKey.default)).toBe(true);
    // The field before it still decodes, so the truncation landed where it was meant to.
    expect(gs.feedAuthorityPk.equals(PublicKey.default)).toBe(false);
  });
});

describe("GlobalConfig fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("global_config");
    const gc = deserializeGlobalConfig(data);
    assertFields(meta.fields, {
      AccountType: gc.accountType,
      Owner: gc.owner,
      BumpSeed: gc.bumpSeed,
      LocalAsn: gc.localAsn,
      RemoteAsn: gc.remoteAsn,
      NextBgpCommunity: gc.nextBgpCommunity,
    });
  });
});

describe("Location fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("location");
    const loc = deserializeLocation(data);
    assertFields(meta.fields, {
      AccountType: loc.accountType,
      Owner: loc.owner,
      BumpSeed: loc.bumpSeed,
      LocId: loc.locId,
      Status: loc.status,
      ReferenceCount: loc.referenceCount,
    });
  });
});

describe("Exchange fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("exchange");
    const ex = deserializeExchange(data);
    assertFields(meta.fields, {
      AccountType: ex.accountType,
      Owner: ex.owner,
      BumpSeed: ex.bumpSeed,
      BgpCommunity: ex.bgpCommunity,
      Status: ex.status,
      ReferenceCount: ex.referenceCount,
      Device1Pk: ex.device1Pk,
      Device2Pk: ex.device2Pk,
    });
  });
});

// Matches Rust CURRENT_INTERFACE_SCHEMA_VERSION; private in state.ts so re-stated here.
const CURRENT_INTERFACE_VERSION = 4;

// Recompute on-disk byte size for a Interface element so tests don't bake
// magic body byte counts. Layout matches Rust Interface::serialize_body
// (interface.rs:641-658): u16 size + u8 version (3-byte prefix) +
// u8 status + (u32+len) name + 4*u8 + u64*2 + u16 + u8 + u16 + 5-byte ip_net +
// u16 + u8 + (u32+34*N) flex_algo_node_segments.
function expectedInterfaceSize(ni: {
  name: string;
  flexAlgoNodeSegments?: Array<unknown>;
}): number {
  const flexLen = ni.flexAlgoNodeSegments?.length ?? 0;
  const body = 1 + (4 + ni.name.length) + 1 + 1 + 1 + 1 + 8 + 8 + 2 + 1 + 2 + 5 + 2 + 1 + (4 + 34 * flexLen);
  return 3 + body;
}

describe("Device fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("device");
    const dev = deserializeDevice(data);
    assertFields(meta.fields, {
      AccountType: dev.accountType,
      Owner: dev.owner,
      Index: dev.index,
      BumpSeed: dev.bumpSeed,
      DeviceType: dev.deviceType,
      Status: dev.status,
      Code: dev.code,
      MgmtVrf: dev.mgmtVrf,
      ReferenceCount: dev.referenceCount,
      UsersCount: dev.usersCount,
      MaxUsers: dev.maxUsers,
      DeviceHealth: dev.deviceHealth,
      DesiredStatus: dev.deviceDesiredStatus,
      UnicastUsersCount: dev.unicastUsersCount,
      MulticastSubscribersCount: dev.multicastSubscribersCount,
      MaxUnicastUsers: dev.maxUnicastUsers,
      MaxMulticastSubscribers: dev.maxMulticastSubscribers,
      MulticastPublishersCount: dev.multicastPublishersCount,
      MaxMulticastPublishers: dev.maxMulticastPublishers,
      ReservedSeats: dev.reservedSeats,
      MetricsPublisherPk: dev.metricsPublisherPubKey,
      ContributorPk: dev.contributorPubKey,
    });

    // index
    expect(dev.index).toBe(7n);

    // publicIp
    expect(formatIPv4(dev.publicIp)).toBe("203.0.113.1");
    expect(formatIPv4(dev.agentIp)).toBe("203.0.113.9");

    // code
    expect(dev.code).toBe("dz1");

    // mgmtVrf
    expect(dev.mgmtVrf).toBe("mgmt");

    // dzPrefixes
    expect(dev.dzPrefixes).toHaveLength(1);
    expect(formatNetworkV4(dev.dzPrefixes[0])).toBe("10.10.0.0/24");

    // Legacy slot is the V2 projection of interfaces (always V2 per #3653);
    // both entries carry version 1 and no FlexAlgoNodeSegments.
    expect(dev.deprecatedInterfaces).toHaveLength(2);
    const iface0 = dev.deprecatedInterfaces[0];
    expect(iface0.version).toBe(1);
    expect(iface0.status).toBe(3);
    expect(iface0.name).toBe("Loopback0");
    expect(iface0.interfaceType).toBe(1);
    expect(iface0.interfaceCyoa).toBe(0);
    expect(iface0.interfaceDia).toBe(0);
    expect(iface0.loopbackType).toBe(1);
    expect(iface0.mtu).toBe(9000);
    expect(iface0.flexAlgoNodeSegments).toEqual([]);
    expect(formatNetworkV4(iface0.ipNet)).toBe("10.0.0.1/32");
    expect(iface0.nodeSegmentIdx).toBe(100);
    expect(iface0.userTunnelEndpoint).toBe(false);

    const iface1 = dev.deprecatedInterfaces[1];
    expect(iface1.version).toBe(1);
    expect(iface1.status).toBe(3);
    expect(iface1.name).toBe("Ethernet1");
    expect(iface1.interfaceType).toBe(2);
    expect(iface1.interfaceCyoa).toBe(1);
    expect(iface1.interfaceDia).toBe(1);
    expect(iface1.loopbackType).toBe(0);
    expect(iface1.bandwidth).toBe(10000000000n);
    expect(iface1.cir).toBe(5000000000n);
    expect(iface1.mtu).toBe(9000);
    expect(iface1.routingMode).toBe(1);
    expect(iface1.vlanId).toBe(100);
    expect(formatNetworkV4(iface1.ipNet)).toBe("172.16.0.1/30");
    expect(iface1.nodeSegmentIdx).toBe(200);
    expect(iface1.userTunnelEndpoint).toBe(true);

    // Trailing interfaces vec carries the full V4 Interface bodies.
    expect(dev.interfaces).toHaveLength(2);
    const ni0 = dev.interfaces[0];
    expect(ni0.version).toBe(CURRENT_INTERFACE_VERSION);
    expect(ni0.name).toBe("Loopback0");
    expect(ni0.loopbackType).toBe(1); // Vpnv4
    expect(ni0.flexAlgoNodeSegments).toHaveLength(1);
    expect(ni0.flexAlgoNodeSegments![0].nodeSegmentIdx).toBe(300);
    expect(ni0.size).toBe(expectedInterfaceSize(ni0));

    const ni1 = dev.interfaces[1];
    expect(ni1.version).toBe(CURRENT_INTERFACE_VERSION);
    expect(ni1.name).toBe("Ethernet1");
    expect(ni1.userTunnelEndpoint).toBe(true);
    expect(ni1.flexAlgoNodeSegments).toEqual([]);
    expect(ni1.size).toBe(expectedInterfaceSize(ni1));
  });
});

// Pre-#3667 on-disk format: legacy `interfaces` vec only, no trailing
// `interfaces`. SDK rebuilds interfaces from the legacy vec, stamping
// each entry with version=CURRENT_INTERFACE_VERSION and size=0.
describe("Device legacy fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("device_legacy");
    const dev = deserializeDevice(data);
    expect(meta.name).toBe("DeviceLegacy");

    // Legacy slot mirrors the original V1+V2 hand-serialized shape.
    expect(dev.deprecatedInterfaces).toHaveLength(2);
    expect(dev.deprecatedInterfaces[0].version).toBe(0); // V1
    expect(dev.deprecatedInterfaces[0].name).toBe("Loopback0");
    expect(dev.deprecatedInterfaces[1].version).toBe(1); // V2
    expect(dev.deprecatedInterfaces[1].name).toBe("Ethernet1");

    // Rebuilt interfaces: same field values as the legacy entries, but
    // stamped with the current schema version and zero on-disk size.
    expect(dev.interfaces).toHaveLength(2);
    for (const ni of dev.interfaces) {
      expect(ni.version).toBe(CURRENT_INTERFACE_VERSION);
      expect(ni.size).toBe(0);
      expect(ni.flexAlgoNodeSegments).toEqual([]);
    }
    expect(dev.interfaces[0].name).toBe("Loopback0");
    expect(dev.interfaces[0].loopbackType).toBe(1); // Vpnv4
    expect(dev.interfaces[1].name).toBe("Ethernet1");
    expect(dev.interfaces[1].userTunnelEndpoint).toBe(true);
    // Written before agentIp existed: reads as unset.
    expect(formatIPv4(dev.agentIp)).toBe("0.0.0.0");
  });
});

// Same on-disk shape as device.bin, but the last trailing-vec element is
// doctored with version=5 and 8 trailing junk bytes. SDK reads the known body
// fields then advances to start+size, skipping the junk.
describe("Device future-version fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("device_future_version");
    const dev = deserializeDevice(data);
    expect(meta.name).toBe("DeviceFutureVersion");

    expect(dev.interfaces).toHaveLength(2);
    const ni0 = dev.interfaces[0];
    expect(ni0.version).toBe(CURRENT_INTERFACE_VERSION);
    expect(ni0.name).toBe("Loopback0");
    expect(ni0.flexAlgoNodeSegments).toHaveLength(1);

    // Doctored element: future version stamp + 8 trailing junk bytes the reader
    // skips via seek(start+size).
    const ni1 = dev.interfaces[1];
    expect(ni1.version).toBe(5);
    expect(ni1.size).toBe(expectedInterfaceSize(ni1) + 8);
    expect(ni1.name).toBe("Ethernet1");
    expect(ni1.userTunnelEndpoint).toBe(true);
    // agentIp follows the skipped junk.
    expect(formatIPv4(dev.agentIp)).toBe("203.0.113.9");
  });
});

describe("Link fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("link");
    const lk = deserializeLink(data);
    assertFields(meta.fields, {
      AccountType: lk.accountType,
      Owner: lk.owner,
      BumpSeed: lk.bumpSeed,
      LinkType: lk.linkType,
      Bandwidth: lk.bandwidth,
      Mtu: lk.mtu,
      DelayNs: lk.delayNs,
      JitterNs: lk.jitterNs,
      TunnelId: lk.tunnelId,
      Status: lk.status,
      ContributorPk: lk.contributorPubKey,
      DelayOverrideNs: lk.delayOverrideNs,
      LinkHealth: lk.linkHealth,
      DesiredStatus: lk.linkDesiredStatus,
    });
  });
});

describe("User fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("user");
    const u = deserializeUser(data);
    assertFields(meta.fields, {
      AccountType: u.accountType,
      Owner: u.owner,
      BumpSeed: u.bumpSeed,
      UserType: u.userType,
      TenantPk: u.tenantPubKey,
      DevicePk: u.devicePubKey,
      CyoaType: u.cyoaType,
      TunnelId: u.tunnelId,
      Status: u.status,
      ValidatorPubkey: u.validatorPubKey,
      TunnelFlags: u.tunnelFlags,
      BgpStatus: u.bgpStatus,
      LastBgpUpAt: u.lastBgpUpAt,
      LastBgpReportedAt: u.lastBgpReportedAt,
      BgpRttNs: u.bgpRttNs,
    });
    // feed_pks is a pubkey vec; assert length and elements against the meta entries.
    const feedPksLen = Number(
      meta.fields.find((f) => f.name === "FeedPksLen")?.value,
    );
    expect(u.feedPks.length).toBe(feedPksLen);
    for (let i = 0; i < feedPksLen; i++) {
      const expected = meta.fields.find((f) => f.name === `FeedPks${i}`)?.value;
      expect(expected).toBeDefined();
      expect(u.feedPks[i].toBase58()).toBe(expected!);
    }
    const expectedAccessPass = meta.fields.find(
      (f) => f.name === "AccessPassPk",
    )?.value;
    expect(expectedAccessPass).toBeDefined();
    expect(u.accessPassPubKey.toBase58()).toBe(expectedAccessPass!);
    const expectedHoldsPassSeat = meta.fields.find(
      (f) => f.name === "HoldsPassSeat",
    )?.value;
    expect(expectedHoldsPassSeat).toBeDefined();
    expect(String(u.holdsPassSeat)).toBe(expectedHoldsPassSeat!);
  });

  test("backward compat: old layout yields zero for new fields", () => {
    const [data] = loadFixture("user");
    // Remove feed_pks (4 + 2*32 = 68) + bgp_rtt_ns (8) + last_bgp_reported_at (8)
    // + last_bgp_up_at (8) + bgp_status (1) + accesspass_pk (32) + holds_pass_seat (1) = 126 bytes
    const truncated = data.slice(0, data.length - 126);
    const u = deserializeUser(truncated);
    expect(u.bgpStatus).toBe(0);
    expect(u.lastBgpUpAt).toBe(0n);
    expect(u.lastBgpReportedAt).toBe(0n);
    expect(u.bgpRttNs).toBe(0n);
    expect(u.feedPks).toEqual([]);
    expect(u.accessPassPubKey.equals(PublicKey.default)).toBe(true);
    expect(u.holdsPassSeat).toBe(true);
  });

  test("a user without holds_pass_seat reads the access pass key", () => {
    // Every user on mainnet has the access pass key and no holds_pass_seat byte.
    const [data, meta] = loadFixture("user");
    const expectedAccessPass = meta.fields.find(
      (f) => f.name === "AccessPassPk",
    )?.value;
    expect(expectedAccessPass).toBeDefined();
    const u = deserializeUser(data.slice(0, data.length - 1));
    expect(u.accessPassPubKey.toBase58()).toBe(expectedAccessPass!);
    expect(u.holdsPassSeat).toBe(true);
  });

  test("old layout: zeroed scalar feed slot reads as empty feedPks", () => {
    const [data] = loadFixture("user");
    // Remove holds_pass_seat and accesspass_pk, and replace feed_pks with the old 32-zero-byte
    // scalar slot.
    const old = new Uint8Array(data.length - 101 + 32);
    old.set(data.slice(0, data.length - 101));
    const u = deserializeUser(old);
    expect(u.feedPks).toEqual([]);
    expect(u.accessPassPubKey.equals(PublicKey.default)).toBe(true);
    expect(u.holdsPassSeat).toBe(true);
  });
});

describe("MulticastGroup fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("multicast_group");
    const mg = deserializeMulticastGroup(data);
    assertFields(meta.fields, {
      AccountType: mg.accountType,
      Owner: mg.owner,
      BumpSeed: mg.bumpSeed,
      TenantPk: mg.tenantPubKey,
      MaxBandwidth: mg.maxBandwidth,
      Status: mg.status,
      PublisherCount: mg.publisherCount,
      SubscriberCount: mg.subscriberCount,
      BondRef: mg.bondRef,
      Private: mg.private,
      MaxPublishers: mg.maxPublishers,
      MaxSubscribers: mg.maxSubscribers,
      FeedCount: mg.feedCount,
      Autosubscribe: mg.autosubscribe,
    });
  });

  test("a group before the private flag and the caps reads as not private", () => {
    const [data, meta] = loadFixture("multicast_group");
    const expectedBondRef = meta.fields.find(
      (f) => f.name === "BondRef",
    )?.value;
    expect(expectedBondRef).toBeDefined();
    const mg = deserializeMulticastGroup(data.slice(0, data.length - 14));
    expect(mg.bondRef.toBase58()).toBe(expectedBondRef!);
    expect(mg.private).toBe(false);
    expect(mg.maxPublishers).toBe(0);
    expect(mg.maxSubscribers).toBe(0);
    expect(mg.feedCount).toBe(0);
  });

  test("a group before the feed count reads a count of zero", () => {
    const [data] = loadFixture("multicast_group");
    const mg = deserializeMulticastGroup(data.slice(0, data.length - 5));
    expect(mg.private).toBe(true);
    expect(mg.maxSubscribers).toBe(10);
    expect(mg.feedCount).toBe(0);
    expect(mg.autosubscribe).toBe(0);
  });

  test("a group before the autosubscribe flag reads no role", () => {
    const [data] = loadFixture("multicast_group");
    const mg = deserializeMulticastGroup(data.slice(0, data.length - 1));
    expect(mg.feedCount).toBe(3);
    expect(mg.autosubscribe).toBe(0);
  });
});

describe("ProgramConfig fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("program_config");
    const pc = deserializeProgramConfig(data);
    assertFields(meta.fields, {
      AccountType: pc.accountType,
      BumpSeed: pc.bumpSeed,
      VersionMajor: pc.version.major,
      VersionMinor: pc.version.minor,
      VersionPatch: pc.version.patch,
    });
  });
});

describe("Contributor fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("contributor");
    const c = deserializeContributor(data);
    assertFields(meta.fields, {
      AccountType: c.accountType,
      Owner: c.owner,
      BumpSeed: c.bumpSeed,
      Status: c.status,
      ReferenceCount: c.referenceCount,
      OpsManagerPk: c.opsManagerPk,
    });
  });
});

describe("Tenant fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("tenant");
    const t = deserializeTenant(data);
    assertFields(meta.fields, {
      AccountType: t.accountType,
      Owner: t.owner,
      BumpSeed: t.bumpSeed,
      Code: t.code,
      VrfId: t.vrfId,
      ReferenceCount: t.referenceCount,
      PaymentStatus: t.paymentStatus,
      TokenAccount: t.tokenAccount,
      MetroRouting: t.metroRouting,
      RouteLiveness: t.routeLiveness,
      BillingDiscriminant: t.billingDiscriminant,
      BillingRate: t.billingRate,
      BillingLastDeductionDzEpoch: t.billingLastDeductionDzEpoch,
    });
  });
});

describe("AccessPass fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("access_pass");
    const ap = deserializeAccessPass(data);
    assertFields(meta.fields, {
      AccountType: ap.accountType,
      Owner: ap.owner,
      BumpSeed: ap.bumpSeed,
      AccessPassType: ap.accessPassType,
      UserPayer: ap.userPayer,
      LastAccessEpoch: ap.lastAccessEpoch,
      ConnectionCount: ap.connectionCount,
      Status: ap.status,
      Flags: ap.flags,
      UnicastUserCount: ap.unicastUserCount,
      MaxUnicastUsers: ap.maxUnicastUsers,
      MulticastUserCount: ap.multicastUserCount,
      MaxMulticastUsers: ap.maxMulticastUsers,
    });
    expect(ap.unicastUserCount).toBe(2);
    expect(ap.maxUnicastUsers).toBe(4);
    expect(ap.multicastUserCount).toBe(1);
    expect(ap.maxMulticastUsers).toBe(3);
  });
});

describe("AccessPassValidator fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("access_pass_validator");
    const ap = deserializeAccessPass(data);
    assertFields(meta.fields, {
      AccountType: ap.accountType,
      Owner: ap.owner,
      BumpSeed: ap.bumpSeed,
      AccessPassType: ap.accessPassType,
      AccessPassTypeValidatorPubkey: ap.associatedPubkey,
      UserPayer: ap.userPayer,
      LastAccessEpoch: ap.lastAccessEpoch,
      ConnectionCount: ap.connectionCount,
      Status: ap.status,
      Flags: ap.flags,
      UnicastUserCount: ap.unicastUserCount,
      MaxUnicastUsers: ap.maxUnicastUsers,
      MulticastUserCount: ap.multicastUserCount,
      MaxMulticastUsers: ap.maxMulticastUsers,
    });

    // Verify specific values
    expect(ap.accountType).toBe(11);
    expect(ap.bumpSeed).toBe(243);
    expect(ap.accessPassType).toBe(1);
    expect(ap.associatedPubkey).not.toBeNull();
    expect(ap.associatedPubkey!.toBase58()).toBe(
      "BuP3jEYfnTCfB4UqQk9L37k2vaXsNuVsbWxrYbGDmL6s",
    );
    expect(formatIPv4(ap.clientIp)).toBe("10.0.0.50");
    expect(ap.lastAccessEpoch).toBe(1000n);
    expect(ap.connectionCount).toBe(1);
    expect(ap.status).toBe(1);
    expect(ap.flags).toBe(3);

    // Allowlists
    expect(ap.mGroupPubAllowlist).toHaveLength(1);
    expect(ap.mGroupPubAllowlist[0].toBase58()).toBe(
      "ByHTNjGkgHhNakbovFQmw3VGBb6e5rbnBPGk3naDV8mD",
    );
    expect(ap.mGroupSubAllowlist).toHaveLength(1);
    expect(ap.mGroupSubAllowlist[0].toBase58()).toBe(
      "C3Bs2Dzqa8C5zSinRkgDpyEVSbfQnohgmFadYytDCwRZ",
    );
    expect(ap.maxUnicastUsers).toBe(5);
    expect(ap.maxMulticastUsers).toBe(2);
  });
});

describe("AccessPassEdgeSeat fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("access_pass_edge_seat");
    const ap = deserializeAccessPass(data);
    assertFields(meta.fields, {
      AccountType: ap.accountType,
      Owner: ap.owner,
      BumpSeed: ap.bumpSeed,
      AccessPassType: ap.accessPassType,
      EdgeSeatFeedSeatsLen: ap.feedSeats.length,
      EdgeSeatFeedSeat0FeedKey: ap.feedSeats[0]?.feedKey,
      EdgeSeatFeedSeat0MaxUsers: ap.feedSeats[0]?.maxUsers,
      EdgeSeatFeedSeat0MaxFutureUsers: ap.feedSeats[0]?.maxFutureUsers,
      EdgeSeatFeedSeat0CurrentUsers: ap.feedSeats[0]?.currentUsers,
      EdgeSeatFeedSeat0AnniversaryDay: ap.feedSeats[0]?.anniversaryDay,
      EdgeSeatFeedSeat0WindowEnd: ap.feedSeats[0]?.windowEnd,
      EdgeSeatFeedSeat0TerminatesAt: ap.feedSeats[0]?.terminatesAt,
      UserPayer: ap.userPayer,
      ConnectionCount: ap.connectionCount,
      Status: ap.status,
      Flags: ap.flags,
      UnicastUserCount: ap.unicastUserCount,
      MaxUnicastUsers: ap.maxUnicastUsers,
      MulticastUserCount: ap.multicastUserCount,
      MaxMulticastUsers: ap.maxMulticastUsers,
    });

    // EdgeSeat is tag 4 and now carries a Vec<FeedSeat> payload.
    expect(ap.accessPassType).toBe(4);
    expect(ap.associatedPubkey).toBeNull();
    expect(ap.feedSeats).toHaveLength(1);
    expect(ap.feedSeats[0].maxUsers).toBe(7);
    expect(ap.feedSeats[0].maxFutureUsers).toBe(4);
    expect(ap.feedSeats[0].currentUsers).toBe(3);
    expect(ap.feedSeats[0].anniversaryDay).toBe(15);
    expect(ap.feedSeats[0].windowEnd).toBe(1800000000n);
    expect(ap.feedSeats[0].terminatesAt).toBe(1900000000n);
    expect(ap.unicastUserCount).toBe(2);
    expect(ap.maxUnicastUsers).toBe(4);
    expect(ap.multicastUserCount).toBe(1);
    expect(ap.maxMulticastUsers).toBe(3);
  });
});

describe("Feed fixture", () => {
  test("deserialize", () => {
    const [data, meta] = loadFixture("feed");
    const feed = deserializeFeed(data);
    assertFields(meta.fields, {
      AccountType: feed.accountType,
      Owner: feed.owner,
      BumpSeed: feed.bumpSeed,
      Code: feed.code,
      Name: feed.name,
      Exchange: feed.exchange,
      GroupsLen: feed.groups.length,
      Group0: feed.groups[0],
      Group1: feed.groups[1],
      Builder: feed.builder,
      BondRef: feed.bondRef,
      SpecId: feed.specId,
      SlaHash: Buffer.from(feed.slaHash).toString("hex"),
      CommittedRateBitsPerSec: feed.committedRateBitsPerSec,
      Status: feed.status,
      HaltedBy: feed.haltedBy,
      RetiresAt: feed.retiresAt,
      FeedChain: feed.feedChain,
    });

    expect(feed.accountType).toBe(18);
    expect(feed.bumpSeed).toBe(239);
    expect(feed.code).toBe("shreds");
    expect(feed.name).toBe("Shreds");
    expect(feed.groups).toHaveLength(2);
    expect(feed.status).toBe(FEED_STATUS_RETIRING);
    expect(feed.feedChain).toBe(FEED_CHAIN_HYPERLIQUID);
    // Negative on purpose: it is the only value that makes the asIntN reinterpretation in the
    // decoder meaningful. Read as unsigned this would be a very large positive number.
    expect(feed.retiresAt).toBe(-1764547200n);
  });

  // A feed written before RFC-29 ends after groups. The bond fields default, and the status reads
  // active: reading it as pending would show every live catalog feed as out of service.
  test("legacy deserialize", () => {
    const [data, meta] = loadFixture("feed_legacy");
    const feed = deserializeFeed(data);
    assertFields(meta.fields, {
      Code: feed.code,
      Exchange: feed.exchange,
      GroupsLen: feed.groups.length,
      Group0: feed.groups[0],
      Status: feed.status,
    });

    expect(feed.status).toBe(FEED_STATUS_ACTIVE);
    expect(feed.builder.equals(PublicKey.default)).toBe(true);
    expect(feed.bondRef.equals(PublicKey.default)).toBe(true);
    expect(feed.specId).toBe("");
    expect(feed.slaHash).toEqual(new Uint8Array(32));
    expect(feed.committedRateBitsPerSec).toBe(0n);
    expect(feed.feedChain).toBe(FEED_CHAIN_UNSPECIFIED);
  });
});

describe("AccessPass legacy cap defaults", () => {
  test("pre-migration account decodes caps to 1", () => {
    // A pre-migration account lacks the 8 trailing cap bytes; counts default to 0 and caps to 1,
    // matching the Rust program's TryFrom unwrap_or defaults.
    const [data] = loadFixture("access_pass");
    const legacy = data.slice(0, data.length - 8);
    const ap = deserializeAccessPass(legacy);
    expect(ap.unicastUserCount).toBe(0);
    expect(ap.maxUnicastUsers).toBe(1);
    expect(ap.multicastUserCount).toBe(0);
    expect(ap.maxMulticastUsers).toBe(1);
  });
});
