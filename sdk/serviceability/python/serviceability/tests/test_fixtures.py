"""Fixture-based compatibility tests."""

import json
from pathlib import Path

from solders.pubkey import Pubkey  # type: ignore[import-untyped]

from serviceability.state import (
    CURRENT_INTERFACE_VERSION,
    AccessPass,
    BGPStatus,
    Contributor,
    Device,
    Exchange,
    FEED_CHAIN_HYPERLIQUID,
    FEED_CHAIN_UNSPECIFIED,
    FEED_STATUS_ACTIVE,
    FEED_STATUS_PENDING,
    FEED_STATUS_RETIRING,
    Feed,
    GlobalConfig,
    GlobalState,
    Link,
    Location,
    MulticastGroup,
    ProgramConfig,
    Tenant,
    User,
)

FIXTURES_DIR = Path(__file__).resolve().parent.parent.parent.parent / "testdata" / "fixtures"


def _load_fixture(name: str) -> tuple[bytes, dict]:
    bin_data = (FIXTURES_DIR / f"{name}.bin").read_bytes()
    meta = json.loads((FIXTURES_DIR / f"{name}.json").read_text())
    return bin_data, meta


def _assert_fields(expected_fields: list[dict], got: dict) -> None:
    for f in expected_fields:
        name = f["name"]
        if name not in got:
            continue
        typ = f["typ"]
        raw = f["value"]
        actual = got[name]
        if typ in ("u8", "u16", "u32", "u64", "i64"):
            assert actual == int(raw), f"{name}: expected {raw}, got {actual}"
        elif typ == "pubkey":
            expected = Pubkey.from_string(raw)
            assert actual == expected, f"{name}: expected {expected}, got {actual}"
        elif typ == "string":
            assert actual == raw, f"{name}: expected {raw!r}, got {actual!r}"
        elif typ == "bool":
            expected = raw == "true"
            assert actual == expected, f"{name}: expected {expected}, got {actual}"
        elif typ == "ipv4":
            import ipaddress

            expected_bytes = ipaddress.IPv4Address(raw).packed
            assert actual == expected_bytes, f"{name}: expected {raw}, got {actual}"
        elif typ == "networkv4":
            import ipaddress

            net = ipaddress.IPv4Network(raw)
            expected_bytes = net.network_address.packed + bytes([net.prefixlen])
            assert actual == expected_bytes, f"{name}: expected {raw}, got {actual}"
        elif typ == "u128":
            assert actual == int(raw), f"{name}: expected {raw}, got {actual}"


class TestFixtureGlobalState:
    def test_deserialize(self):
        data, meta = _load_fixture("global_state")
        # _assert_fields skips a fixture field the dict below does not name, so pin the fixture's
        # field list: a field added to GlobalState fails here until it is asserted or is
        # deliberately left out.
        assert [f["name"] for f in meta["fields"]] == [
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
        ]
        gs = GlobalState.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": gs.account_type,
                "BumpSeed": gs.bump_seed,
                "ContributorAirdropLamports": gs.contributor_airdrop_lamports,
                "UserAirdropLamports": gs.user_airdrop_lamports,
                "ActivatorAuthorityPk": gs.activator_authority_pk,
                "SentinelAuthorityPk": gs.sentinel_authority_pk,
                "HealthOraclePk": gs.health_oracle_pk,
                "FeedAuthorityPk": gs.feed_authority_pk,
                "IpVerifierAuthorityPk": gs.ip_verifier_authority_pk,
            },
        )

    def test_pre_rfc27_account_decodes_verifier_authority_to_default(self):
        """ip_verifier_authority_pk is appended, so account data written before RFC-27 simply
        ends after feed_authority_pk. That must decode, not raise: the default pubkey is what
        "no verifier configured" looks like everywhere else.
        """
        data, _ = _load_fixture("global_state")
        gs = GlobalState.from_bytes(data[:-32])
        assert gs.ip_verifier_authority_pk == Pubkey.default()
        # The field before it still decodes, so the truncation landed where it was meant to.
        assert gs.feed_authority_pk != Pubkey.default()


