//! Generates Borsh-serialized binary fixture files from the Rust serviceability structs
//! with known field values. The Go/TypeScript/Python SDK compatibility tests deserialize
//! these fixtures and verify that field values match.
//!
//! Run with: cargo run (from this directory)
//! Output: ../fixtures/*.bin and ../fixtures/*.json
//!
//! Key difference from revdist fixtures: these use Borsh serialization (not repr(C)/bytemuck),
//! and the 1-byte AccountType discriminator is the first byte of the Borsh serialization itself
//! (no separate 8-byte discriminator prefix).

use std::fs;
use std::net::Ipv4Addr;
use std::path::Path;

use borsh::BorshSerialize;

use doublezero_serviceability::id_allocator::IdAllocator;
use doublezero_serviceability::ip_allocator::IpAllocator;
use doublezero_serviceability::processors::user::{
    create::UserCreateIbrlArgs, delete::UserDeleteArgs,
};
use doublezero_serviceability::programversion::ProgramVersion;
use doublezero_serviceability::state::{
    accesspass::{AccessPass, AccessPassStatus, AccessPassType, FeedSeat},
    accounttype::AccountType,
    contributor::{Contributor, ContributorStatus},
    feed::{Feed, FeedChain, FeedStatus},
    device::{Device, DeviceDesiredStatus, DeviceHealth, DeviceStatus, DeviceType},
    exchange::{Exchange, ExchangeStatus},
    globalconfig::GlobalConfig,
    globalstate::GlobalState,
    interface::{
        Interface, InterfaceCYOA, InterfaceDIA, InterfaceDeprecated, InterfaceStatus,
        InterfaceType, InterfaceV1, InterfaceV2, LoopbackType, RoutingMode,
        CURRENT_INTERFACE_SCHEMA_VERSION,
    },
    link::{Link, LinkDesiredStatus, LinkHealth, LinkLinkType, LinkStatus},
    location::{Location, LocationStatus},
    multicastgroup::{MulticastGroup, MulticastGroupStatus},
    programconfig::ProgramConfig,
    tenant::{Tenant, TenantBillingConfig, TenantPaymentStatus},
    topology::FlexAlgoNodeSegment,
    user::{BGPStatus, User, UserCYOA, UserStatus, UserType},
};
use serde::Serialize;

// RFC-26 instruction-builder fixtures.
use doublezero_serviceability::processors::{
    device::create::DeviceCreateArgs, globalconfig::set::SetGlobalConfigArgs,
    link::create::LinkCreateArgs, topology::assign_node_segments::AssignTopologyNodeSegmentsArgs,
    topology::clear::TopologyClearArgs, user::create_subscribe::UserCreateSubscribeArgs,
};
use doublezero_serviceability_instruction as dzi;
use doublezero_serviceability_instruction::device::DeviceDeleteResources;
use solana_program::pubkey::Pubkey;


#[derive(Serialize)]
struct FixtureMeta {
    name: String,
    account_type: u8,
    fields: Vec<FieldValue>,
}

#[derive(Serialize)]
struct FieldValue {
    name: String,
    value: String,
    #[serde(rename = "typ")]
    typ: String,
}

fn pubkey_from_byte(b: u8) -> solana_program::pubkey::Pubkey {
    let mut bytes = [0u8; 32];
    bytes[0] = b;
    solana_program::pubkey::Pubkey::new_from_array(bytes)
}

fn pubkey_bs58(pk: &solana_program::pubkey::Pubkey) -> String {
    pk.to_string()
}

fn write_fixture(dir: &Path, name: &str, data: &[u8], meta: &FixtureMeta) {
    fs::write(dir.join(format!("{name}.bin")), data).unwrap();
    let json = serde_json::to_string_pretty(meta).unwrap();
    fs::write(dir.join(format!("{name}.json")), json).unwrap();
    println!("wrote {name}.bin ({} bytes) and {name}.json", data.len());
}

fn main() {
    let fixtures_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    fs::create_dir_all(&fixtures_dir).unwrap();

    generate_global_state(&fixtures_dir);
    generate_global_config(&fixtures_dir);
    generate_location(&fixtures_dir);
    generate_exchange(&fixtures_dir);
    generate_device(&fixtures_dir);
    generate_device_legacy(&fixtures_dir);
    generate_device_future_version(&fixtures_dir);
    generate_link(&fixtures_dir);
    generate_user(&fixtures_dir);
    generate_multicast_group(&fixtures_dir);
    generate_program_config(&fixtures_dir);
    generate_contributor(&fixtures_dir);
    generate_access_pass(&fixtures_dir);
    generate_access_pass_validator(&fixtures_dir);
    generate_access_pass_edge_seat(&fixtures_dir);
    generate_feed(&fixtures_dir);
    generate_feed_legacy(&fixtures_dir);
    generate_tenant(&fixtures_dir);
    generate_resource_extension_id(&fixtures_dir);
    generate_resource_extension_ip(&fixtures_dir);
    generate_user_create_args(&fixtures_dir);
    generate_user_delete_args(&fixtures_dir);
    generate_ix_fixtures(&fixtures_dir);

    println!("
all fixtures generated in {}", fixtures_dir.display());
}

/// Borsh-encoded `UserCreateIbrlArgs` (the body of instruction variant 36, without the
/// 1-byte discriminant). Field order: user_type, cyoa_type, client_ip, tunnel_endpoint,
/// dz_prefix_count, ip_proof. Non-default IP octets make endianness mistakes detectable.
/// The trailing byte is the RFC-27 `Option<IpOwnershipProof>` discriminant, `0` for absent.
fn generate_user_create_args(dir: &Path) {
    let val = UserCreateIbrlArgs {
        user_type: UserType::IBRL,
        cyoa_type: UserCYOA::GREOverDIA,
        client_ip: Ipv4Addr::new(10, 11, 12, 13),
        tunnel_endpoint: Ipv4Addr::new(192, 168, 1, 2),
        dz_prefix_count: 2,
    ip_proof: None,
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "UserCreateIbrlArgs".into(),
        // Not an account; account_type=0 since this is an instruction-args fixture.
        account_type: 0,
        fields: vec![
            FieldValue { name: "UserType".into(), value: "0".into(), typ: "u8".into() },
            FieldValue { name: "CyoaType".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "ClientIp".into(), value: "10.11.12.13".into(), typ: "ipv4".into() },
            FieldValue { name: "TunnelEndpoint".into(), value: "192.168.1.2".into(), typ: "ipv4".into() },
            FieldValue { name: "DzPrefixCount".into(), value: "2".into(), typ: "u8".into() },
            FieldValue { name: "IpProof".into(), value: "none".into(), typ: "option".into() },
        ],
    };

    write_fixture(dir, "user_create_args", &data, &meta);
}

/// Borsh-encoded `UserDeleteArgs` (the body of instruction variants 130 to 134, without the
/// 1-byte discriminant). Field order: dz_prefix_count, multicast_publisher_count.
/// Variant 42 carried this body until it was deprecated and split by pass type; the args are
/// unchanged, so the fixture bytes are too.
fn generate_user_delete_args(dir: &Path) {
    let val = UserDeleteArgs {
        dz_prefix_count: 3,
        multicast_publisher_count: 1,
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "UserDeleteArgs".into(),
        account_type: 0,
        fields: vec![
            FieldValue { name: "DzPrefixCount".into(), value: "3".into(), typ: "u8".into() },
            FieldValue { name: "MulticastPublisherCount".into(), value: "1".into(), typ: "u8".into() },
        ],
    };

    write_fixture(dir, "user_delete_args", &data, &meta);
}

// ---------------------------------------------------------------------------
// RFC-26 instruction-builder fixtures (`ix_<name>.bin` / `ix_<name>.json`).
//
// Each captures a pure builder's deterministic output: `ix_<name>.bin` is the
// wire bytes (`instruction.data` = tag + borsh), and `ix_<name>.json` records
// the variant tag, the data as hex, and the ordered account metas with flags.
// These drive Go/Python/TS parity checks and guard the account layout in CI.
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct IxAccountMeta {
    pubkey: String,
    is_signer: bool,
    is_writable: bool,
}

#[derive(Serialize)]
struct IxFixtureMeta {
    program_id: String,
    variant: u8,
    data_hex: String,
    accounts: Vec<IxAccountMeta>,
}

fn write_ix_fixture(dir: &Path, name: &str, ix: &solana_program::instruction::Instruction) {
    let data_hex: String = ix.data.iter().map(|b| format!("{b:02x}")).collect();
    let meta = IxFixtureMeta {
        program_id: ix.program_id.to_string(),
        variant: ix.data[0],
        data_hex,
        accounts: ix
            .accounts
            .iter()
            .map(|a| IxAccountMeta {
                pubkey: a.pubkey.to_string(),
                is_signer: a.is_signer,
                is_writable: a.is_writable,
            })
            .collect(),
    };
    fs::write(dir.join(format!("ix_{name}.bin")), &ix.data).unwrap();
    let json = serde_json::to_string_pretty(&meta).unwrap();
    fs::write(dir.join(format!("ix_{name}.json")), json).unwrap();
    println!(
        "wrote ix_{name}.bin ({} bytes) and ix_{name}.json",
        ix.data.len()
    );
}

/// A representative set of builder outputs, exercising the trickiest account
/// layouts (variable dz_prefix blocks, length-detected optional trailing, atomic
/// resource close, batched topology, the many-pool globalconfig). All inputs are
/// fixed so the output is byte-for-byte deterministic.
fn generate_ix_fixtures(dir: &Path) {
    let program_id = pubkey_from_byte(255);
    let payer = pubkey_from_byte(1);
    let a = pubkey_from_byte(2);
    let b = pubkey_from_byte(3);
    let c = pubkey_from_byte(4);
    let d = pubkey_from_byte(5);

    // create_device (20): variable dz_prefix blocks + resource_count written back.
    let create_device = dzi::device::create_device(
        &program_id,
        &payer,
        &a,
        &b,
        &c,
        1,
        DeviceCreateArgs {
            code: "dev1".into(),
            device_type: DeviceType::Hybrid,
            public_ip: Ipv4Addr::new(10, 0, 0, 1),
            dz_prefixes: "10.0.0.0/24".parse().unwrap(),
            metrics_publisher_pk: d,
            mgmt_vrf: "mgmt".into(),
            desired_status: None,
            resource_count: 0,
            // Non-zero so the fixture pins agent_ip's position at the end of the args.
            agent_ip: Ipv4Addr::new(203, 0, 113, 9),
        },
    );
    write_ix_fixture(dir, "create_device", &create_device);

    // delete_device (26): atomic-close layout with two RPC-read resource owners.
    let delete_device = dzi::device::delete_device(
        &program_id,
        &payer,
        &a,
        &b,
        DeviceDeleteResources::Atomic {
            location: &c,
            exchange: &d,
            owners: &[pubkey_from_byte(6), pubkey_from_byte(7)],
            device_owner: &pubkey_from_byte(8),
        },
    );
    write_ix_fixture(dir, "delete_device", &delete_device);

    // create_link (28): fixed account layout.
    let create_link = dzi::link::create_link(
        &program_id,
        &payer,
        &a,
        &b,
        &c,
        1,
        LinkCreateArgs {
            code: "link1".into(),
            link_type: LinkLinkType::WAN,
            bandwidth: 10_000_000_000,
            mtu: 9000,
            delay_ns: 1_000_000,
            jitter_ns: 100_000,
            side_a_iface_name: "Ethernet0".into(),
            side_z_iface_name: Some("Ethernet1".into()),
            desired_status: None,
            use_onchain_allocation: true,
        },
    );
    write_ix_fixture(dir, "create_link", &create_link);

    // create_subscribe_user (59): split_trailing_permission family, optional feed.
    let create_subscribe_user = dzi::user::create_subscribe_user(
        &program_id,
        &payer,
        &a,
        &b,
        &c,
        1,
        &[],
        &[d],
        UserCreateSubscribeArgs {
            user_type: UserType::IBRLWithAllocatedIP,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: Ipv4Addr::new(10, 11, 12, 13),
            publisher: true,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::new(192, 168, 1, 2),
            dz_prefix_count: 0,
            owner: Pubkey::default(),
        ip_proof: None,
            extra_group_count: 0,
        },
    );
    write_ix_fixture(dir, "create_subscribe_user", &create_subscribe_user);

    // create_ibrl_user (36): the length-detected family — build (no Permission), tenant appended.
    let create_ibrl_user = dzi::user::create_ibrl_user(
        &program_id,
        &payer,
        &a,
        &b,
        1,
        Some(c),
        UserCreateIbrlArgs {
            user_type: UserType::IBRL,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: Ipv4Addr::new(10, 11, 12, 13),
            tunnel_endpoint: Ipv4Addr::new(192, 168, 1, 2),
            dz_prefix_count: 0,
        ip_proof: None,
        },
    );
    write_ix_fixture(dir, "create_user", &create_ibrl_user);

    // clear_topology (109): batched family, single chunk with two links.
    let clear_topology = dzi::topology::clear_topology(
        &program_id,
        &payer,
        &[a, b],
        TopologyClearArgs {
            name: "topo".into(),
        },
    );
    write_ix_fixture(dir, "clear_topology", &clear_topology);

    // assign_topology_node_segments (110): batched family, single chunk with one device.
    let assign = dzi::topology::assign_topology_node_segments(
        &program_id,
        &payer,
        &[a],
        AssignTopologyNodeSegmentsArgs {
            name: "topo".into(),
        },
    );
    write_ix_fixture(dir, "assign_topology_node_segments", &assign);

    // set_global_config (3): the config PDA plus all eight resource pools. Distinct
    // nonzero values per field so the golden pins field order, endianness, the two
    // u32 ASNs, and the Some-encoding of the optional bgp community (not just length).
    let set_global_config = dzi::globalconfig::set_global_config(
        &program_id,
        &payer,
        SetGlobalConfigArgs {
            local_asn: 65000,
            remote_asn: 65001,
            device_tunnel_block: "10.100.0.0/16".parse().unwrap(),
            user_tunnel_block: "10.200.0.0/16".parse().unwrap(),
            multicastgroup_block: "239.0.0.0/8".parse().unwrap(),
            next_bgp_community: Some(10042),
            multicast_publisher_block: "148.51.120.0/21".parse().unwrap(),
        },
    );
    write_ix_fixture(dir, "set_global_config", &set_global_config);
}

fn generate_global_state(dir: &Path) {
    let foundation_pk = pubkey_from_byte(0x01);
    let activator_pk = pubkey_from_byte(0x02);
    let sentinel_pk = pubkey_from_byte(0x03);
    let health_oracle_pk = pubkey_from_byte(0x04);
    let qa_pk = pubkey_from_byte(0x05);
    let feed_authority_pk = pubkey_from_byte(0x06);
    let ip_verifier_authority_pk = pubkey_from_byte(0x07);

    let val = GlobalState {
        account_type: AccountType::GlobalState,
        bump_seed: 254,
        account_index: 42,
        foundation_allowlist: vec![foundation_pk],
        _device_allowlist: vec![],
        _user_allowlist: vec![],
        activator_authority_pk: activator_pk,
        sentinel_authority_pk: sentinel_pk,
        contributor_airdrop_lamports: 1_000_000_000,
        user_airdrop_lamports: 50_000,
        health_oracle_pk,
        qa_allowlist: vec![qa_pk],
        feature_flags: 1,
        feed_authority_pk: feed_authority_pk,
        ip_verifier_authority_pk,
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "GlobalState".into(),
        account_type: 1,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "BumpSeed".into(), value: "254".into(), typ: "u8".into() },
            FieldValue { name: "AccountIndex".into(), value: "42".into(), typ: "u128".into() },
            FieldValue { name: "FoundationAllowlistLen".into(), value: "1".into(), typ: "u32".into() },
            FieldValue { name: "FoundationAllowlist0".into(), value: pubkey_bs58(&foundation_pk), typ: "pubkey".into() },
            FieldValue { name: "DeviceAllowlistLen".into(), value: "0".into(), typ: "u32".into() },
            FieldValue { name: "UserAllowlistLen".into(), value: "0".into(), typ: "u32".into() },
            FieldValue { name: "ActivatorAuthorityPk".into(), value: pubkey_bs58(&activator_pk), typ: "pubkey".into() },
            FieldValue { name: "SentinelAuthorityPk".into(), value: pubkey_bs58(&sentinel_pk), typ: "pubkey".into() },
            FieldValue { name: "ContributorAirdropLamports".into(), value: "1000000000".into(), typ: "u64".into() },
            FieldValue { name: "UserAirdropLamports".into(), value: "50000".into(), typ: "u64".into() },
            FieldValue { name: "HealthOraclePk".into(), value: pubkey_bs58(&health_oracle_pk), typ: "pubkey".into() },
            FieldValue { name: "QaAllowlistLen".into(), value: "1".into(), typ: "u32".into() },
            FieldValue { name: "QaAllowlist0".into(), value: pubkey_bs58(&qa_pk), typ: "pubkey".into() },
            FieldValue { name: "FeatureFlags".into(), value: "1".into(), typ: "u128".into() },
            FieldValue { name: "FeedAuthorityPk".into(), value: pubkey_bs58(&feed_authority_pk), typ: "pubkey".into() },
            FieldValue { name: "IpVerifierAuthorityPk".into(), value: pubkey_bs58(&ip_verifier_authority_pk), typ: "pubkey".into() },
        ],
    };

    write_fixture(dir, "global_state", &data, &meta);
}