class TestFixtureGlobalConfig:
    def test_deserialize(self):
        data, meta = _load_fixture("global_config")
        gc = GlobalConfig.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": gc.account_type,
                "Owner": gc.owner,
                "BumpSeed": gc.bump_seed,
                "LocalAsn": gc.local_asn,
                "RemoteAsn": gc.remote_asn,
                "NextBgpCommunity": gc.next_bgp_community,
            },
        )


class TestFixtureLocation:
    def test_deserialize(self):
        data, meta = _load_fixture("location")
        loc = Location.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": loc.account_type,
                "Owner": loc.owner,
                "BumpSeed": loc.bump_seed,
                "LocId": loc.loc_id,
                "Status": loc.status,
                "ReferenceCount": loc.reference_count,
            },
        )


class TestFixtureExchange:
    def test_deserialize(self):
        data, meta = _load_fixture("exchange")
        ex = Exchange.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": ex.account_type,
                "Owner": ex.owner,
                "BumpSeed": ex.bump_seed,
                "BgpCommunity": ex.bgp_community,
                "Status": ex.status,
                "ReferenceCount": ex.reference_count,
                "Device1Pk": ex.device1_pk,
                "Device2Pk": ex.device2_pk,
            },
        )


class TestFixtureDevice:
    def test_deserialize(self):
        data, meta = _load_fixture("device")
        dev = Device.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": dev.account_type,
                "Owner": dev.owner,
                "Index": dev.index,
                "BumpSeed": dev.bump_seed,
                "DeviceType": dev.device_type,
                "PublicIp": dev.public_ip,
                "Status": dev.status,
                "Code": dev.code,
                "MgmtVrf": dev.mgmt_vrf,
                "ReferenceCount": dev.reference_count,
                "UsersCount": dev.users_count,
                "MaxUsers": dev.max_users,
                "DeviceHealth": dev.device_health,
                "DesiredStatus": dev.device_desired_status,
                "UnicastUsersCount": dev.unicast_users_count,
                "MulticastSubscribersCount": dev.multicast_subscribers_count,
                "MaxUnicastUsers": dev.max_unicast_users,
                "MaxMulticastSubscribers": dev.max_multicast_subscribers,
                "ReservedSeats": dev.reserved_seats,
                "MulticastPublishersCount": dev.multicast_publishers_count,
                "MaxMulticastPublishers": dev.max_multicast_publishers,
                "MetricsPublisherPk": dev.metrics_publisher_pub_key,
                "ContributorPk": dev.contributor_pub_key,
            },
        )
        # Legacy slot is the V2 projection of new_interfaces (always V2 per #3653);
        # both entries carry version 1 and no FlexAlgoNodeSegments.
        assert len(dev.deprecated_interfaces) == 2
        assert dev.deprecated_interfaces[0].version == 1
        assert dev.deprecated_interfaces[0].name == "Loopback0"
        assert dev.deprecated_interfaces[0].flex_algo_node_segments == []
        assert dev.deprecated_interfaces[1].version == 1
        assert dev.deprecated_interfaces[1].name == "Ethernet1"
        # Trailing new_interfaces vec carries the full V4 Interface bodies.
        assert len(dev.interfaces) == 2
        ni0 = dev.interfaces[0]
        assert ni0.version == CURRENT_INTERFACE_VERSION
        assert ni0.name == "Loopback0"
        assert ni0.loopback_type.value == 1  # Vpnv4
        assert len(ni0.flex_algo_node_segments) == 1
        assert ni0.flex_algo_node_segments[0].node_segment_idx == 300
        assert ni0.size == _expected_new_interface_size(ni0)
        ni1 = dev.interfaces[1]
        assert ni1.version == CURRENT_INTERFACE_VERSION
        assert ni1.name == "Ethernet1"
        assert ni1.user_tunnel_endpoint is True
        assert ni1.flex_algo_node_segments == []
        assert ni1.size == _expected_new_interface_size(ni1)
        # Verify dz_prefixes
        import ipaddress

        assert len(dev.dz_prefixes) == 1
        net = ipaddress.IPv4Network("10.10.0.0/24")
        expected_prefix = net.network_address.packed + bytes([net.prefixlen])
        assert dev.dz_prefixes[0] == expected_prefix
        # Verify code, mgmt_vrf, public_ip, index
        assert dev.code == "dz1"
        assert dev.mgmt_vrf == "mgmt"
        assert dev.public_ip == ipaddress.IPv4Address("203.0.113.1").packed
        assert dev.agent_ip == ipaddress.IPv4Address("203.0.113.9").packed
        assert dev.index == 7


def _expected_new_interface_size(ni) -> int:
    """Recompute the on-disk size for a Interface element so tests don't bake
    body byte counts as magic numbers.

    Layout (matches Rust Interface::serialize_body, interface.rs:641-658):
        u16 size + u8 version (3 bytes prefix) +
        u8 status + (u32+len) name + u8 interface_type + u8 cyoa + u8 dia +
        u8 loopback_type + u64 bandwidth + u64 cir + u16 mtu + u8 routing_mode +
        u16 vlan_id + 5-byte ip_net + u16 node_segment_idx + u8 user_tunnel_endpoint +
        (u32+34*N) flex_algo_node_segments
    """
    body_len = (
        1 + (4 + len(ni.name)) + 1 + 1 + 1 + 1 + 8 + 8 + 2 + 1 + 2 + 5 + 2 + 1
        + (4 + 34 * len(ni.flex_algo_node_segments))
    )
    return 3 + body_len


class TestFixtureDeviceLegacy:
    """Pre-#3667 on-disk format: legacy `interfaces` vec only, no trailing
    `new_interfaces`. The SDK rebuilds new_interfaces from the legacy vec,
    stamping each entry with version=CURRENT_INTERFACE_VERSION and size=0.
    """

    def test_deserialize(self):
        data, meta = _load_fixture("device_legacy")
        dev = Device.from_bytes(data)
        assert meta["name"] == "DeviceLegacy"
        # Legacy slot mirrors the original V1+V2 hand-serialized shape.
        assert len(dev.deprecated_interfaces) == 2
        assert dev.deprecated_interfaces[0].version == 0  # V1
        assert dev.deprecated_interfaces[0].name == "Loopback0"
        assert dev.deprecated_interfaces[1].version == 1  # V2
        assert dev.deprecated_interfaces[1].name == "Ethernet1"
        # Rebuilt new_interfaces: same field values as the legacy entries, but
        # stamped with the current schema version and zero on-disk size.
        assert len(dev.interfaces) == 2
        for ni in dev.interfaces:
            assert ni.version == CURRENT_INTERFACE_VERSION
            assert ni.size == 0
            assert ni.flex_algo_node_segments == []
        assert dev.interfaces[0].name == "Loopback0"
        assert dev.interfaces[0].loopback_type.value == 1  # Vpnv4
        assert dev.interfaces[1].name == "Ethernet1"
        assert dev.interfaces[1].user_tunnel_endpoint is True
        # Written before agent_ip existed: reads as unset.
        assert dev.agent_ip == b"\x00" * 4


class TestFixtureDeviceFutureVersion:
    """Same on-disk shape as device.bin, but the last trailing-vec element is
    doctored with version=5 (a hypothetical future schema) and 8 trailing junk
    bytes after the known body. The SDK reads the known fields then advances
    to start+size, skipping the junk.
    """

    def test_deserialize(self):
        data, meta = _load_fixture("device_future_version")
        dev = Device.from_bytes(data)
        assert meta["name"] == "DeviceFutureVersion"
        assert len(dev.interfaces) == 2
        # First element parses normally at the current schema version.
        ni0 = dev.interfaces[0]
        assert ni0.version == CURRENT_INTERFACE_VERSION
        assert ni0.name == "Loopback0"
        assert len(ni0.flex_algo_node_segments) == 1
        # Second element has the future-version stamp + extra trailing bytes;
        # known body fields still parse correctly because the reader advances
        # to start+size.
        ni1 = dev.interfaces[1]
        assert ni1.version == 5
        assert ni1.size == _expected_new_interface_size(ni1) + 8
        assert ni1.name == "Ethernet1"
        assert ni1.user_tunnel_endpoint is True
        # agent_ip follows the skipped junk.
        assert dev.agent_ip == bytes([203, 0, 113, 9])