fn generate_global_config(dir: &Path) {
    let owner = pubkey_from_byte(0x10);

    let val = GlobalConfig {
        account_type: AccountType::GlobalConfig,
        owner,
        bump_seed: 253,
        local_asn: 65000,
        remote_asn: 65001,
        device_tunnel_block: "10.100.0.0/16".parse().unwrap(),
        user_tunnel_block: "10.200.0.0/16".parse().unwrap(),
        multicastgroup_block: "239.0.0.0/8".parse().unwrap(),
        next_bgp_community: 10042,
        multicast_publisher_block: "148.51.120.0/21".parse().unwrap(),
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "GlobalConfig".into(),
        account_type: 2,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "2".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "BumpSeed".into(), value: "253".into(), typ: "u8".into() },
            FieldValue { name: "LocalAsn".into(), value: "65000".into(), typ: "u32".into() },
            FieldValue { name: "RemoteAsn".into(), value: "65001".into(), typ: "u32".into() },
            FieldValue { name: "DeviceTunnelBlock".into(), value: "10.100.0.0/16".into(), typ: "networkv4".into() },
            FieldValue { name: "UserTunnelBlock".into(), value: "10.200.0.0/16".into(), typ: "networkv4".into() },
            FieldValue { name: "MulticastGroupBlock".into(), value: "239.0.0.0/8".into(), typ: "networkv4".into() },
            FieldValue { name: "NextBgpCommunity".into(), value: "10042".into(), typ: "u16".into() },
            FieldValue { name: "MulticastPublisherBlock".into(), value: "148.51.120.0/21".into(), typ: "networkv4".into() },
        ],
    };

    write_fixture(dir, "global_config", &data, &meta);
}

fn generate_location(dir: &Path) {
    let owner = pubkey_from_byte(0x20);

    let val = Location {
        account_type: AccountType::Location,
        owner,
        index: 4,
        bump_seed: 252,
        lat: 52.3676,
        lng: 4.9041,
        loc_id: 4818,
        status: LocationStatus::Activated,
        code: "ams".into(),
        name: "Amsterdam".into(),
        country: "NL".into(),
        reference_count: 3,
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "Location".into(),
        account_type: 3,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "3".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "Index".into(), value: "4".into(), typ: "u128".into() },
            FieldValue { name: "BumpSeed".into(), value: "252".into(), typ: "u8".into() },
            FieldValue { name: "Lat".into(), value: "52.3676".into(), typ: "f64".into() },
            FieldValue { name: "Lng".into(), value: "4.9041".into(), typ: "f64".into() },
            FieldValue { name: "LocId".into(), value: "4818".into(), typ: "u32".into() },
            FieldValue { name: "Status".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "Code".into(), value: "ams".into(), typ: "string".into() },
            FieldValue { name: "Name".into(), value: "Amsterdam".into(), typ: "string".into() },
            FieldValue { name: "Country".into(), value: "NL".into(), typ: "string".into() },
            FieldValue { name: "ReferenceCount".into(), value: "3".into(), typ: "u32".into() },
        ],
    };

    write_fixture(dir, "location", &data, &meta);
}

fn generate_exchange(dir: &Path) {
    let owner = pubkey_from_byte(0x30);
    let device1_pk = pubkey_from_byte(0x31);
    let device2_pk = pubkey_from_byte(0x32);

    let val = Exchange {
        account_type: AccountType::Exchange,
        owner,
        index: 12,
        bump_seed: 251,
        lat: 52.3676,
        lng: 4.9041,
        bgp_community: 10100,
        unused: 0,
        status: ExchangeStatus::Activated,
        code: "xams".into(),
        name: "Amsterdam IX".into(),
        reference_count: 5,
        device1_pk,
        device2_pk,
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "Exchange".into(),
        account_type: 4,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "4".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "Index".into(), value: "12".into(), typ: "u128".into() },
            FieldValue { name: "BumpSeed".into(), value: "251".into(), typ: "u8".into() },
            FieldValue { name: "Lat".into(), value: "52.3676".into(), typ: "f64".into() },
            FieldValue { name: "Lng".into(), value: "4.9041".into(), typ: "f64".into() },
            FieldValue { name: "BgpCommunity".into(), value: "10100".into(), typ: "u16".into() },
            FieldValue { name: "Unused".into(), value: "0".into(), typ: "u16".into() },
            FieldValue { name: "Status".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "Code".into(), value: "xams".into(), typ: "string".into() },
            FieldValue { name: "Name".into(), value: "Amsterdam IX".into(), typ: "string".into() },
            FieldValue { name: "ReferenceCount".into(), value: "5".into(), typ: "u32".into() },
            FieldValue { name: "Device1Pk".into(), value: pubkey_bs58(&device1_pk), typ: "pubkey".into() },
            FieldValue { name: "Device2Pk".into(), value: pubkey_bs58(&device2_pk), typ: "pubkey".into() },
        ],
    };

    write_fixture(dir, "exchange", &data, &meta);
}