class TestFixtureLink:
    def test_deserialize(self):
        data, meta = _load_fixture("link")
        lk = Link.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": lk.account_type,
                "Owner": lk.owner,
                "BumpSeed": lk.bump_seed,
                "LinkType": lk.link_type,
                "Bandwidth": lk.bandwidth,
                "Mtu": lk.mtu,
                "DelayNs": lk.delay_ns,
                "JitterNs": lk.jitter_ns,
                "TunnelId": lk.tunnel_id,
                "Status": lk.status,
                "ContributorPk": lk.contributor_pub_key,
                "DelayOverrideNs": lk.delay_override_ns,
                "LinkHealth": lk.link_health,
                "DesiredStatus": lk.link_desired_status,
            },
        )


class TestFixtureUser:
    def test_deserialize(self):
        data, meta = _load_fixture("user")
        u = User.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": u.account_type,
                "Owner": u.owner,
                "BumpSeed": u.bump_seed,
                "UserType": u.user_type,
                "TenantPk": u.tenant_pub_key,
                "DevicePk": u.device_pub_key,
                "CyoaType": u.cyoa_type,
                "TunnelId": u.tunnel_id,
                "Status": u.status,
                "ValidatorPubkey": u.validator_pub_key,
                "TunnelFlags": u.tunnel_flags,
                "BgpStatus": u.bgp_status,
                "LastBgpUpAt": u.last_bgp_up_at,
                "LastBgpReportedAt": u.last_bgp_reported_at,
                "BgpRttNs": u.bgp_rtt_ns,
            },
        )
        # feed_pks is a pubkey vec; assert length and elements against the meta entries.
        fields = {f["name"]: f["value"] for f in meta["fields"]}
        feed_pks_len = int(fields["FeedPksLen"])
        assert len(u.feed_pks) == feed_pks_len
        for i in range(feed_pks_len):
            assert u.feed_pks[i] == Pubkey.from_string(fields[f"FeedPks{i}"])
        assert u.access_pass_pub_key == Pubkey.from_string(fields["AccessPassPk"])
        assert u.holds_pass_seat == (fields["HoldsPassSeat"] == "true")

    def test_backward_compat_old_layout(self):
        # Deserializing an account binary that predates the BGP fields must
        # return zero values for those fields rather than failing.
        data, _ = _load_fixture("user")
        # Remove feed_pks (4 + 2*32 = 68) + bgp_rtt_ns (8) + last_bgp_reported_at (8)
        # + last_bgp_up_at (8) + bgp_status (1) + accesspass_pk (32) + holds_pass_seat (1)
        # = 126 bytes.
        truncated = data[:-126]
        u = User.from_bytes(truncated)
        assert u.bgp_status == BGPStatus.UNKNOWN
        assert u.last_bgp_up_at == 0
        assert u.last_bgp_reported_at == 0
        assert u.bgp_rtt_ns == 0
        assert u.feed_pks == []
        assert u.access_pass_pub_key == Pubkey.default()
        assert u.holds_pass_seat is True

    def test_user_without_holds_pass_seat_reads_the_access_pass_key(self):
        # Every user on mainnet has the access pass key and no holds_pass_seat byte.
        data, meta = _load_fixture("user")
        fields = {f["name"]: f["value"] for f in meta["fields"]}
        u = User.from_bytes(data[:-1])
        assert u.access_pass_pub_key == Pubkey.from_string(fields["AccessPassPk"])
        assert u.holds_pass_seat is True

    def test_old_layout_zero_feed_slot_reads_as_empty_vec(self):
        # An account written by the previous layout carries a 32-zero-byte scalar
        # feed_pk slot where feed_pks now lives (never written with a real feed on
        # any cluster). It must read as an empty list, trailing zeros ignored.
        data, _ = _load_fixture("user")
        old = data[:-101] + bytes(32)
        u = User.from_bytes(old)
        assert u.feed_pks == []
        assert u.access_pass_pub_key == Pubkey.default()
        assert u.holds_pass_seat is True


class TestFixtureMulticastGroup:
    def test_group_before_private_and_caps_reads_as_not_private(self):
        # A group from before the private flag and the caps has no bytes for them.
        data, meta = _load_fixture("multicast_group")
        fields = {f["name"]: f["value"] for f in meta["fields"]}
        mg = MulticastGroup.from_bytes(data[:-14])
        assert mg.bond_ref == Pubkey.from_string(fields["BondRef"])
        assert mg.private is False
        assert mg.max_publishers == 0
        assert mg.max_subscribers == 0
        assert mg.feed_count == 0

    def test_group_before_feed_count_reads_a_count_of_zero(self):
        data, _ = _load_fixture("multicast_group")
        mg = MulticastGroup.from_bytes(data[:-5])
        assert mg.private is True
        assert mg.max_subscribers == 10
        assert mg.feed_count == 0
        assert mg.autosubscribe == 0

    def test_group_before_autosubscribe_reads_no_role(self):
        data, _ = _load_fixture("multicast_group")
        mg = MulticastGroup.from_bytes(data[:-1])
        assert mg.feed_count == 3
        assert mg.autosubscribe == 0

    def test_deserialize(self):
        data, meta = _load_fixture("multicast_group")
        mg = MulticastGroup.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": mg.account_type,
                "Owner": mg.owner,
                "BumpSeed": mg.bump_seed,
                "TenantPk": mg.tenant_pub_key,
                "MaxBandwidth": mg.max_bandwidth,
                "Status": mg.status,
                "PublisherCount": mg.publisher_count,
                "SubscriberCount": mg.subscriber_count,
                "BondRef": mg.bond_ref,
                "Private": mg.private,
                "MaxPublishers": mg.max_publishers,
                "MaxSubscribers": mg.max_subscribers,
                "FeedCount": mg.feed_count,
                "Autosubscribe": mg.autosubscribe,
            },
        )


class TestFixtureContributor:
    def test_deserialize(self):
        data, meta = _load_fixture("contributor")
        c = Contributor.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": c.account_type,
                "Owner": c.owner,
                "BumpSeed": c.bump_seed,
                "Status": c.status,
                "ReferenceCount": c.reference_count,
                "OpsManagerPk": c.ops_manager_pk,
            },
        )


class TestFixtureProgramConfig:
    def test_deserialize(self):
        data, meta = _load_fixture("program_config")
        pc = ProgramConfig.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": pc.account_type,
                "BumpSeed": pc.bump_seed,
                "VersionMajor": pc.version.major,
                "VersionMinor": pc.version.minor,
                "VersionPatch": pc.version.patch,
            },
        )


class TestFixtureTenant:
    def test_deserialize(self):
        data, meta = _load_fixture("tenant")
        t = Tenant.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": t.account_type,
                "Owner": t.owner,
                "BumpSeed": t.bump_seed,
                "Code": t.code,
                "VrfId": t.vrf_id,
                "ReferenceCount": t.reference_count,
                "PaymentStatus": t.payment_status,
                "TokenAccount": t.token_account,
                "MetroRouting": t.metro_routing,
                "RouteLiveness": t.route_liveness,
                "BillingDiscriminant": t.billing_discriminant,
                "BillingRate": t.billing_rate,
                "BillingLastDeductionDzEpoch": t.billing_last_deduction_dz_epoch,
            },
        )