/// Build a canonical `Device` value used by `device.bin` and `device_future_version.bin`.
/// The trailing `interfaces` vec carries one Vpnv4 loopback with a `FlexAlgoNodeSegment`
/// and one physical user-tunnel-endpoint. `deprecated_interfaces: vec![]` because the custom Device
/// serializer projects the legacy on-disk slot from `interfaces` (always V2 per #3653).
fn canonical_device() -> (
    Device,
    solana_program::pubkey::Pubkey, // owner
    solana_program::pubkey::Pubkey, // location_pk
    solana_program::pubkey::Pubkey, // exchange_pk
    solana_program::pubkey::Pubkey, // metrics_publisher_pk
    solana_program::pubkey::Pubkey, // contributor_pk
    solana_program::pubkey::Pubkey, // flex_algo topology pk
) {
    let owner = pubkey_from_byte(0x40);
    let location_pk = pubkey_from_byte(0x41);
    let exchange_pk = pubkey_from_byte(0x42);
    let metrics_publisher_pk = pubkey_from_byte(0x43);
    let contributor_pk = pubkey_from_byte(0x44);
    let topology_pk = pubkey_from_byte(0x45);

    // size/version on the in-memory Interface are recomputed by the BorshSerialize
    // impl (interface.rs:687-688) — leave them at 0 here.
    let interfaces = vec![
        Interface {
            size: 0,
            version: 0,
            status: InterfaceStatus::Activated,
            name: "Loopback0".into(),
            interface_type: InterfaceType::Loopback,
            interface_cyoa: InterfaceCYOA::None,
            interface_dia: InterfaceDIA::None,
            loopback_type: LoopbackType::Vpnv4,
            bandwidth: 0,
            cir: 0,
            mtu: 9000,
            routing_mode: RoutingMode::Static,
            vlan_id: 0,
            ip_net: "10.0.0.1/32".parse().unwrap(),
            node_segment_idx: 100,
            user_tunnel_endpoint: false,
            flex_algo_node_segments: vec![FlexAlgoNodeSegment {
                topology: topology_pk,
                node_segment_idx: 300,
            }],
        },
        Interface {
            size: 0,
            version: 0,
            status: InterfaceStatus::Activated,
            name: "Ethernet1".into(),
            interface_type: InterfaceType::Physical,
            interface_cyoa: InterfaceCYOA::GREOverDIA,
            interface_dia: InterfaceDIA::DIA,
            loopback_type: LoopbackType::None,
            bandwidth: 10_000_000_000,
            cir: 5_000_000_000,
            mtu: 9000,
            routing_mode: RoutingMode::BGP,
            vlan_id: 100,
            ip_net: "172.16.0.1/30".parse().unwrap(),
            node_segment_idx: 200,
            user_tunnel_endpoint: true,
            flex_algo_node_segments: vec![],
        },
    ];

    let val = Device {
        account_type: AccountType::Device,
        owner,
        index: 7,
        bump_seed: 250,
        location_pk,
        exchange_pk,
        device_type: DeviceType::Edge,
        public_ip: Ipv4Addr::new(203, 0, 113, 1),
        status: DeviceStatus::Activated,
        code: "dz1".into(),
        dz_prefixes: vec!["10.10.0.0/24".parse().unwrap()].into(),
        metrics_publisher_pk,
        contributor_pk,
        mgmt_vrf: "mgmt".into(),
        deprecated_interfaces: vec![],
        interfaces,
        reference_count: 12,
        users_count: 5,
        max_users: 100,
        device_health: DeviceHealth::ReadyForUsers,
        desired_status: DeviceDesiredStatus::Activated,
        unicast_users_count: 3,
        multicast_subscribers_count: 2,
        max_unicast_users: 50,
        max_multicast_subscribers: 50,
        reserved_seats: 3,
        multicast_publishers_count: 1,
        max_multicast_publishers: 10,
        agent_ip: [203, 0, 113, 9].into(),
    };

    (val, owner, location_pk, exchange_pk, metrics_publisher_pk, contributor_pk, topology_pk)
}

/// Common `meta.fields` describing the canonical Device: legacy slot is the V2 projection
/// of `interfaces` (both elements have `Version = 1`, no FlexAlgoNodeSegments per
/// device.rs:527-534 / interface.rs:793-813); the trailing vec carries the full V4
/// Interface bodies including `flex_algo_node_segments`.
#[allow(clippy::too_many_arguments)]
fn canonical_device_fields(
    owner: &solana_program::pubkey::Pubkey,
    location_pk: &solana_program::pubkey::Pubkey,
    exchange_pk: &solana_program::pubkey::Pubkey,
    metrics_publisher_pk: &solana_program::pubkey::Pubkey,
    contributor_pk: &solana_program::pubkey::Pubkey,
    topology_pk: &solana_program::pubkey::Pubkey,
    new_interface0_size: u16,
    new_interface0_version: u8,
    new_interface1_size: u16,
    new_interface1_version: u8,
) -> Vec<FieldValue> {
    assert_eq!(CURRENT_INTERFACE_SCHEMA_VERSION, 4, "fixture assumes CURRENT_INTERFACE_SCHEMA_VERSION = 4");
    vec![
        FieldValue { name: "AccountType".into(), value: "5".into(), typ: "u8".into() },
        FieldValue { name: "Owner".into(), value: pubkey_bs58(owner), typ: "pubkey".into() },
        FieldValue { name: "Index".into(), value: "7".into(), typ: "u128".into() },
        FieldValue { name: "BumpSeed".into(), value: "250".into(), typ: "u8".into() },
        FieldValue { name: "LocationPk".into(), value: pubkey_bs58(location_pk), typ: "pubkey".into() },
        FieldValue { name: "ExchangePk".into(), value: pubkey_bs58(exchange_pk), typ: "pubkey".into() },
        FieldValue { name: "DeviceType".into(), value: "2".into(), typ: "u8".into() },
        FieldValue { name: "PublicIp".into(), value: "203.0.113.1".into(), typ: "ipv4".into() },
        FieldValue { name: "Status".into(), value: "1".into(), typ: "u8".into() },
        FieldValue { name: "Code".into(), value: "dz1".into(), typ: "string".into() },
        FieldValue { name: "DzPrefixesLen".into(), value: "1".into(), typ: "u32".into() },
        FieldValue { name: "DzPrefixes0".into(), value: "10.10.0.0/24".into(), typ: "networkv4".into() },
        FieldValue { name: "MetricsPublisherPk".into(), value: pubkey_bs58(metrics_publisher_pk), typ: "pubkey".into() },
        FieldValue { name: "ContributorPk".into(), value: pubkey_bs58(contributor_pk), typ: "pubkey".into() },
        FieldValue { name: "MgmtVrf".into(), value: "mgmt".into(), typ: "string".into() },
        FieldValue { name: "InterfacesLen".into(), value: "2".into(), typ: "u32".into() },
        // Interface 0 - V2 projection of Interface[0] (Loopback Vpnv4).
        FieldValue { name: "Interface0Version".into(), value: "1".into(), typ: "u8".into() },
        FieldValue { name: "Interface0Status".into(), value: "3".into(), typ: "u8".into() },
        FieldValue { name: "Interface0Name".into(), value: "Loopback0".into(), typ: "string".into() },
        FieldValue { name: "Interface0InterfaceType".into(), value: "1".into(), typ: "u8".into() },
        FieldValue { name: "Interface0InterfaceCYOA".into(), value: "0".into(), typ: "u8".into() },
        FieldValue { name: "Interface0InterfaceDIA".into(), value: "0".into(), typ: "u8".into() },
        FieldValue { name: "Interface0LoopbackType".into(), value: "1".into(), typ: "u8".into() },
        FieldValue { name: "Interface0Bandwidth".into(), value: "0".into(), typ: "u64".into() },
        FieldValue { name: "Interface0Cir".into(), value: "0".into(), typ: "u64".into() },
        FieldValue { name: "Interface0Mtu".into(), value: "9000".into(), typ: "u16".into() },
        FieldValue { name: "Interface0RoutingMode".into(), value: "0".into(), typ: "u8".into() },
        FieldValue { name: "Interface0VlanId".into(), value: "0".into(), typ: "u16".into() },
        FieldValue { name: "Interface0IpNet".into(), value: "10.0.0.1/32".into(), typ: "networkv4".into() },
        FieldValue { name: "Interface0NodeSegmentIdx".into(), value: "100".into(), typ: "u16".into() },
        FieldValue { name: "Interface0UserTunnelEndpoint".into(), value: "false".into(), typ: "bool".into() },
        // Interface 1 - V2 projection of Interface[1] (Physical user-tunnel-endpoint).
        FieldValue { name: "Interface1Version".into(), value: "1".into(), typ: "u8".into() },
        FieldValue { name: "Interface1Status".into(), value: "3".into(), typ: "u8".into() },
        FieldValue { name: "Interface1Name".into(), value: "Ethernet1".into(), typ: "string".into() },
        FieldValue { name: "Interface1InterfaceType".into(), value: "2".into(), typ: "u8".into() },
        FieldValue { name: "Interface1InterfaceCYOA".into(), value: "1".into(), typ: "u8".into() },
        FieldValue { name: "Interface1InterfaceDIA".into(), value: "1".into(), typ: "u8".into() },
        FieldValue { name: "Interface1LoopbackType".into(), value: "0".into(), typ: "u8".into() },
        FieldValue { name: "Interface1Bandwidth".into(), value: "10000000000".into(), typ: "u64".into() },
        FieldValue { name: "Interface1Cir".into(), value: "5000000000".into(), typ: "u64".into() },
        FieldValue { name: "Interface1Mtu".into(), value: "9000".into(), typ: "u16".into() },
        FieldValue { name: "Interface1RoutingMode".into(), value: "1".into(), typ: "u8".into() },
        FieldValue { name: "Interface1VlanId".into(), value: "100".into(), typ: "u16".into() },
        FieldValue { name: "Interface1IpNet".into(), value: "172.16.0.1/30".into(), typ: "networkv4".into() },
        FieldValue { name: "Interface1NodeSegmentIdx".into(), value: "200".into(), typ: "u16".into() },
        FieldValue { name: "Interface1UserTunnelEndpoint".into(), value: "true".into(), typ: "bool".into() },
        FieldValue { name: "ReferenceCount".into(), value: "12".into(), typ: "u32".into() },
        FieldValue { name: "UsersCount".into(), value: "5".into(), typ: "u16".into() },
        FieldValue { name: "MaxUsers".into(), value: "100".into(), typ: "u16".into() },
        FieldValue { name: "DeviceHealth".into(), value: "3".into(), typ: "u8".into() },
        FieldValue { name: "DesiredStatus".into(), value: "1".into(), typ: "u8".into() },
        FieldValue { name: "UnicastUsersCount".into(), value: "3".into(), typ: "u16".into() },
        FieldValue { name: "MulticastSubscribersCount".into(), value: "2".into(), typ: "u16".into() },
        FieldValue { name: "MaxUnicastUsers".into(), value: "50".into(), typ: "u16".into() },
        FieldValue { name: "MaxMulticastSubscribers".into(), value: "50".into(), typ: "u16".into() },
        FieldValue { name: "ReservedSeats".into(), value: "3".into(), typ: "u16".into() },
        FieldValue { name: "MulticastPublishersCount".into(), value: "1".into(), typ: "u16".into() },
        FieldValue { name: "MaxMulticastPublishers".into(), value: "10".into(), typ: "u16".into() },
        // Trailing interfaces vec.
        FieldValue { name: "NewInterfacesLen".into(), value: "2".into(), typ: "u32".into() },
        // Interface 0 - Loopback Vpnv4 with one FlexAlgoNodeSegment.
        FieldValue { name: "NewInterface0Size".into(), value: new_interface0_size.to_string(), typ: "u16".into() },
        FieldValue { name: "NewInterface0Version".into(), value: new_interface0_version.to_string(), typ: "u8".into() },
        FieldValue { name: "NewInterface0Status".into(), value: "3".into(), typ: "u8".into() },
        FieldValue { name: "NewInterface0Name".into(), value: "Loopback0".into(), typ: "string".into() },
        FieldValue { name: "NewInterface0InterfaceType".into(), value: "1".into(), typ: "u8".into() },
        FieldValue { name: "NewInterface0InterfaceCYOA".into(), value: "0".into(), typ: "u8".into() },
        FieldValue { name: "NewInterface0InterfaceDIA".into(), value: "0".into(), typ: "u8".into() },
        FieldValue { name: "NewInterface0LoopbackType".into(), value: "1".into(), typ: "u8".into() },
        FieldValue { name: "NewInterface0Bandwidth".into(), value: "0".into(), typ: "u64".into() },
        FieldValue { name: "NewInterface0Cir".into(), value: "0".into(), typ: "u64".into() },
        FieldValue { name: "NewInterface0Mtu".into(), value: "9000".into(), typ: "u16".into() },
        FieldValue { name: "NewInterface0RoutingMode".into(), value: "0".into(), typ: "u8".into() },
        FieldValue { name: "NewInterface0VlanId".into(), value: "0".into(), typ: "u16".into() },
        FieldValue { name: "NewInterface0IpNet".into(), value: "10.0.0.1/32".into(), typ: "networkv4".into() },
        FieldValue { name: "NewInterface0NodeSegmentIdx".into(), value: "100".into(), typ: "u16".into() },
        FieldValue { name: "NewInterface0UserTunnelEndpoint".into(), value: "false".into(), typ: "bool".into() },
        FieldValue { name: "NewInterface0FlexAlgoNodeSegmentsLen".into(), value: "1".into(), typ: "u32".into() },
        FieldValue { name: "NewInterface0FlexAlgoNodeSegments0Topology".into(), value: pubkey_bs58(topology_pk), typ: "pubkey".into() },
        FieldValue { name: "NewInterface0FlexAlgoNodeSegments0NodeSegmentIdx".into(), value: "300".into(), typ: "u16".into() },
        // Interface 1 - Physical user-tunnel-endpoint, no flex segments.
        FieldValue { name: "NewInterface1Size".into(), value: new_interface1_size.to_string(), typ: "u16".into() },
        FieldValue { name: "NewInterface1Version".into(), value: new_interface1_version.to_string(), typ: "u8".into() },
        FieldValue { name: "NewInterface1Status".into(), value: "3".into(), typ: "u8".into() },
        FieldValue { name: "NewInterface1Name".into(), value: "Ethernet1".into(), typ: "string".into() },
        FieldValue { name: "NewInterface1InterfaceType".into(), value: "2".into(), typ: "u8".into() },
        FieldValue { name: "NewInterface1InterfaceCYOA".into(), value: "1".into(), typ: "u8".into() },
        FieldValue { name: "NewInterface1InterfaceDIA".into(), value: "1".into(), typ: "u8".into() },
        FieldValue { name: "NewInterface1LoopbackType".into(), value: "0".into(), typ: "u8".into() },
        FieldValue { name: "NewInterface1Bandwidth".into(), value: "10000000000".into(), typ: "u64".into() },
        FieldValue { name: "NewInterface1Cir".into(), value: "5000000000".into(), typ: "u64".into() },
        FieldValue { name: "NewInterface1Mtu".into(), value: "9000".into(), typ: "u16".into() },
        FieldValue { name: "NewInterface1RoutingMode".into(), value: "1".into(), typ: "u8".into() },
        FieldValue { name: "NewInterface1VlanId".into(), value: "100".into(), typ: "u16".into() },
        FieldValue { name: "NewInterface1IpNet".into(), value: "172.16.0.1/30".into(), typ: "networkv4".into() },
        FieldValue { name: "NewInterface1NodeSegmentIdx".into(), value: "200".into(), typ: "u16".into() },
        FieldValue { name: "NewInterface1UserTunnelEndpoint".into(), value: "true".into(), typ: "bool".into() },
        FieldValue { name: "NewInterface1FlexAlgoNodeSegmentsLen".into(), value: "0".into(), typ: "u32".into() },
        FieldValue { name: "AgentIp".into(), value: "203.0.113.9".into(), typ: "ipv4".into() },
    ]
}

fn generate_device(dir: &Path) {
    let (val, owner, location_pk, exchange_pk, metrics_publisher_pk, contributor_pk, topology_pk) =
        canonical_device();

    // Use Device's custom BorshSerialize: projects the on-disk legacy `interfaces`
    // slot from `interfaces` (always V2 per #3653/#3667) and appends the
    // size-prefixed `interfaces` vec. SDKs read both, with the trailing vec
    // taking precedence over the rebuilt-from-legacy fallback.
    let data = borsh::to_vec(&val).unwrap();

    let size0 = val.interfaces[0].compute_on_disk_size().unwrap();
    let size1 = val.interfaces[1].compute_on_disk_size().unwrap();

    let meta = FixtureMeta {
        name: "Device".into(),
        account_type: 5,
        fields: canonical_device_fields(
            &owner, &location_pk, &exchange_pk, &metrics_publisher_pk, &contributor_pk, &topology_pk,
            size0, CURRENT_INTERFACE_SCHEMA_VERSION,
            size1, CURRENT_INTERFACE_SCHEMA_VERSION,
        ),
    };

    write_fixture(dir, "device", &data, &meta);
}

/// Hand-serialized device with the legacy `interfaces` vec populated and **no** trailing
/// `interfaces` vec — the pre-#3667 on-disk format. SDKs detect the absent trailing
/// bytes and rebuild `interfaces` from the legacy enum vec, stamping each entry with
/// `Version = CURRENT_INTERFACE_VERSION` and `Size = 0`.
fn generate_device_legacy(dir: &Path) {
    let owner = pubkey_from_byte(0x40);
    let location_pk = pubkey_from_byte(0x41);
    let exchange_pk = pubkey_from_byte(0x42);
    let metrics_publisher_pk = pubkey_from_byte(0x43);
    let contributor_pk = pubkey_from_byte(0x44);

    let val = Device {
        account_type: AccountType::Device,
        owner,
        index: 7,
        bump_seed: 250,
        location_pk,
        exchange_pk,
        device_type: DeviceType::Edge,
        public_ip: Ipv4Addr::new(203, 0, 113, 1),
        status: DeviceStatus::Activated,
        code: "dz1".into(),
        dz_prefixes: vec!["10.10.0.0/24".parse().unwrap()].into(),
        metrics_publisher_pk,
        contributor_pk,
        mgmt_vrf: "mgmt".into(),
        deprecated_interfaces: vec![
            InterfaceDeprecated::V1(InterfaceV1 {
                status: InterfaceStatus::Activated,
                name: "Loopback0".into(),
                interface_type: InterfaceType::Loopback,
                loopback_type: LoopbackType::Vpnv4,
                vlan_id: 0,
                ip_net: "10.0.0.1/32".parse().unwrap(),
                node_segment_idx: 100,
                user_tunnel_endpoint: false,
            }),
            InterfaceDeprecated::V2(InterfaceV2 {
                status: InterfaceStatus::Activated,
                name: "Ethernet1".into(),
                interface_type: InterfaceType::Physical,
                interface_cyoa: InterfaceCYOA::GREOverDIA,
                interface_dia: InterfaceDIA::DIA,
                loopback_type: LoopbackType::None,
                bandwidth: 10_000_000_000,
                cir: 5_000_000_000,
                mtu: 9000,
                routing_mode: RoutingMode::BGP,
                vlan_id: 100,
                ip_net: "172.16.0.1/30".parse().unwrap(),
                node_segment_idx: 200,
                user_tunnel_endpoint: true,
            }),
        ],
        interfaces: vec![],
        reference_count: 12,
        users_count: 5,
        max_users: 100,
        device_health: DeviceHealth::ReadyForUsers,
        desired_status: DeviceDesiredStatus::Activated,
        unicast_users_count: 3,
        multicast_subscribers_count: 2,
        max_unicast_users: 50,
        max_multicast_subscribers: 50,
        reserved_seats: 3,
        multicast_publishers_count: 1,
        max_multicast_publishers: 10,
        agent_ip: std::net::Ipv4Addr::UNSPECIFIED,
    };

    // Bypass Device::serialize so we don't write the trailing interfaces vec —
    // this is exactly the pre-#3667 byte shape the SDK legacy-fallback path consumes.
    let mut data = Vec::new();
    BorshSerialize::serialize(&val.account_type, &mut data).unwrap();
    BorshSerialize::serialize(&val.owner, &mut data).unwrap();
    BorshSerialize::serialize(&val.index, &mut data).unwrap();
    BorshSerialize::serialize(&val.bump_seed, &mut data).unwrap();
    BorshSerialize::serialize(&val.location_pk, &mut data).unwrap();
    BorshSerialize::serialize(&val.exchange_pk, &mut data).unwrap();
    BorshSerialize::serialize(&val.device_type, &mut data).unwrap();
    BorshSerialize::serialize(&val.public_ip, &mut data).unwrap();
    BorshSerialize::serialize(&val.status, &mut data).unwrap();
    BorshSerialize::serialize(&val.code, &mut data).unwrap();
    BorshSerialize::serialize(&val.dz_prefixes, &mut data).unwrap();
    BorshSerialize::serialize(&val.metrics_publisher_pk, &mut data).unwrap();
    BorshSerialize::serialize(&val.contributor_pk, &mut data).unwrap();
    BorshSerialize::serialize(&val.mgmt_vrf, &mut data).unwrap();
    BorshSerialize::serialize(&val.deprecated_interfaces, &mut data).unwrap();
    BorshSerialize::serialize(&val.reference_count, &mut data).unwrap();
    BorshSerialize::serialize(&val.users_count, &mut data).unwrap();
    BorshSerialize::serialize(&val.max_users, &mut data).unwrap();
    BorshSerialize::serialize(&val.device_health, &mut data).unwrap();
    BorshSerialize::serialize(&val.desired_status, &mut data).unwrap();
    BorshSerialize::serialize(&val.unicast_users_count, &mut data).unwrap();
    BorshSerialize::serialize(&val.multicast_subscribers_count, &mut data).unwrap();
    BorshSerialize::serialize(&val.max_unicast_users, &mut data).unwrap();
    BorshSerialize::serialize(&val.max_multicast_subscribers, &mut data).unwrap();
    BorshSerialize::serialize(&val.reserved_seats, &mut data).unwrap();
    BorshSerialize::serialize(&val.multicast_publishers_count, &mut data).unwrap();
    BorshSerialize::serialize(&val.max_multicast_publishers, &mut data).unwrap();

    let v = CURRENT_INTERFACE_SCHEMA_VERSION.to_string();
    let meta = FixtureMeta {
        name: "DeviceLegacy".into(),
        account_type: 5,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "5".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "Index".into(), value: "7".into(), typ: "u128".into() },
            FieldValue { name: "BumpSeed".into(), value: "250".into(), typ: "u8".into() },
            FieldValue { name: "LocationPk".into(), value: pubkey_bs58(&location_pk), typ: "pubkey".into() },
            FieldValue { name: "ExchangePk".into(), value: pubkey_bs58(&exchange_pk), typ: "pubkey".into() },
            FieldValue { name: "DeviceType".into(), value: "2".into(), typ: "u8".into() },
            FieldValue { name: "PublicIp".into(), value: "203.0.113.1".into(), typ: "ipv4".into() },
            FieldValue { name: "Status".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "Code".into(), value: "dz1".into(), typ: "string".into() },
            FieldValue { name: "DzPrefixesLen".into(), value: "1".into(), typ: "u32".into() },
            FieldValue { name: "DzPrefixes0".into(), value: "10.10.0.0/24".into(), typ: "networkv4".into() },
            FieldValue { name: "MetricsPublisherPk".into(), value: pubkey_bs58(&metrics_publisher_pk), typ: "pubkey".into() },
            FieldValue { name: "ContributorPk".into(), value: pubkey_bs58(&contributor_pk), typ: "pubkey".into() },
            FieldValue { name: "MgmtVrf".into(), value: "mgmt".into(), typ: "string".into() },
            FieldValue { name: "InterfacesLen".into(), value: "2".into(), typ: "u32".into() },
            // Interface 0 - V1 (legacy on-disk).
            FieldValue { name: "Interface0Version".into(), value: "0".into(), typ: "u8".into() },
            FieldValue { name: "Interface0Status".into(), value: "3".into(), typ: "u8".into() },
            FieldValue { name: "Interface0Name".into(), value: "Loopback0".into(), typ: "string".into() },
            FieldValue { name: "Interface0InterfaceType".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "Interface0LoopbackType".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "Interface0VlanId".into(), value: "0".into(), typ: "u16".into() },
            FieldValue { name: "Interface0IpNet".into(), value: "10.0.0.1/32".into(), typ: "networkv4".into() },
            FieldValue { name: "Interface0NodeSegmentIdx".into(), value: "100".into(), typ: "u16".into() },
            FieldValue { name: "Interface0UserTunnelEndpoint".into(), value: "false".into(), typ: "bool".into() },
            // Interface 1 - V2 (legacy on-disk).
            FieldValue { name: "Interface1Version".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "Interface1Status".into(), value: "3".into(), typ: "u8".into() },
            FieldValue { name: "Interface1Name".into(), value: "Ethernet1".into(), typ: "string".into() },
            FieldValue { name: "Interface1InterfaceType".into(), value: "2".into(), typ: "u8".into() },
            FieldValue { name: "Interface1InterfaceCYOA".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "Interface1InterfaceDIA".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "Interface1LoopbackType".into(), value: "0".into(), typ: "u8".into() },
            FieldValue { name: "Interface1Bandwidth".into(), value: "10000000000".into(), typ: "u64".into() },
            FieldValue { name: "Interface1Cir".into(), value: "5000000000".into(), typ: "u64".into() },
            FieldValue { name: "Interface1Mtu".into(), value: "9000".into(), typ: "u16".into() },
            FieldValue { name: "Interface1RoutingMode".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "Interface1VlanId".into(), value: "100".into(), typ: "u16".into() },
            FieldValue { name: "Interface1IpNet".into(), value: "172.16.0.1/30".into(), typ: "networkv4".into() },
            FieldValue { name: "Interface1NodeSegmentIdx".into(), value: "200".into(), typ: "u16".into() },
            FieldValue { name: "Interface1UserTunnelEndpoint".into(), value: "true".into(), typ: "bool".into() },
            FieldValue { name: "ReferenceCount".into(), value: "12".into(), typ: "u32".into() },
            FieldValue { name: "UsersCount".into(), value: "5".into(), typ: "u16".into() },
            FieldValue { name: "MaxUsers".into(), value: "100".into(), typ: "u16".into() },
            FieldValue { name: "DeviceHealth".into(), value: "3".into(), typ: "u8".into() },
            FieldValue { name: "DesiredStatus".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "UnicastUsersCount".into(), value: "3".into(), typ: "u16".into() },
            FieldValue { name: "MulticastSubscribersCount".into(), value: "2".into(), typ: "u16".into() },
            FieldValue { name: "MaxUnicastUsers".into(), value: "50".into(), typ: "u16".into() },
            FieldValue { name: "MaxMulticastSubscribers".into(), value: "50".into(), typ: "u16".into() },
            FieldValue { name: "ReservedSeats".into(), value: "3".into(), typ: "u16".into() },
            FieldValue { name: "MulticastPublishersCount".into(), value: "1".into(), typ: "u16".into() },
            FieldValue { name: "MaxMulticastPublishers".into(), value: "10".into(), typ: "u16".into() },
            // Rebuilt interfaces (size=0, version=current); both bodies mirror
            // the V2 projection of the legacy entries — V1's missing fields default per
            // `InterfaceV2::try_from(&InterfaceV1)` (interface.rs:353-374).
            FieldValue { name: "NewInterfacesLen".into(), value: "2".into(), typ: "u32".into() },
            FieldValue { name: "NewInterface0Size".into(), value: "0".into(), typ: "u16".into() },
            FieldValue { name: "NewInterface0Version".into(), value: v.clone(), typ: "u8".into() },
            FieldValue { name: "NewInterface0Status".into(), value: "3".into(), typ: "u8".into() },
            FieldValue { name: "NewInterface0Name".into(), value: "Loopback0".into(), typ: "string".into() },
            FieldValue { name: "NewInterface0InterfaceType".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "NewInterface0InterfaceCYOA".into(), value: "0".into(), typ: "u8".into() },
            FieldValue { name: "NewInterface0InterfaceDIA".into(), value: "0".into(), typ: "u8".into() },
            FieldValue { name: "NewInterface0LoopbackType".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "NewInterface0Mtu".into(), value: "9000".into(), typ: "u16".into() },
            FieldValue { name: "NewInterface0RoutingMode".into(), value: "0".into(), typ: "u8".into() },
            FieldValue { name: "NewInterface0VlanId".into(), value: "0".into(), typ: "u16".into() },
            FieldValue { name: "NewInterface0IpNet".into(), value: "10.0.0.1/32".into(), typ: "networkv4".into() },
            FieldValue { name: "NewInterface0NodeSegmentIdx".into(), value: "100".into(), typ: "u16".into() },
            FieldValue { name: "NewInterface0UserTunnelEndpoint".into(), value: "false".into(), typ: "bool".into() },
            FieldValue { name: "NewInterface0FlexAlgoNodeSegmentsLen".into(), value: "0".into(), typ: "u32".into() },
            FieldValue { name: "NewInterface1Size".into(), value: "0".into(), typ: "u16".into() },
            FieldValue { name: "NewInterface1Version".into(), value: v, typ: "u8".into() },
            FieldValue { name: "NewInterface1Status".into(), value: "3".into(), typ: "u8".into() },
            FieldValue { name: "NewInterface1Name".into(), value: "Ethernet1".into(), typ: "string".into() },
            FieldValue { name: "NewInterface1InterfaceType".into(), value: "2".into(), typ: "u8".into() },
            FieldValue { name: "NewInterface1InterfaceCYOA".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "NewInterface1InterfaceDIA".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "NewInterface1LoopbackType".into(), value: "0".into(), typ: "u8".into() },
            FieldValue { name: "NewInterface1Bandwidth".into(), value: "10000000000".into(), typ: "u64".into() },
            FieldValue { name: "NewInterface1Cir".into(), value: "5000000000".into(), typ: "u64".into() },
            FieldValue { name: "NewInterface1Mtu".into(), value: "9000".into(), typ: "u16".into() },
            FieldValue { name: "NewInterface1RoutingMode".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "NewInterface1VlanId".into(), value: "100".into(), typ: "u16".into() },
            FieldValue { name: "NewInterface1IpNet".into(), value: "172.16.0.1/30".into(), typ: "networkv4".into() },
            FieldValue { name: "NewInterface1NodeSegmentIdx".into(), value: "200".into(), typ: "u16".into() },
            FieldValue { name: "NewInterface1UserTunnelEndpoint".into(), value: "true".into(), typ: "bool".into() },
            FieldValue { name: "NewInterface1FlexAlgoNodeSegmentsLen".into(), value: "0".into(), typ: "u32".into() },
            FieldValue { name: "AgentIp".into(), value: "0.0.0.0".into(), typ: "ipv4".into() },
        ],
    };

    write_fixture(dir, "device_legacy", &data, &meta);
}