class TestFixtureAccessPass:
    def test_deserialize(self):
        data, meta = _load_fixture("access_pass")
        ap = AccessPass.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": ap.account_type,
                "Owner": ap.owner,
                "BumpSeed": ap.bump_seed,
                "AccessPassType": ap.access_pass_type_tag,
                "UserPayer": ap.user_payer,
                "LastAccessEpoch": ap.last_access_epoch,
                "ConnectionCount": ap.connection_count,
                "Status": ap.status,
                "Flags": ap.flags,
                "UnicastUserCount": ap.unicast_user_count,
                "MaxUnicastUsers": ap.max_unicast_users,
                "MulticastUserCount": ap.multicast_user_count,
                "MaxMulticastUsers": ap.max_multicast_users,
            },
        )
        assert ap.unicast_user_count == 2
        assert ap.max_unicast_users == 4
        assert ap.multicast_user_count == 1
        assert ap.max_multicast_users == 3


class TestFixtureAccessPassValidator:
    def test_deserialize(self):
        data, meta = _load_fixture("access_pass_validator")
        ap = AccessPass.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": ap.account_type,
                "Owner": ap.owner,
                "BumpSeed": ap.bump_seed,
                "AccessPassType": ap.access_pass_type_tag,
                "AccessPassTypeValidatorPubkey": ap.associated_pubkey,
                "ClientIp": ap.client_ip,
                "UserPayer": ap.user_payer,
                "LastAccessEpoch": ap.last_access_epoch,
                "ConnectionCount": ap.connection_count,
                "Status": ap.status,
                "Flags": ap.flags,
                "UnicastUserCount": ap.unicast_user_count,
                "MaxUnicastUsers": ap.max_unicast_users,
                "MulticastUserCount": ap.multicast_user_count,
                "MaxMulticastUsers": ap.max_multicast_users,
            },
        )
        assert ap.account_type == 11
        assert ap.bump_seed == 243
        assert ap.access_pass_type_tag == 1
        assert ap.associated_pubkey == Pubkey.from_string(
            "BuP3jEYfnTCfB4UqQk9L37k2vaXsNuVsbWxrYbGDmL6s"
        )
        import ipaddress

        assert ap.client_ip == ipaddress.IPv4Address("10.0.0.50").packed
        assert ap.last_access_epoch == 1000
        assert ap.connection_count == 1
        assert ap.status == 1
        assert len(ap.mgroup_pub_allowlist) == 1
        assert len(ap.mgroup_sub_allowlist) == 1
        assert ap.flags == 3
        assert ap.max_unicast_users == 5
        assert ap.max_multicast_users == 2


class TestFixtureAccessPassEdgeSeat:
    def test_deserialize(self):
        data, meta = _load_fixture("access_pass_edge_seat")
        ap = AccessPass.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": ap.account_type,
                "Owner": ap.owner,
                "BumpSeed": ap.bump_seed,
                "AccessPassType": ap.access_pass_type_tag,
                "EdgeSeatFeedSeatsLen": len(ap.feed_seats),
                "EdgeSeatFeedSeat0FeedKey": ap.feed_seats[0].feed_key
                if ap.feed_seats
                else None,
                "EdgeSeatFeedSeat0MaxUsers": ap.feed_seats[0].max_users
                if ap.feed_seats
                else None,
                "EdgeSeatFeedSeat0MaxFutureUsers": ap.feed_seats[0].max_future_users
                if ap.feed_seats
                else None,
                "EdgeSeatFeedSeat0CurrentUsers": ap.feed_seats[0].current_users
                if ap.feed_seats
                else None,
                "EdgeSeatFeedSeat0AnniversaryDay": ap.feed_seats[0].anniversary_day
                if ap.feed_seats
                else None,
                "EdgeSeatFeedSeat0WindowEnd": ap.feed_seats[0].window_end
                if ap.feed_seats
                else None,
                "EdgeSeatFeedSeat0TerminatesAt": ap.feed_seats[0].terminates_at
                if ap.feed_seats
                else None,
                "UserPayer": ap.user_payer,
                "ConnectionCount": ap.connection_count,
                "Status": ap.status,
                "Flags": ap.flags,
                "UnicastUserCount": ap.unicast_user_count,
                "MaxUnicastUsers": ap.max_unicast_users,
                "MulticastUserCount": ap.multicast_user_count,
                "MaxMulticastUsers": ap.max_multicast_users,
            },
        )
        # EdgeSeat is tag 4 and now carries a Vec<FeedSeat> payload.
        assert ap.access_pass_type_tag == 4
        assert ap.associated_pubkey is None
        assert len(ap.feed_seats) == 1
        assert ap.feed_seats[0].max_users == 7
        assert ap.feed_seats[0].max_future_users == 4
        assert ap.feed_seats[0].current_users == 3
        assert ap.feed_seats[0].anniversary_day == 15
        assert ap.feed_seats[0].window_end == 1800000000
        assert ap.feed_seats[0].terminates_at == 1900000000
        assert ap.unicast_user_count == 2
        assert ap.max_unicast_users == 4
        assert ap.multicast_user_count == 1
        assert ap.max_multicast_users == 3