/// Same on-disk shape as `device.bin`, but the **last** trailing-vec element is doctored
/// with `version = 5` (a hypothetical future version) and `size += 8`, with 8 trailing
/// `0xAB` filler bytes after its body, before `agent_ip`. SDK readers consume the known body fields
/// then `seek(start + size)` over the junk — exercising the constant-time skip path.
const FUTURE_VERSION: u8 = 5;
const FUTURE_VERSION_JUNK: usize = 8;

fn generate_device_future_version(dir: &Path) {
    let (val, owner, location_pk, exchange_pk, metrics_publisher_pk, contributor_pk, topology_pk) =
        canonical_device();

    let mut data = borsh::to_vec(&val).unwrap();

    // The trailing vec elements are written contiguously, followed only by the 4-byte
    // agent_ip. Locate the last element's size+version header by subtracting both.
    let last = val.interfaces.last().expect("non-empty");
    let last_size = last.compute_on_disk_size().unwrap();
    let new_last_size = last_size + FUTURE_VERSION_JUNK as u16;
    let body_end = data.len() - 4;
    let last_start = body_end - last_size as usize;

    // Bump size and version in place, then insert junk bytes after the body, before agent_ip.
    data[last_start..last_start + 2].copy_from_slice(&new_last_size.to_le_bytes());
    data[last_start + 2] = FUTURE_VERSION;
    data.splice(body_end..body_end, std::iter::repeat_n(0xAB, FUTURE_VERSION_JUNK));

    let size0 = val.interfaces[0].compute_on_disk_size().unwrap();

    let meta = FixtureMeta {
        name: "DeviceFutureVersion".into(),
        account_type: 5,
        fields: canonical_device_fields(
            &owner, &location_pk, &exchange_pk, &metrics_publisher_pk, &contributor_pk, &topology_pk,
            size0, CURRENT_INTERFACE_SCHEMA_VERSION,
            new_last_size, FUTURE_VERSION,
        ),
    };

    write_fixture(dir, "device_future_version", &data, &meta);
}

fn generate_link(dir: &Path) {
    let owner = pubkey_from_byte(0x50);
    let side_a_pk = pubkey_from_byte(0x51);
    let side_z_pk = pubkey_from_byte(0x52);
    let contributor_pk = pubkey_from_byte(0x53);

    let val = Link {
        account_type: AccountType::Link,
        owner,
        index: 99,
        bump_seed: 249,
        side_a_pk,
        side_z_pk,
        link_type: LinkLinkType::WAN,
        bandwidth: 10_000_000_000,
        mtu: 9000,
        delay_ns: 5_000_000,
        jitter_ns: 100_000,
        tunnel_id: 500,
        tunnel_net: "169.254.1.0/30".parse().unwrap(),
        status: LinkStatus::Activated,
        code: "ams-fra".into(),
        contributor_pk,
        side_a_iface_name: "Ethernet2".into(),
        side_z_iface_name: "Ethernet2".into(),
        delay_override_ns: 0,
        link_health: LinkHealth::ReadyForService,
        desired_status: LinkDesiredStatus::Activated,
        link_topologies: vec![],
        link_flags: 0,
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "Link".into(),
        account_type: 6,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "6".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "Index".into(), value: "99".into(), typ: "u128".into() },
            FieldValue { name: "BumpSeed".into(), value: "249".into(), typ: "u8".into() },
            FieldValue { name: "SideAPk".into(), value: pubkey_bs58(&side_a_pk), typ: "pubkey".into() },
            FieldValue { name: "SideZPk".into(), value: pubkey_bs58(&side_z_pk), typ: "pubkey".into() },
            FieldValue { name: "LinkType".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "Bandwidth".into(), value: "10000000000".into(), typ: "u64".into() },
            FieldValue { name: "Mtu".into(), value: "9000".into(), typ: "u32".into() },
            FieldValue { name: "DelayNs".into(), value: "5000000".into(), typ: "u64".into() },
            FieldValue { name: "JitterNs".into(), value: "100000".into(), typ: "u64".into() },
            FieldValue { name: "TunnelId".into(), value: "500".into(), typ: "u16".into() },
            FieldValue { name: "TunnelNet".into(), value: "169.254.1.0/30".into(), typ: "networkv4".into() },
            FieldValue { name: "Status".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "Code".into(), value: "ams-fra".into(), typ: "string".into() },
            FieldValue { name: "ContributorPk".into(), value: pubkey_bs58(&contributor_pk), typ: "pubkey".into() },
            FieldValue { name: "SideAIfaceName".into(), value: "Ethernet2".into(), typ: "string".into() },
            FieldValue { name: "SideZIfaceName".into(), value: "Ethernet2".into(), typ: "string".into() },
            FieldValue { name: "DelayOverrideNs".into(), value: "0".into(), typ: "u64".into() },
            FieldValue { name: "LinkHealth".into(), value: "2".into(), typ: "u8".into() },
            FieldValue { name: "DesiredStatus".into(), value: "1".into(), typ: "u8".into() },
        ],
    };

    write_fixture(dir, "link", &data, &meta);
}

fn generate_user(dir: &Path) {
    let owner = pubkey_from_byte(0x60);
    let tenant_pk = pubkey_from_byte(0x61);
    let device_pk = pubkey_from_byte(0x62);
    let publisher_pk = pubkey_from_byte(0x63);
    let subscriber_pk = pubkey_from_byte(0x64);
    let validator_pubkey = pubkey_from_byte(0x65);
    let feed_pk_a = pubkey_from_byte(0x67);
    let feed_pk_b = pubkey_from_byte(0x68);
    let accesspass_pk = pubkey_from_byte(0x69);

    let val = User {
        account_type: AccountType::User,
        owner,
        index: 200,
        bump_seed: 248,
        user_type: UserType::Multicast,
        tenant_pk,
        device_pk,
        cyoa_type: UserCYOA::GREOverFabric,
        client_ip: Ipv4Addr::new(198, 51, 100, 10),
        dz_ip: Ipv4Addr::new(10, 200, 0, 1),
        tunnel_id: 100,
        tunnel_net: "169.254.100.0/30".parse().unwrap(),
        status: UserStatus::Activated,
        publishers: vec![publisher_pk],
        subscribers: vec![subscriber_pk],
        validator_pubkey,
        tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
        tunnel_flags: 0,
        bgp_status: BGPStatus::Up,
        last_bgp_up_at: 1_700_000_000,
        last_bgp_reported_at: 1_700_000_100,
        bgp_rtt_ns: 5_500_000,
        feed_pks: vec![feed_pk_a, feed_pk_b],
        accesspass_pk,
        holds_pass_seat: false,
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "User".into(),
        account_type: 7,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "7".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "Index".into(), value: "200".into(), typ: "u128".into() },
            FieldValue { name: "BumpSeed".into(), value: "248".into(), typ: "u8".into() },
            FieldValue { name: "UserType".into(), value: "3".into(), typ: "u8".into() },
            FieldValue { name: "TenantPk".into(), value: pubkey_bs58(&tenant_pk), typ: "pubkey".into() },
            FieldValue { name: "DevicePk".into(), value: pubkey_bs58(&device_pk), typ: "pubkey".into() },
            FieldValue { name: "CyoaType".into(), value: "2".into(), typ: "u8".into() },
            FieldValue { name: "ClientIp".into(), value: "198.51.100.10".into(), typ: "ipv4".into() },
            FieldValue { name: "DzIp".into(), value: "10.200.0.1".into(), typ: "ipv4".into() },
            FieldValue { name: "TunnelId".into(), value: "100".into(), typ: "u16".into() },
            FieldValue { name: "TunnelNet".into(), value: "169.254.100.0/30".into(), typ: "networkv4".into() },
            FieldValue { name: "Status".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "PublishersLen".into(), value: "1".into(), typ: "u32".into() },
            FieldValue { name: "Publishers0".into(), value: pubkey_bs58(&publisher_pk), typ: "pubkey".into() },
            FieldValue { name: "SubscribersLen".into(), value: "1".into(), typ: "u32".into() },
            FieldValue { name: "Subscribers0".into(), value: pubkey_bs58(&subscriber_pk), typ: "pubkey".into() },
            FieldValue { name: "ValidatorPubkey".into(), value: pubkey_bs58(&validator_pubkey), typ: "pubkey".into() },
            FieldValue { name: "TunnelEndpoint".into(), value: "0.0.0.0".into(), typ: "ipv4".into() },
            FieldValue { name: "TunnelFlags".into(), value: "0".into(), typ: "u8".into() },
            FieldValue { name: "BgpStatus".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "LastBgpUpAt".into(), value: "1700000000".into(), typ: "u64".into() },
            FieldValue { name: "LastBgpReportedAt".into(), value: "1700000100".into(), typ: "u64".into() },
            FieldValue { name: "BgpRttNs".into(), value: "5500000".into(), typ: "u64".into() },
            FieldValue { name: "FeedPksLen".into(), value: "2".into(), typ: "u32".into() },
            FieldValue { name: "FeedPks0".into(), value: pubkey_bs58(&feed_pk_a), typ: "pubkey".into() },
            FieldValue { name: "FeedPks1".into(), value: pubkey_bs58(&feed_pk_b), typ: "pubkey".into() },
            FieldValue { name: "AccessPassPk".into(), value: pubkey_bs58(&accesspass_pk), typ: "pubkey".into() },
            FieldValue { name: "HoldsPassSeat".into(), value: "false".into(), typ: "bool".into() },
        ],
    };

    write_fixture(dir, "user", &data, &meta);
}

fn generate_multicast_group(dir: &Path) {
    let owner = pubkey_from_byte(0x70);
    let tenant_pk = pubkey_from_byte(0x71);
    // Not zero, so a decoder that skips the field fails the fixture rather than reading a default.
    let bond_ref = pubkey_from_byte(0x72);

    let val = MulticastGroup {
        account_type: AccountType::MulticastGroup,
        owner,
        index: 30,
        bump_seed: 247,
        tenant_pk,
        multicast_ip: Ipv4Addr::new(239, 1, 1, 1),
        max_bandwidth: 1_000_000_000,
        status: MulticastGroupStatus::Activated,
        code: "demo".into(),
        publisher_count: 2,
        subscriber_count: 10,
        bond_ref,
        private: true,
        max_publishers: 2,
        max_subscribers: 10,
        feed_count: 3,
        autosubscribe: 3,
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "MulticastGroup".into(),
        account_type: 8,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "8".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "Index".into(), value: "30".into(), typ: "u128".into() },
            FieldValue { name: "BumpSeed".into(), value: "247".into(), typ: "u8".into() },
            FieldValue { name: "TenantPk".into(), value: pubkey_bs58(&tenant_pk), typ: "pubkey".into() },
            FieldValue { name: "MulticastIp".into(), value: "239.1.1.1".into(), typ: "ipv4".into() },
            FieldValue { name: "MaxBandwidth".into(), value: "1000000000".into(), typ: "u64".into() },
            FieldValue { name: "Status".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "Code".into(), value: "demo".into(), typ: "string".into() },
            FieldValue { name: "PublisherCount".into(), value: "2".into(), typ: "u32".into() },
            FieldValue { name: "SubscriberCount".into(), value: "10".into(), typ: "u32".into() },
            FieldValue { name: "BondRef".into(), value: pubkey_bs58(&bond_ref), typ: "pubkey".into() },
            FieldValue { name: "Private".into(), value: "true".into(), typ: "bool".into() },
            FieldValue { name: "MaxPublishers".into(), value: "2".into(), typ: "u32".into() },
            FieldValue { name: "MaxSubscribers".into(), value: "10".into(), typ: "u32".into() },
            FieldValue { name: "FeedCount".into(), value: "3".into(), typ: "u32".into() },
            FieldValue { name: "Autosubscribe".into(), value: "3".into(), typ: "u8".into() },
        ],
    };

    write_fixture(dir, "multicast_group", &data, &meta);
}

fn generate_program_config(dir: &Path) {
    let val = ProgramConfig {
        account_type: AccountType::ProgramConfig,
        bump_seed: 246,
        version: ProgramVersion {
            major: 1,
            minor: 2,
            patch: 3,
        },
        min_compatible_version: ProgramVersion {
            major: 1,
            minor: 0,
            patch: 0,
        },
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "ProgramConfig".into(),
        account_type: 9,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "9".into(), typ: "u8".into() },
            FieldValue { name: "BumpSeed".into(), value: "246".into(), typ: "u8".into() },
            FieldValue { name: "VersionMajor".into(), value: "1".into(), typ: "u32".into() },
            FieldValue { name: "VersionMinor".into(), value: "2".into(), typ: "u32".into() },
            FieldValue { name: "VersionPatch".into(), value: "3".into(), typ: "u32".into() },
            FieldValue { name: "MinCompatibleVersionMajor".into(), value: "1".into(), typ: "u32".into() },
            FieldValue { name: "MinCompatibleVersionMinor".into(), value: "0".into(), typ: "u32".into() },
            FieldValue { name: "MinCompatibleVersionPatch".into(), value: "0".into(), typ: "u32".into() },
        ],
    };

    write_fixture(dir, "program_config", &data, &meta);
}

fn generate_contributor(dir: &Path) {
    let owner = pubkey_from_byte(0x80);
    let ops_manager_pk = pubkey_from_byte(0x81);

    let val = Contributor {
        account_type: AccountType::Contributor,
        owner,
        index: 550,
        bump_seed: 245,
        status: ContributorStatus::Activated,
        code: "co01".into(),
        reference_count: 7,
        ops_manager_pk,
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "Contributor".into(),
        account_type: 10,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "10".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "Index".into(), value: "550".into(), typ: "u128".into() },
            FieldValue { name: "BumpSeed".into(), value: "245".into(), typ: "u8".into() },
            FieldValue { name: "Status".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "Code".into(), value: "co01".into(), typ: "string".into() },
            FieldValue { name: "ReferenceCount".into(), value: "7".into(), typ: "u32".into() },
            FieldValue { name: "OpsManagerPk".into(), value: pubkey_bs58(&ops_manager_pk), typ: "pubkey".into() },
        ],
    };

    write_fixture(dir, "contributor", &data, &meta);
}