class TestFixtureFeed:
    def test_deserialize(self):
        data, meta = _load_fixture("feed")
        feed = Feed.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "AccountType": feed.account_type,
                "Owner": feed.owner,
                "BumpSeed": feed.bump_seed,
                "Code": feed.code,
                "Name": feed.name,
                "Exchange": feed.exchange,
                "GroupsLen": len(feed.groups),
                "Group0": feed.groups[0],
                "Group1": feed.groups[1],
                "Builder": feed.builder,
                "BondRef": feed.bond_ref,
                "SpecId": feed.spec_id,
                "SlaHash": feed.sla_hash.hex(),
                "CommittedRateBitsPerSec": feed.committed_rate_bits_per_sec,
                "Status": feed.status,
                "HaltedBy": feed.halted_by,
                "RetiresAt": feed.retires_at,
                "FeedChain": feed.feed_chain,
            },
        )
        assert feed.account_type == 18
        assert feed.bump_seed == 239
        assert feed.code == "shreds"
        assert feed.name == "Shreds"
        assert len(feed.groups) == 2
        assert feed.status == FEED_STATUS_RETIRING
        assert feed.feed_chain == FEED_CHAIN_HYPERLIQUID
        # Negative on purpose: retires_at is an i64, and a positive value cannot tell a signed
        # read from an unsigned one.
        assert feed.retires_at == -1_764_547_200

    def test_legacy_deserialize(self):
        # A feed written before RFC-29 ends after groups. The bond fields default, and the status
        # reads Active: reading it as Pending would show every live catalog feed as out of service.
        data, meta = _load_fixture("feed_legacy")
        feed = Feed.from_bytes(data)
        _assert_fields(
            meta["fields"],
            {
                "Code": feed.code,
                "Exchange": feed.exchange,
                "GroupsLen": len(feed.groups),
                "Group0": feed.groups[0],
                "Status": feed.status,
            },
        )
        assert feed.status == FEED_STATUS_ACTIVE
        assert feed.builder == Pubkey.default()
        assert feed.bond_ref == Pubkey.default()
        assert feed.spec_id == ""
        assert feed.sla_hash == b"\x00" * 32
        assert feed.committed_rate_bits_per_sec == 0
        assert feed.feed_chain == FEED_CHAIN_UNSPECIFIED


class TestFixtureAccessPassLegacyCapDefaults:
    def test_deserialize(self):
        # A pre-migration account lacks the 8 trailing cap bytes; counts default to 0 and caps to 1,
        # matching the Rust program's TryFrom unwrap_or defaults.
        data, _ = _load_fixture("access_pass")
        ap = AccessPass.from_bytes(data[:-8])
        assert ap.unicast_user_count == 0
        assert ap.max_unicast_users == 1
        assert ap.multicast_user_count == 0
        assert ap.max_multicast_users == 1