fn generate_access_pass(dir: &Path) {
    let owner = pubkey_from_byte(0x90);
    let user_payer = pubkey_from_byte(0x91);

    let val = AccessPass {
        account_type: AccountType::AccessPass,
        owner,
        bump_seed: 244,
        accesspass_type: AccessPassType::Prepaid,
        client_ip: Ipv4Addr::new(198, 51, 100, 20),
        user_payer,
        last_access_epoch: u64::MAX,
        connection_count: 3,
        status: AccessPassStatus::Connected,
        mgroup_pub_allowlist: vec![],
        mgroup_sub_allowlist: vec![],
        flags: 0x01,
        tenant_allowlist: vec![],
        unicast_user_count: 2,
        max_unicast_users: 4,
        public_multicast_user_count: 1,
        max_public_multicast_users: 3,
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "AccessPass".into(),
        account_type: 11,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "11".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "BumpSeed".into(), value: "244".into(), typ: "u8".into() },
            FieldValue { name: "AccessPassType".into(), value: "0".into(), typ: "u8".into() },
            FieldValue { name: "ClientIp".into(), value: "198.51.100.20".into(), typ: "ipv4".into() },
            FieldValue { name: "UserPayer".into(), value: pubkey_bs58(&user_payer), typ: "pubkey".into() },
            FieldValue { name: "LastAccessEpoch".into(), value: "18446744073709551615".into(), typ: "u64".into() },
            FieldValue { name: "ConnectionCount".into(), value: "3".into(), typ: "u16".into() },
            FieldValue { name: "Status".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "MgroupPubAllowlistLen".into(), value: "0".into(), typ: "u32".into() },
            FieldValue { name: "MgroupSubAllowlistLen".into(), value: "0".into(), typ: "u32".into() },
            FieldValue { name: "Flags".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "TenantAllowlistLen".into(), value: "0".into(), typ: "u32".into() },
            FieldValue { name: "UnicastUserCount".into(), value: "2".into(), typ: "u16".into() },
            FieldValue { name: "MaxUnicastUsers".into(), value: "4".into(), typ: "u16".into() },
            FieldValue { name: "MulticastUserCount".into(), value: "1".into(), typ: "u16".into() },
            FieldValue { name: "MaxMulticastUsers".into(), value: "3".into(), typ: "u16".into() },
        ],
    };

    write_fixture(dir, "access_pass", &data, &meta);
}

fn generate_access_pass_validator(dir: &Path) {
    let owner = pubkey_from_byte(0xA0);
    let user_payer = pubkey_from_byte(0xA1);
    let validator_pk = pubkey_from_byte(0xA2);
    let mgroup_pub = pubkey_from_byte(0xA3);
    let mgroup_sub = pubkey_from_byte(0xA4);

    let val = AccessPass {
        account_type: AccountType::AccessPass,
        owner,
        bump_seed: 243,
        accesspass_type: AccessPassType::SolanaValidator(validator_pk),
        client_ip: Ipv4Addr::new(10, 0, 0, 50),
        user_payer,
        last_access_epoch: 1000,
        connection_count: 1,
        status: AccessPassStatus::Connected,
        mgroup_pub_allowlist: vec![mgroup_pub],
        mgroup_sub_allowlist: vec![mgroup_sub],
        flags: 0x03,
        tenant_allowlist: vec![],
        unicast_user_count: 0,
        max_unicast_users: 5,
        public_multicast_user_count: 0,
        max_public_multicast_users: 2,
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "AccessPassValidator".into(),
        account_type: 11,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "11".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "BumpSeed".into(), value: "243".into(), typ: "u8".into() },
            FieldValue { name: "AccessPassType".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "AccessPassTypeValidatorPubkey".into(), value: pubkey_bs58(&validator_pk), typ: "pubkey".into() },
            FieldValue { name: "ClientIp".into(), value: "10.0.0.50".into(), typ: "ipv4".into() },
            FieldValue { name: "UserPayer".into(), value: pubkey_bs58(&user_payer), typ: "pubkey".into() },
            FieldValue { name: "LastAccessEpoch".into(), value: "1000".into(), typ: "u64".into() },
            FieldValue { name: "ConnectionCount".into(), value: "1".into(), typ: "u16".into() },
            FieldValue { name: "Status".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "MgroupPubAllowlistLen".into(), value: "1".into(), typ: "u32".into() },
            FieldValue { name: "MgroupPubAllowlist0".into(), value: pubkey_bs58(&mgroup_pub), typ: "pubkey".into() },
            FieldValue { name: "MgroupSubAllowlistLen".into(), value: "1".into(), typ: "u32".into() },
            FieldValue { name: "MgroupSubAllowlist0".into(), value: pubkey_bs58(&mgroup_sub), typ: "pubkey".into() },
            FieldValue { name: "Flags".into(), value: "3".into(), typ: "u8".into() },
            FieldValue { name: "TenantAllowlistLen".into(), value: "0".into(), typ: "u32".into() },
            FieldValue { name: "UnicastUserCount".into(), value: "0".into(), typ: "u16".into() },
            FieldValue { name: "MaxUnicastUsers".into(), value: "5".into(), typ: "u16".into() },
            FieldValue { name: "MulticastUserCount".into(), value: "0".into(), typ: "u16".into() },
            FieldValue { name: "MaxMulticastUsers".into(), value: "2".into(), typ: "u16".into() },
        ],
    };

    write_fixture(dir, "access_pass_validator", &data, &meta);
}

fn generate_access_pass_edge_seat(dir: &Path) {
    let owner = pubkey_from_byte(0xB0);
    let user_payer = pubkey_from_byte(0xB1);
    let feed_key = pubkey_from_byte(0xB2);

    // EdgeSeat pass with allow_multiple_ip set and per-category caps populated.
    // The EdgeSeat carries one FeedSeat carrying the feed's full billing state (feed_key +
    // max_users + max_future_users + current_users + anniversary_day + window_end + terminates_at).
    let val = AccessPass {
        account_type: AccountType::AccessPass,
        owner,
        bump_seed: 242,
        accesspass_type: AccessPassType::EdgeSeat(vec![FeedSeat {
            feed_key,
            max_users: 7,
            max_future_users: 4,
            current_users: 3,
            anniversary_day: 15,
            window_end: 1_800_000_000,
            terminates_at: 1_900_000_000,
        }]),
        client_ip: Ipv4Addr::UNSPECIFIED,
        user_payer,
        last_access_epoch: u64::MAX,
        connection_count: 3,
        status: AccessPassStatus::Connected,
        mgroup_pub_allowlist: vec![],
        mgroup_sub_allowlist: vec![],
        flags: 0x02, // ALLOW_MULTIPLE_IP
        tenant_allowlist: vec![],
        unicast_user_count: 2,
        max_unicast_users: 4,
        public_multicast_user_count: 1,
        max_public_multicast_users: 3,
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "AccessPassEdgeSeat".into(),
        account_type: 11,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "11".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "BumpSeed".into(), value: "242".into(), typ: "u8".into() },
            FieldValue { name: "AccessPassType".into(), value: "4".into(), typ: "u8".into() },
            FieldValue { name: "EdgeSeatFeedSeatsLen".into(), value: "1".into(), typ: "u32".into() },
            FieldValue { name: "EdgeSeatFeedSeat0FeedKey".into(), value: pubkey_bs58(&feed_key), typ: "pubkey".into() },
            FieldValue { name: "EdgeSeatFeedSeat0MaxUsers".into(), value: "7".into(), typ: "u8".into() },
            FieldValue { name: "EdgeSeatFeedSeat0MaxFutureUsers".into(), value: "4".into(), typ: "u8".into() },
            FieldValue { name: "EdgeSeatFeedSeat0CurrentUsers".into(), value: "3".into(), typ: "u8".into() },
            FieldValue { name: "EdgeSeatFeedSeat0AnniversaryDay".into(), value: "15".into(), typ: "u8".into() },
            FieldValue { name: "EdgeSeatFeedSeat0WindowEnd".into(), value: "1800000000".into(), typ: "i64".into() },
            FieldValue { name: "EdgeSeatFeedSeat0TerminatesAt".into(), value: "1900000000".into(), typ: "i64".into() },
            FieldValue { name: "ClientIp".into(), value: "0.0.0.0".into(), typ: "ipv4".into() },
            FieldValue { name: "UserPayer".into(), value: pubkey_bs58(&user_payer), typ: "pubkey".into() },
            FieldValue { name: "LastAccessEpoch".into(), value: "18446744073709551615".into(), typ: "u64".into() },
            FieldValue { name: "ConnectionCount".into(), value: "3".into(), typ: "u16".into() },
            FieldValue { name: "Status".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "MgroupPubAllowlistLen".into(), value: "0".into(), typ: "u32".into() },
            FieldValue { name: "MgroupSubAllowlistLen".into(), value: "0".into(), typ: "u32".into() },
            FieldValue { name: "Flags".into(), value: "2".into(), typ: "u8".into() },
            FieldValue { name: "TenantAllowlistLen".into(), value: "0".into(), typ: "u32".into() },
            FieldValue { name: "UnicastUserCount".into(), value: "2".into(), typ: "u16".into() },
            FieldValue { name: "MaxUnicastUsers".into(), value: "4".into(), typ: "u16".into() },
            FieldValue { name: "MulticastUserCount".into(), value: "1".into(), typ: "u16".into() },
            FieldValue { name: "MaxMulticastUsers".into(), value: "3".into(), typ: "u16".into() },
        ],
    };

    write_fixture(dir, "access_pass_edge_seat", &data, &meta);
}

/// Borsh-encoded `Feed` account. Field order: account_type, owner, bump_seed, code, name,
/// exchange (Pubkey), groups (Vec<Pubkey>), then the RFC-29 tail: builder, bond_ref, spec_id,
/// sla_hash, committed_rate_bits_per_sec, status. Two groups, so the vec decoding is exercised.
fn generate_feed(dir: &Path) {
    let owner = pubkey_from_byte(0xE0);
    let exchange = pubkey_from_byte(0xE1);
    let group0 = pubkey_from_byte(0xE2);
    let group1 = pubkey_from_byte(0xE3);
    let builder = pubkey_from_byte(0xE4);
    let bond_ref = pubkey_from_byte(0xE5);

    let val = Feed {
        account_type: AccountType::Feed,
        owner,
        bump_seed: 239,
        code: "shreds".into(),
        name: "Shreds".into(),
        exchange,
        groups: vec![group0, group1],
        builder,
        bond_ref,
        spec_id: "top-of-book@v1.0.0".into(),
        sla_hash: [0xE6; 32],
        committed_rate_bits_per_sec: 1_000_000_000,
        status: FeedStatus::Retiring,
        halted_by: Pubkey::default(),
        // A distinct nonzero timestamp, so a decoder that reads the wrong offset, the wrong width
        // or drops the field cannot pass. Negative, because `retires_at` is an i64 and a positive
        // value cannot tell a signed read from an unsigned one.
        retires_at: -1_764_547_200,
        feed_chain: FeedChain::Hyperliquid,
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "Feed".into(),
        account_type: 18,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "18".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "BumpSeed".into(), value: "239".into(), typ: "u8".into() },
            FieldValue { name: "Code".into(), value: "shreds".into(), typ: "string".into() },
            FieldValue { name: "Name".into(), value: "Shreds".into(), typ: "string".into() },
            FieldValue { name: "Exchange".into(), value: pubkey_bs58(&exchange), typ: "pubkey".into() },
            FieldValue { name: "GroupsLen".into(), value: "2".into(), typ: "u32".into() },
            FieldValue { name: "Group0".into(), value: pubkey_bs58(&group0), typ: "pubkey".into() },
            FieldValue { name: "Group1".into(), value: pubkey_bs58(&group1), typ: "pubkey".into() },
            FieldValue { name: "Builder".into(), value: pubkey_bs58(&builder), typ: "pubkey".into() },
            FieldValue { name: "BondRef".into(), value: pubkey_bs58(&bond_ref), typ: "pubkey".into() },
            FieldValue { name: "SpecId".into(), value: "top-of-book@v1.0.0".into(), typ: "string".into() },
            FieldValue { name: "SlaHash".into(), value: "e6".repeat(32), typ: "string".into() },
            FieldValue { name: "CommittedRateBitsPerSec".into(), value: "1000000000".into(), typ: "u64".into() },
            FieldValue { name: "Status".into(), value: "4".into(), typ: "u8".into() },
            FieldValue { name: "HaltedBy".into(), value: pubkey_bs58(&Pubkey::default()), typ: "pubkey".into() },
            FieldValue { name: "RetiresAt".into(), value: "-1764547200".into(), typ: "i64".into() },
            FieldValue { name: "FeedChain".into(), value: "2".into(), typ: "u8".into() },
        ],
    };

    write_fixture(dir, "feed", &data, &meta);
}

/// A `Feed` account as written before RFC-29: everything through `groups` and nothing after.
/// SDK decoders must read it, default the RFC-29 fields, and report it Active rather than Pending,
/// which is the shape of every feed live on the ledger today.
fn generate_feed_legacy(dir: &Path) {
    let owner = pubkey_from_byte(0xF0);
    let exchange = pubkey_from_byte(0xF1);
    let group0 = pubkey_from_byte(0xF2);

    // A tuple, not a `Feed`: the point is to emit the old field set only, which the current struct
    // can no longer produce.
    let data = borsh::to_vec(&(
        AccountType::Feed,
        owner,
        238u8,
        "legacy".to_string(),
        "Legacy".to_string(),
        exchange,
        vec![group0],
    ))
    .unwrap();

    let meta = FixtureMeta {
        name: "FeedLegacy".into(),
        account_type: 18,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "18".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "BumpSeed".into(), value: "238".into(), typ: "u8".into() },
            FieldValue { name: "Code".into(), value: "legacy".into(), typ: "string".into() },
            FieldValue { name: "Name".into(), value: "Legacy".into(), typ: "string".into() },
            FieldValue { name: "Exchange".into(), value: pubkey_bs58(&exchange), typ: "pubkey".into() },
            FieldValue { name: "GroupsLen".into(), value: "1".into(), typ: "u32".into() },
            FieldValue { name: "Group0".into(), value: pubkey_bs58(&group0), typ: "pubkey".into() },
            // Status the decoder must synthesize, since the bytes carry none.
            FieldValue { name: "Status".into(), value: "1".into(), typ: "u8".into() },
        ],
    };

    write_fixture(dir, "feed_legacy", &data, &meta);
}

fn generate_tenant(dir: &Path) {
    let owner = pubkey_from_byte(0xD0);
    let admin_pk = pubkey_from_byte(0xD1);
    let token_account = pubkey_from_byte(0xD2);

    let val = Tenant {
        account_type: AccountType::Tenant,
        owner,
        bump_seed: 240,
        code: "acme".into(),
        vrf_id: 500,
        reference_count: 2,
        administrators: vec![admin_pk],
        payment_status: TenantPaymentStatus::Paid,
        token_account,
        metro_routing: true,
        route_liveness: false,
        billing: TenantBillingConfig::default(),
        include_topologies: vec![],
    };

    let data = borsh::to_vec(&val).unwrap();

    let meta = FixtureMeta {
        name: "Tenant".into(),
        account_type: 13,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "13".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "BumpSeed".into(), value: "240".into(), typ: "u8".into() },
            FieldValue { name: "Code".into(), value: "acme".into(), typ: "string".into() },
            FieldValue { name: "VrfId".into(), value: "500".into(), typ: "u16".into() },
            FieldValue { name: "ReferenceCount".into(), value: "2".into(), typ: "u32".into() },
            FieldValue { name: "AdministratorsLen".into(), value: "1".into(), typ: "u32".into() },
            FieldValue { name: "Administrators0".into(), value: pubkey_bs58(&admin_pk), typ: "pubkey".into() },
            FieldValue { name: "PaymentStatus".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "TokenAccount".into(), value: pubkey_bs58(&token_account), typ: "pubkey".into() },
            FieldValue { name: "MetroRouting".into(), value: "true".into(), typ: "bool".into() },
            FieldValue { name: "RouteLiveness".into(), value: "false".into(), typ: "bool".into() },
            FieldValue { name: "BillingDiscriminant".into(), value: "0".into(), typ: "u8".into() },
            FieldValue { name: "BillingRate".into(), value: "0".into(), typ: "u64".into() },
            FieldValue { name: "BillingLastDeductionDzEpoch".into(), value: "0".into(), typ: "u64".into() },
        ],
    };

    write_fixture(dir, "tenant", &data, &meta);
}

/// ResourceExtension uses a fixed binary layout with bitmap at offset 88,
/// so we manually construct the bytes rather than using borsh::to_vec.
const RESOURCE_EXTENSION_BITMAP_OFFSET: usize = 88;

fn generate_resource_extension_id(dir: &Path) {
    let owner = pubkey_from_byte(0xB0);
    let associated_with = pubkey_from_byte(0xB1);
    let range_start: u16 = 0;
    let range_end: u16 = 64;
    let first_free_index: u64 = 5; // Simulates 5 allocations made

    // Calculate bitmap size: (64 - 0) / 8 = 8 bytes, rounded up to multiple of 8 = 8 bytes
    let bitmap_size = IdAllocator::bitmap_required_size((range_start, range_end));
    let total_size = RESOURCE_EXTENSION_BITMAP_OFFSET + bitmap_size;
    let mut data = vec![0u8; total_size];

    // Manually serialize the header
    let mut offset = 0;

    // [0] account_type = 12 (ResourceExtension)
    data[offset] = 12;
    offset += 1;

    // [1-32] owner pubkey
    data[offset..offset + 32].copy_from_slice(&owner.to_bytes());
    offset += 32;

    // [33] bump_seed
    data[offset] = 242;
    offset += 1;

    // [34-65] associated_with pubkey
    data[offset..offset + 32].copy_from_slice(&associated_with.to_bytes());
    offset += 32;

    // Serialize the Allocator enum: discriminant + IdAllocator
    // discriminant = 1 (Id)
    data[offset] = 1;
    offset += 1;

    // IdAllocator: range (u16, u16) + first_free_index (u64)
    data[offset..offset + 2].copy_from_slice(&range_start.to_le_bytes());
    offset += 2;
    data[offset..offset + 2].copy_from_slice(&range_end.to_le_bytes());
    offset += 2;
    data[offset..offset + 8].copy_from_slice(&first_free_index.to_le_bytes());
    // offset += 8; // Not needed, padding follows

    // Bitmap at offset 88: set bits 0-4 as allocated (0x1F = 0b00011111)
    data[RESOURCE_EXTENSION_BITMAP_OFFSET] = 0x1F;

    let meta = FixtureMeta {
        name: "ResourceExtensionId".into(),
        account_type: 12,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "12".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "BumpSeed".into(), value: "242".into(), typ: "u8".into() },
            FieldValue { name: "AssociatedWith".into(), value: pubkey_bs58(&associated_with), typ: "pubkey".into() },
            FieldValue { name: "AllocatorType".into(), value: "1".into(), typ: "u8".into() },
            FieldValue { name: "RangeStart".into(), value: "0".into(), typ: "u16".into() },
            FieldValue { name: "RangeEnd".into(), value: "64".into(), typ: "u16".into() },
            FieldValue { name: "FirstFreeIndex".into(), value: "5".into(), typ: "u64".into() },
            FieldValue { name: "TotalCapacity".into(), value: "64".into(), typ: "u64".into() },
            FieldValue { name: "AllocatedCount".into(), value: "5".into(), typ: "u64".into() },
            FieldValue { name: "AvailableCount".into(), value: "59".into(), typ: "u64".into() },
        ],
    };

    write_fixture(dir, "resource_extension_id", &data, &meta);
}

fn generate_resource_extension_ip(dir: &Path) {
    let owner = pubkey_from_byte(0xC0);
    let associated_with = pubkey_from_byte(0xC1);
    let base_net: std::net::Ipv4Addr = "10.100.0.0".parse().unwrap();
    let prefix: u8 = 24; // /24 = 256 addresses
    let first_free_index: u64 = 4; // Simulates 4 allocations made

    // Calculate bitmap size for /24: 256 addresses / 8 = 32 bytes, rounded to multiple of 8 = 32 bytes
    let bitmap_size = IpAllocator::bitmap_required_size(prefix);
    let total_size = RESOURCE_EXTENSION_BITMAP_OFFSET + bitmap_size;
    let mut data = vec![0u8; total_size];

    // Manually serialize the header
    let mut offset = 0;

    // [0] account_type = 12 (ResourceExtension)
    data[offset] = 12;
    offset += 1;

    // [1-32] owner pubkey
    data[offset..offset + 32].copy_from_slice(&owner.to_bytes());
    offset += 32;

    // [33] bump_seed
    data[offset] = 241;
    offset += 1;

    // [34-65] associated_with pubkey
    data[offset..offset + 32].copy_from_slice(&associated_with.to_bytes());
    offset += 32;

    // Serialize the Allocator enum: discriminant + IpAllocator
    // discriminant = 0 (Ip)
    data[offset] = 0;
    offset += 1;

    // IpAllocator: base_net (4 bytes IP + 1 byte prefix) + first_free_index (u64)
    data[offset..offset + 4].copy_from_slice(&base_net.octets());
    offset += 4;
    data[offset] = prefix;
    offset += 1;
    data[offset..offset + 8].copy_from_slice(&first_free_index.to_le_bytes());
    // offset += 8; // Not needed, padding follows

    // Bitmap at offset 88: set bits 0-3 as allocated (0x0F = 0b00001111)
    data[RESOURCE_EXTENSION_BITMAP_OFFSET] = 0x0F;

    let meta = FixtureMeta {
        name: "ResourceExtensionIp".into(),
        account_type: 12,
        fields: vec![
            FieldValue { name: "AccountType".into(), value: "12".into(), typ: "u8".into() },
            FieldValue { name: "Owner".into(), value: pubkey_bs58(&owner), typ: "pubkey".into() },
            FieldValue { name: "BumpSeed".into(), value: "241".into(), typ: "u8".into() },
            FieldValue { name: "AssociatedWith".into(), value: pubkey_bs58(&associated_with), typ: "pubkey".into() },
            FieldValue { name: "AllocatorType".into(), value: "0".into(), typ: "u8".into() },
            FieldValue { name: "BaseNet".into(), value: "10.100.0.0/24".into(), typ: "networkv4".into() },
            FieldValue { name: "FirstFreeIndex".into(), value: "4".into(), typ: "u64".into() },
            FieldValue { name: "TotalCapacity".into(), value: "256".into(), typ: "u64".into() },
            FieldValue { name: "AllocatedCount".into(), value: "4".into(), typ: "u64".into() },
            FieldValue { name: "AvailableCount".into(), value: "252".into(), typ: "u64".into() },
        ],
    };

    write_fixture(dir, "resource_extension_ip", &data, &meta);
}
