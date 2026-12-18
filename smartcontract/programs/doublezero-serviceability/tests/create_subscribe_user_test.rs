//! Integration tests for CreateSubscribeUser instruction.
//!
//! Tests cover:
//! - Legacy path (dz_prefix_count=0): user created in Pending status with subscription
//! - Atomic path (dz_prefix_count>0): user created + allocated + activated with subscription
//! - Publisher and subscriber count correctness
//! - Backward compatibility (old args without dz_prefix_count)
//! - Invalid multicast group status rejection (graceful error, not panic)
//! - Foundation allowlist owner override (custom owner for user creation)

use doublezero_serviceability::{
    entrypoint::process_instruction,
    error::DoubleZeroError,
    instructions::DoubleZeroInstruction,
    pda::{
        get_accesspass_pda, get_contributor_pda, get_device_pda, get_exchange_pda,
        get_globalconfig_pda, get_globalstate_pda, get_location_pda, get_multicastgroup_pda,
        get_permission_pda, get_program_config_pda, get_resource_extension_pda, get_tenant_pda,
        get_user_old_pda, get_user_pda,
    },
    processors::{
        accesspass::set::SetAccessPassArgs,
        contributor::create::ContributorCreateArgs,
        device::{create::DeviceCreateArgs, update::DeviceUpdateArgs},
        exchange::create::ExchangeCreateArgs,
        location::create::LocationCreateArgs,
        multicastgroup::{
            allowlist::{
                publisher::add::AddMulticastGroupPubAllowlistArgs,
                subscriber::add::AddMulticastGroupSubAllowlistArgs,
            },
            create::MulticastGroupCreateArgs,
            subscribe::UpdateMulticastGroupRolesArgs,
            suspend::MulticastGroupSuspendArgs,
        },
        permission::create::PermissionCreateArgs,
        tenant::create::TenantCreateArgs,
        user::{
            check_access_pass::CheckUserAccessPassArgs, create_subscribe::UserCreateSubscribeArgs,
            delete::UserDeleteArgs,
        },
    },
    resource::ResourceType,
    state::{
        accesspass::AccessPassType,
        device::DeviceType,
        permission::permission_flags,
        user::{TunnelFlags, UserCYOA, UserStatus, UserType},
    },
};
use solana_program_test::*;
use solana_sdk::{instruction::AccountMeta, pubkey::Pubkey, signature::Signer};
use std::net::Ipv4Addr;

mod test_helpers;
use test_helpers::*;

// ============================================================================
// Test Fixture
// ============================================================================

struct CreateSubscribeFixture {
    banks_client: BanksClient,
    payer: solana_sdk::signature::Keypair,
    program_id: Pubkey,
    globalstate_pubkey: Pubkey,
    device_pubkey: Pubkey,
    accesspass_pubkey: Pubkey,
    mgroup_pubkey: Pubkey,
    user_ip: Ipv4Addr,
    // Resource extension PDAs
    user_tunnel_block: Pubkey,
    multicast_publisher_block: Pubkey,
    tunnel_ids: Pubkey,
    dz_prefix_block: Pubkey,
}

/// Setup a complete test environment for CreateSubscribeUser:
/// - GlobalState, GlobalConfig (with link-local user_tunnel_block)
/// - Location, Exchange, Contributor
/// - Activated Device (with resource extensions)
/// - Activated MulticastGroup
/// - AccessPass with mgroup in pub+sub allowlists
async fn setup_create_subscribe_fixture(client_ip: [u8; 4]) -> CreateSubscribeFixture {
    let program_id = Pubkey::new_unique();

    let mut program_test = ProgramTest::new(
        "doublezero_serviceability",
        program_id,
        processor!(process_instruction),
    );
    program_test.set_compute_max_units(1_000_000);
    let (mut banks_client, payer, recent_blockhash) = program_test.start().await;

    let (_program_config_pubkey, _) = get_program_config_pda(&program_id);
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let (globalconfig_pubkey, _) = get_globalconfig_pda(&program_id);
    let (_device_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DeviceTunnelBlock);
    let (user_tunnel_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (_multicastgroup_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock);
    let (_link_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::LinkIds);
    let (_segment_routing_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::SegmentRoutingIds);
    let (multicast_publisher_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);
    let (_vrf_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::VrfIds);
    let (_admin_group_bits_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::AdminGroupBits);

    // Init global state
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    // Set global config with link-local user_tunnel_block for onchain allocation
    // Create Location
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (location_pubkey, _) = get_location_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateLocation(LocationCreateArgs {
            code: "test".to_string(),
            name: "Test Location".to_string(),
            country: "us".to_string(),
            lat: 0.0,
            lng: 0.0,
            loc_id: 0,
        }),
        vec![
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Create Exchange
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (exchange_pubkey, _) = get_exchange_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateExchange(ExchangeCreateArgs {
            code: "test".to_string(),
            name: "Test Exchange".to_string(),
            lat: 0.0,
            lng: 0.0,
            reserved: 0,
        }),
        vec![
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(globalconfig_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Create Contributor
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (contributor_pubkey, _) = get_contributor_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateContributor(ContributorCreateArgs {
            code: "test".to_string(),
        }),
        vec![
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Create Device (atomic create+activate via onchain allocation)
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, gs.account_index + 1);
    let (tunnel_ids, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "test-dev".to_string(),
            device_type: DeviceType::Hybrid,
            public_ip: [100, 0, 0, 1].into(),
            dz_prefixes: "110.1.0.0/24".parse().unwrap(),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "mgmt".to_string(),
            desired_status: None,
            resource_count: 2,
            agent_ip: std::net::Ipv4Addr::UNSPECIFIED,
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(globalconfig_pubkey, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    // Update Device max_users
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            max_users: Some(128),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Create and activate multicast group
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (mgroup_pubkey, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "group1".to_string(),
            max_bandwidth: 1000,
            owner: payer.pubkey(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    // Create access pass
    let user_ip: Ipv4Addr = client_ip.into();
    let (accesspass_pubkey, _) = get_accesspass_pda(&program_id, &user_ip, &payer.pubkey());
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
            accesspass_type: AccessPassType::Prepaid,
            client_ip: user_ip,
            last_access_epoch: 9999,
            allow_multiple_ip: false,
            max_unicast_users: 1,
            max_public_multicast_users: 1,
            private_group_users: 0,
        }),
        vec![
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
        ],
        &payer,
    )
    .await;

    // Add mgroup to pub+sub allowlists
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::AddMulticastGroupPubAllowlist(AddMulticastGroupPubAllowlistArgs {
            client_ip: user_ip,
            user_payer: payer.pubkey(),
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
        ],
        &payer,
    )
    .await;

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::AddMulticastGroupSubAllowlist(AddMulticastGroupSubAllowlistArgs {
            client_ip: user_ip,
            user_payer: payer.pubkey(),
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
        ],
        &payer,
    )
    .await;

    CreateSubscribeFixture {
        banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
    }
}

// ============================================================================
// Legacy Path Tests (dz_prefix_count=0)
// ============================================================================

// ============================================================================
// Atomic Path Tests (dz_prefix_count > 0)
// ============================================================================

/// Atomic CreateSubscribeUser with publisher: user created + allocated + activated.
#[tokio::test]
async fn test_create_subscribe_user_atomic_publisher() {
    let client_ip = [100, 0, 0, 4];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
        ..
    } = f;

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);

    // Atomic CreateSubscribeUser with resource extensions
    // Account layout: [user, device, mgroup, accesspass, globalstate, user_tunnel_block, multicast_publisher_block, tunnel_ids, dz_prefix_0, payer, system]
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: true,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.publishers, vec![mgroup_pubkey]);
    assert!(user.subscribers.is_empty());
    assert_ne!(user.tunnel_id, 0, "tunnel_id should be allocated");
    assert_ne!(
        user.tunnel_net,
        doublezero_program_common::types::NetworkV4::default(),
        "tunnel_net should be allocated"
    );
    // Multicast publisher gets dz_ip from MulticastPublisherBlock
    assert_ne!(
        user.dz_ip,
        Ipv4Addr::from(client_ip),
        "Multicast publisher dz_ip should be allocated, not client_ip"
    );

    let mgroup = get_account_data(&mut banks_client, mgroup_pubkey)
        .await
        .expect("MulticastGroup should exist")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(mgroup.publisher_count, 1);
    assert_eq!(mgroup.subscriber_count, 0);
}

/// Atomic CreateSubscribeUser with subscriber only: dz_ip = client_ip (no publisher allocation).
#[tokio::test]
async fn test_create_subscribe_user_atomic_subscriber() {
    let client_ip = [100, 0, 0, 5];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
        ..
    } = f;

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert!(user.publishers.is_empty());
    assert_eq!(user.subscribers, vec![mgroup_pubkey]);
    assert_ne!(user.tunnel_id, 0, "tunnel_id should be allocated");
    // Multicast subscriber (no publishers) gets dz_ip = client_ip
    assert_eq!(
        user.dz_ip,
        Ipv4Addr::from(client_ip),
        "Subscriber-only multicast user should get dz_ip = client_ip"
    );

    let mgroup = get_account_data(&mut banks_client, mgroup_pubkey)
        .await
        .expect("MulticastGroup should exist")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(mgroup.publisher_count, 0);
    assert_eq!(mgroup.subscriber_count, 1);
}

// ============================================================================
// Error Path Tests
// ============================================================================

/// CreateSubscribeUser accepts only the per-IP user address.
#[tokio::test]
async fn test_create_subscribe_user_rejects_counter_pda() {
    let client_ip = [100, 0, 0, 47];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
    } = f;

    let args = UserCreateSubscribeArgs {
        user_type: UserType::Multicast,
        cyoa_type: UserCYOA::GREOverDIA,
        client_ip: user_ip,
        publisher: false,
        subscriber: true,
        tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
        dz_prefix_count: 1,
        owner: Pubkey::default(),
        ip_proof: None,
        extra_group_count: 0,
    };
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (old_user_pubkey, _) = get_user_old_pda(&program_id, gs.account_index + 1);
    let mut accounts = vec![
        AccountMeta::new(old_user_pubkey, false),
        AccountMeta::new(device_pubkey, false),
        AccountMeta::new(mgroup_pubkey, false),
        AccountMeta::new(accesspass_pubkey, false),
        AccountMeta::new(globalstate_pubkey, false),
        AccountMeta::new(user_tunnel_block, false),
        AccountMeta::new(multicast_publisher_block, false),
        AccountMeta::new(tunnel_ids, false),
        AccountMeta::new(dz_prefix_block, false),
    ];
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    let err = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(args.clone()),
        accounts.clone(),
        &payer,
    )
    .await
    .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::InvalidUserPubkey);
    assert!(account_is_closed(&mut banks_client, old_user_pubkey).await);

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    accounts[0] = AccountMeta::new(user_pubkey, false);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(args),
        accounts,
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.subscribers, vec![mgroup_pubkey]);
}

/// Multicast user creation succeeds when the access-pass has a tenant_allowlist.
///
/// Regression test: multicast connections are not tenant-scoped. A user with an access-pass
/// restricted to a specific tenant should still be able to create a multicast connection,
/// because CreateSubscribeUser never passes a tenant account.
#[tokio::test]
async fn test_create_subscribe_user_ignores_tenant_allowlist() {
    let client_ip = [100, 0, 0, 8];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
        ..
    } = f;

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    // Create a tenant
    let (vrf_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::VrfIds);
    let (tenant_pubkey, _) = get_tenant_pda(&program_id, "solana");
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateTenant(TenantCreateArgs {
            code: "solana".to_string(),
            administrator: payer.pubkey(),
            token_account: None,
            metro_routing: true,
            route_liveness: false,
        }),
        vec![
            AccountMeta::new(tenant_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(vrf_ids_pda, false),
        ],
        &payer,
    )
    .await;

    // Create access pass with the tenant in its allowlist
    let (accesspass_pubkey, _) = get_accesspass_pda(&program_id, &user_ip, &payer.pubkey());
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
            accesspass_type: AccessPassType::Prepaid,
            client_ip: user_ip,
            last_access_epoch: 9999,
            allow_multiple_ip: false,
            max_unicast_users: 1,
            max_public_multicast_users: 1,
            private_group_users: 0,
        }),
        vec![
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
            AccountMeta::new(Pubkey::default(), false), // no tenant to remove
            AccountMeta::new(tenant_pubkey, false),     // add tenant to allowlist
        ],
        &payer,
    )
    .await;

    // Add mgroup to allowlists
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::AddMulticastGroupPubAllowlist(AddMulticastGroupPubAllowlistArgs {
            client_ip: user_ip,
            user_payer: payer.pubkey(),
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
        ],
        &payer,
    )
    .await;

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::AddMulticastGroupSubAllowlist(AddMulticastGroupSubAllowlistArgs {
            client_ip: user_ip,
            user_payer: payer.pubkey(),
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
        ],
        &payer,
    )
    .await;

    // Multicast user creation should succeed even though access-pass has a tenant_allowlist
    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.subscribers, vec![mgroup_pubkey]);
}

/// Multicast user creation succeeds when the access-pass has last_access_epoch < current_epoch.
///
/// Regression test: multicast connections are not subject to epoch expiry — access is gated
/// by mgroup_*_allowlist on the access pass. Setting `last_access_epoch = 0` (effectively
/// expired) should not block `CreateSubscribeUser` for `UserType::Multicast`.
#[tokio::test]
async fn test_create_subscribe_user_ignores_expired_epoch() {
    let client_ip = [100, 0, 0, 9];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
        ..
    } = f;

    // Overwrite the access pass with last_access_epoch: 0 (expired)
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
            accesspass_type: AccessPassType::Prepaid,
            client_ip: user_ip,
            last_access_epoch: 0,
            allow_multiple_ip: false,
            max_unicast_users: 1,
            max_public_multicast_users: 1,
            private_group_users: 0,
        }),
        vec![
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
        ],
        &payer,
    )
    .await;

    // Multicast user creation should succeed even with last_access_epoch = 0
    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: true,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    // Multicast creation is not blocked by an expired access pass, and the user is
    // not transitioned to OutOfCredits by epoch expiry: multicast access is gated
    // by mgroup_*_allowlist, not by accesspass.last_access_epoch.
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.publishers, vec![mgroup_pubkey]);
    assert_eq!(user.user_type, UserType::Multicast);
}

/// CheckUserAccessPass keeps multicast users Activated when the access-pass is Expired.
///
/// Regression test: the periodic CheckUserAccessPass re-check must not transition multicast
/// users to OutOfCredits based on `last_access_epoch`, since multicast access is gated by
/// mgroup_*_allowlist, not by epoch.
#[tokio::test]
async fn test_check_access_pass_multicast_stays_activated() {
    let client_ip = [100, 0, 0, 10];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
    } = f;

    // Create a multicast publisher user — atomic create+allocate+activate.
    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: true,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    let user_activated = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(user_activated.status, UserStatus::Activated);

    // Expire the access pass (last_access_epoch = 0)
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
            accesspass_type: AccessPassType::Prepaid,
            client_ip: user_ip,
            last_access_epoch: 0,
            allow_multiple_ip: false,
            max_unicast_users: 1,
            max_public_multicast_users: 1,
            private_group_users: 0,
        }),
        vec![
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
        ],
        &payer,
    )
    .await;

    // Run CheckUserAccessPass — multicast user should NOT transition to OutOfCredits
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CheckUserAccessPass(CheckUserAccessPassArgs {}),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let user_after_check = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(
        user_after_check.status,
        UserStatus::Activated,
        "Multicast user must stay Activated when access-pass is Expired"
    );
}

// ============================================================================
// Regression Tests: tunnel_flags (CreatedAsPublisher) and counter lifecycle
// ============================================================================

// ============================================================================
// Owner Override Tests
// ============================================================================

/// Foundation allowlist member can create a user with a custom owner.
/// The access pass must belong to the custom owner, not the payer.
#[tokio::test]
async fn test_create_subscribe_user_foundation_owner_override() {
    let client_ip = [100, 0, 0, 30];
    let program_id = Pubkey::new_unique();

    let mut program_test = ProgramTest::new(
        "doublezero_serviceability",
        program_id,
        processor!(process_instruction),
    );
    program_test.set_compute_max_units(1_000_000);
    let (mut banks_client, payer, recent_blockhash) = program_test.start().await;

    let (_program_config_pubkey, _) = get_program_config_pda(&program_id);
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let (globalconfig_pubkey, _) = get_globalconfig_pda(&program_id);
    let (_device_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DeviceTunnelBlock);
    let (user_tunnel_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (_multicastgroup_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock);
    let (_link_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::LinkIds);
    let (_segment_routing_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::SegmentRoutingIds);
    let (multicast_publisher_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);
    let (_vrf_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::VrfIds);
    let (_admin_group_bits_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::AdminGroupBits);

    // Init global state (payer is automatically in foundation_allowlist)
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    // Set global config
    // Create Location, Exchange, Contributor
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (location_pubkey, _) = get_location_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateLocation(LocationCreateArgs {
            code: "test".to_string(),
            name: "Test Location".to_string(),
            country: "us".to_string(),
            lat: 0.0,
            lng: 0.0,
            loc_id: 0,
        }),
        vec![
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (exchange_pubkey, _) = get_exchange_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateExchange(ExchangeCreateArgs {
            code: "test".to_string(),
            name: "Test Exchange".to_string(),
            lat: 0.0,
            lng: 0.0,
            reserved: 0,
        }),
        vec![
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(globalconfig_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (contributor_pubkey, _) = get_contributor_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateContributor(ContributorCreateArgs {
            code: "test".to_string(),
        }),
        vec![
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Create and activate Device (atomic via onchain allocation)
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, gs.account_index + 1);
    let (tunnel_ids, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "test-dev".to_string(),
            device_type: DeviceType::Hybrid,
            public_ip: [100, 0, 0, 1].into(),
            dz_prefixes: "110.1.0.0/24".parse().unwrap(),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "mgmt".to_string(),
            desired_status: None,
            resource_count: 2,
            agent_ip: std::net::Ipv4Addr::UNSPECIFIED,
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(globalconfig_pubkey, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            max_users: Some(128),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Create and activate multicast group
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (mgroup_pubkey, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "group1".to_string(),
            max_bandwidth: 1000,
            owner: payer.pubkey(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    // The custom owner — a different pubkey from the payer
    let custom_owner = Pubkey::new_unique();
    let user_ip: Ipv4Addr = client_ip.into();

    // Create access pass for the CUSTOM OWNER (not the payer)
    let (accesspass_pubkey, _) = get_accesspass_pda(&program_id, &user_ip, &custom_owner);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
            accesspass_type: AccessPassType::Prepaid,
            client_ip: user_ip,
            last_access_epoch: 9999,
            allow_multiple_ip: false,
            max_unicast_users: 1,
            max_public_multicast_users: 1,
            private_group_users: 0,
        }),
        vec![
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(custom_owner, false),
        ],
        &payer,
    )
    .await;

    // Add mgroup to pub allowlist for custom owner's access pass
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::AddMulticastGroupPubAllowlist(AddMulticastGroupPubAllowlistArgs {
            client_ip: user_ip,
            user_payer: custom_owner,
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(custom_owner, false),
        ],
        &payer,
    )
    .await;

    // Foundation payer creates user with custom owner
    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: true,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: custom_owner,
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    // Verify user was created with custom_owner as owner
    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(
        user.owner, custom_owner,
        "User owner should be the custom owner, not the payer"
    );
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.publishers, vec![mgroup_pubkey]);
}

/// Sentinel can create a user with a custom owner.
#[tokio::test]
async fn test_create_subscribe_user_sentinel_owner_override() {
    let client_ip = [100, 0, 0, 32];
    let program_id = Pubkey::new_unique();

    // Create a sentinel keypair (not in foundation_allowlist)
    let sentinel = solana_sdk::signature::Keypair::new();

    let mut program_test = ProgramTest::new(
        "doublezero_serviceability",
        program_id,
        processor!(process_instruction),
    );
    program_test.set_compute_max_units(1_000_000);

    // Fund the sentinel
    program_test.add_account(
        sentinel.pubkey(),
        solana_sdk::account::Account {
            lamports: 10_000_000_000,
            data: vec![],
            owner: solana_sdk_ids::system_program::id(),
            executable: false,
            rent_epoch: 0,
        },
    );

    let (mut banks_client, payer, recent_blockhash) = program_test.start().await;

    let (_program_config_pubkey, _) = get_program_config_pda(&program_id);
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let (globalconfig_pubkey, _) = get_globalconfig_pda(&program_id);
    let (_device_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DeviceTunnelBlock);
    let (user_tunnel_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (_multicastgroup_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock);
    let (_link_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::LinkIds);
    let (_segment_routing_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::SegmentRoutingIds);
    let (multicast_publisher_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);
    let (_vrf_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::VrfIds);
    let (_admin_group_bits_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::AdminGroupBits);

    // Init global state
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    // Set sentinel_authority_pk to our second keypair

    // Set sentinel_authority_pk to our second keypair
    use doublezero_serviceability::processors::globalstate::setauthority::SetAuthorityArgs;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetAuthority(SetAuthorityArgs {
            activator_authority_pk: None,
            sentinel_authority_pk: Some(sentinel.pubkey()),
            health_oracle_pk: None,
            feed_authority_pk: None,
            ip_verifier_authority_pk: None,
        }),
        vec![AccountMeta::new(globalstate_pubkey, false)],
        &payer,
    )
    .await;

    // Set global config
    // Create Location, Exchange, Contributor
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (location_pubkey, _) = get_location_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateLocation(LocationCreateArgs {
            code: "test".to_string(),
            name: "Test Location".to_string(),
            country: "us".to_string(),
            lat: 0.0,
            lng: 0.0,
            loc_id: 0,
        }),
        vec![
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (exchange_pubkey, _) = get_exchange_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateExchange(ExchangeCreateArgs {
            code: "test".to_string(),
            name: "Test Exchange".to_string(),
            lat: 0.0,
            lng: 0.0,
            reserved: 0,
        }),
        vec![
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(globalconfig_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (contributor_pubkey, _) = get_contributor_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateContributor(ContributorCreateArgs {
            code: "test".to_string(),
        }),
        vec![
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Create and activate Device (atomic via onchain allocation)
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, gs.account_index + 1);
    let (tunnel_ids, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "test-dev".to_string(),
            device_type: DeviceType::Hybrid,
            public_ip: [100, 0, 0, 1].into(),
            dz_prefixes: "110.1.0.0/24".parse().unwrap(),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "mgmt".to_string(),
            desired_status: None,
            resource_count: 2,
            agent_ip: std::net::Ipv4Addr::UNSPECIFIED,
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(globalconfig_pubkey, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            max_users: Some(128),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Create and activate multicast group
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (mgroup_pubkey, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "group1".to_string(),
            max_bandwidth: 1000,
            owner: payer.pubkey(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    // Create access pass for the custom owner
    let custom_owner = Pubkey::new_unique();
    let user_ip: Ipv4Addr = client_ip.into();
    let (accesspass_pubkey, _) = get_accesspass_pda(&program_id, &user_ip, &custom_owner);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
            accesspass_type: AccessPassType::Prepaid,
            client_ip: user_ip,
            last_access_epoch: 9999,
            allow_multiple_ip: false,
            max_unicast_users: 1,
            max_public_multicast_users: 1,
            private_group_users: 0,
        }),
        vec![
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(custom_owner, false),
        ],
        &payer,
    )
    .await;

    // Add mgroup to pub allowlist for custom owner's access pass
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::AddMulticastGroupPubAllowlist(AddMulticastGroupPubAllowlistArgs {
            client_ip: user_ip,
            user_payer: custom_owner,
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(custom_owner, false),
        ],
        &payer,
    )
    .await;

    // Sentinel creates user with custom owner
    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: true,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: custom_owner,
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &sentinel,
    )
    .await;

    // Verify user was created with custom_owner as owner
    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(
        user.owner, custom_owner,
        "User owner should be the custom owner, not the sentinel"
    );
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.publishers, vec![mgroup_pubkey]);
}

/// A USER_ADMIN Permission holder who is neither a foundation member nor the sentinel CAN set a
/// custom owner (owner != payer), by appending its Permission PDA as the trailing account. This is
/// the path the oracle uses to provision validator-owned subscribe-users (owner = validator) once
/// it operates on its Permission account instead of foundation membership. The Permission path has
/// no owns-it restriction, so the cross-owner create succeeds.
#[tokio::test]
async fn test_create_subscribe_user_user_admin_owner_override() {
    let client_ip = [100, 0, 0, 33];
    let program_id = Pubkey::new_unique();

    // user_admin is neither in the foundation allowlist nor the sentinel.
    let user_admin = solana_sdk::signature::Keypair::new();

    let mut program_test = ProgramTest::new(
        "doublezero_serviceability",
        program_id,
        processor!(process_instruction),
    );
    program_test.set_compute_max_units(1_000_000);

    program_test.add_account(
        user_admin.pubkey(),
        solana_sdk::account::Account {
            lamports: 10_000_000_000,
            data: vec![],
            owner: solana_system_interface::program::ID,
            executable: false,
            rent_epoch: 0,
        },
    );

    let (mut banks_client, payer, recent_blockhash) = program_test.start().await;

    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let (globalconfig_pubkey, _) = get_globalconfig_pda(&program_id);
    let (user_tunnel_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (multicast_publisher_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);

    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    // Grant USER_ADMIN to user_admin (foundation payer creates the Permission).
    let (permission_pda, _) = get_permission_pda(&program_id, &user_admin.pubkey());
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreatePermission(PermissionCreateArgs {
            user_payer: user_admin.pubkey(),
            permissions: permission_flags::USER_ADMIN,
        }),
        vec![
            AccountMeta::new(permission_pda, false),
            AccountMeta::new_readonly(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Location, Exchange, Contributor.
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (location_pubkey, _) = get_location_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateLocation(LocationCreateArgs {
            code: "test".to_string(),
            name: "Test Location".to_string(),
            country: "us".to_string(),
            lat: 0.0,
            lng: 0.0,
            loc_id: 0,
        }),
        vec![
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (exchange_pubkey, _) = get_exchange_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateExchange(ExchangeCreateArgs {
            code: "test".to_string(),
            name: "Test Exchange".to_string(),
            lat: 0.0,
            lng: 0.0,
            reserved: 0,
        }),
        vec![
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(globalconfig_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (contributor_pubkey, _) = get_contributor_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateContributor(ContributorCreateArgs {
            code: "test".to_string(),
        }),
        vec![
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Device (atomic create+activate via onchain allocation).
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, gs.account_index + 1);
    let (tunnel_ids, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "test-dev".to_string(),
            device_type: DeviceType::Hybrid,
            public_ip: [100, 0, 0, 1].into(),
            dz_prefixes: "110.1.0.0/24".parse().unwrap(),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "mgmt".to_string(),
            desired_status: None,
            resource_count: 2,
            agent_ip: std::net::Ipv4Addr::UNSPECIFIED,
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(globalconfig_pubkey, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            max_users: Some(128),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Multicast group.
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (mgroup_pubkey, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "group1".to_string(),
            max_bandwidth: 1000,
            owner: payer.pubkey(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    // Access pass + subscriber allowlist for the custom owner (the validator).
    let custom_owner = Pubkey::new_unique();
    let user_ip: Ipv4Addr = client_ip.into();
    let (accesspass_pubkey, _) = get_accesspass_pda(&program_id, &user_ip, &custom_owner);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
            accesspass_type: AccessPassType::Prepaid,
            client_ip: user_ip,
            last_access_epoch: 9999,
            allow_multiple_ip: false,
            max_unicast_users: 1,
            max_public_multicast_users: 1,
            private_group_users: 0,
        }),
        vec![
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(custom_owner, false),
        ],
        &payer,
    )
    .await;

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::AddMulticastGroupSubAllowlist(AddMulticastGroupSubAllowlistArgs {
            client_ip: user_ip,
            user_payer: custom_owner,
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(custom_owner, false),
        ],
        &payer,
    )
    .await;

    // user_admin (USER_ADMIN Permission, not foundation, not sentinel) creates the user with a
    // custom owner, appending its Permission PDA as the trailing account.
    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: custom_owner,
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &user_admin,
        &[AccountMeta::new_readonly(permission_pda, false)],
    )
    .await;

    // Verify the user was created with the custom owner, not the USER_ADMIN payer.
    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(
        user.owner, custom_owner,
        "User owner should be the custom owner, not the USER_ADMIN payer"
    );
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.subscribers, vec![mgroup_pubkey]);
}

/// Non-foundation member cannot set a custom owner — should fail with NotAllowed.
/// Uses a second keypair (not in foundation_allowlist) as the transaction payer.
#[tokio::test]
async fn test_create_subscribe_user_non_foundation_owner_override_rejected() {
    let client_ip = [100, 0, 0, 31];
    let program_id = Pubkey::new_unique();

    // Create a second keypair that will NOT be in the foundation allowlist
    let non_foundation_payer = solana_sdk::signature::Keypair::new();

    let mut program_test = ProgramTest::new(
        "doublezero_serviceability",
        program_id,
        processor!(process_instruction),
    );
    program_test.set_compute_max_units(1_000_000);

    // Fund the non-foundation payer so it can sign transactions
    program_test.add_account(
        non_foundation_payer.pubkey(),
        solana_sdk::account::Account {
            lamports: 10_000_000_000,
            data: vec![],
            owner: solana_sdk_ids::system_program::id(),
            executable: false,
            rent_epoch: 0,
        },
    );

    let (mut banks_client, payer, recent_blockhash) = program_test.start().await;

    let (_program_config_pubkey, _) = get_program_config_pda(&program_id);
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let (globalconfig_pubkey, _) = get_globalconfig_pda(&program_id);
    let (_device_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DeviceTunnelBlock);
    let (_user_tunnel_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (_multicastgroup_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock);
    let (_link_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::LinkIds);
    let (_segment_routing_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::SegmentRoutingIds);
    let (_multicast_publisher_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);
    let (_vrf_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::VrfIds);
    let (_admin_group_bits_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::AdminGroupBits);

    // Init global state with foundation payer
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    // Set global config
    // Create Location, Exchange, Contributor (with foundation payer)
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (location_pubkey, _) = get_location_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateLocation(LocationCreateArgs {
            code: "test".to_string(),
            name: "Test Location".to_string(),
            country: "us".to_string(),
            lat: 0.0,
            lng: 0.0,
            loc_id: 0,
        }),
        vec![
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (exchange_pubkey, _) = get_exchange_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateExchange(ExchangeCreateArgs {
            code: "test".to_string(),
            name: "Test Exchange".to_string(),
            lat: 0.0,
            lng: 0.0,
            reserved: 0,
        }),
        vec![
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(globalconfig_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (contributor_pubkey, _) = get_contributor_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateContributor(ContributorCreateArgs {
            code: "test".to_string(),
        }),
        vec![
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Create and activate Device (atomic via onchain allocation)
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, gs.account_index + 1);
    let (tunnel_ids, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "test-dev".to_string(),
            device_type: DeviceType::Hybrid,
            public_ip: [100, 0, 0, 1].into(),
            dz_prefixes: "110.1.0.0/24".parse().unwrap(),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "mgmt".to_string(),
            desired_status: None,
            resource_count: 2,
            agent_ip: std::net::Ipv4Addr::UNSPECIFIED,
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(globalconfig_pubkey, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            max_users: Some(128),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Create and activate multicast group
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (mgroup_pubkey, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "group1".to_string(),
            max_bandwidth: 1000,
            owner: payer.pubkey(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    // Create access pass for the non-foundation payer (so accesspass validation passes)
    let user_ip: Ipv4Addr = client_ip.into();
    let (accesspass_pubkey, _) =
        get_accesspass_pda(&program_id, &user_ip, &non_foundation_payer.pubkey());
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
            accesspass_type: AccessPassType::Prepaid,
            client_ip: user_ip,
            last_access_epoch: 9999,
            allow_multiple_ip: false,
            max_unicast_users: 1,
            max_public_multicast_users: 1,
            private_group_users: 0,
        }),
        vec![
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(non_foundation_payer.pubkey(), false),
        ],
        &payer,
    )
    .await;

    // Add mgroup to pub allowlist
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::AddMulticastGroupPubAllowlist(AddMulticastGroupPubAllowlistArgs {
            client_ip: user_ip,
            user_payer: non_foundation_payer.pubkey(),
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(non_foundation_payer.pubkey(), false),
        ],
        &payer,
    )
    .await;

    // Non-foundation payer tries to create user with custom owner — should fail
    let custom_owner = Pubkey::new_unique();
    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    let result = execute_transaction_expect_failure(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: true,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 0,
            owner: custom_owner,
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &non_foundation_payer,
    )
    .await;

    assert!(
        result.is_err(),
        "Non-foundation member should not be able to set custom owner"
    );
}

// ============================================================================
// Unsubscribe Pending User (regression for oracle withdrawal deadlock)
// ============================================================================

/// A multicast publisher created via CreateSubscribeUser can be unsubscribed
/// (publisher: false, subscriber: false) so the oracle can clean up the user.
#[tokio::test]
async fn test_unsubscribe_pending_user_created_via_create_subscribe() {
    let client_ip = [100, 0, 0, 99];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
    } = f;

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: true,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.publishers, vec![mgroup_pubkey]);

    // Unsubscribe — the oracle uses this path during withdrawal cleanup.
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: user_ip,
            publisher: false,
            subscriber: false,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(get_globalstate_pda(&program_id).0, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await
    .expect("Unsubscribe should succeed");

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert!(user.publishers.is_empty(), "Publisher should be removed");

    let mgroup = get_account_data(&mut banks_client, mgroup_pubkey)
        .await
        .expect("MulticastGroup should exist")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(mgroup.publisher_count, 0);
}

/// CreateSubscribeUser (which only takes one mgroup) can be followed by
/// additional UpdateMulticastGroupRoles calls to add roles or subscribe to
/// further groups. This mirrors the shred oracle flow.
#[tokio::test]
async fn test_subscribe_pending_user_succeeds() {
    let client_ip = [100, 0, 0, 98];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
    } = f;

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: true,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.publishers, vec![mgroup_pubkey]);

    // Subscribe the Pending user as subscriber to the same group.
    // Note: publisher must remain true to keep the existing subscription
    // (false means "unsubscribe from publisher").
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: user_ip,
            publisher: true,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(get_globalstate_pda(&program_id).0, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await
    .expect("Subscribe should succeed");

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.publishers, vec![mgroup_pubkey]);
    assert_eq!(user.subscribers, vec![mgroup_pubkey]);
}

/// CreateSubscribeUser fails when the multicast group is not Activated.
/// Regression: subscribe must reject any non-Activated mgroup status — here
/// we exercise Suspended (Activated -> Suspended via SuspendMulticastGroup).
#[tokio::test]
async fn test_create_subscribe_user_inactive_mgroup_fails() {
    let client_ip = [100, 0, 0, 97];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
    } = f;

    // Suspend the mgroup so it is no longer Activated.
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SuspendMulticastGroup(MulticastGroupSuspendArgs {}),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Attempt CreateSubscribeUser against the Suspended mgroup — must fail gracefully.
    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    let result = execute_transaction_expect_failure(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    assert!(
        result.is_err(),
        "CreateSubscribeUser must fail when mgroup is not Activated"
    );
}

/// A multicast user with neither role is refused on a public group. With no role and no feed, the
/// program would otherwise create a user that holds a device slot and a pass slot for no group.
#[tokio::test]
async fn test_create_subscribe_user_no_role_and_no_feed_is_refused() {
    let client_ip = [100, 0, 0, 98];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
    } = f;

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    let result = execute_transaction_expect_failure(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: false,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    match result {
        Err(BanksClientError::TransactionError(
            solana_sdk::transaction::TransactionError::InstructionError(
                0,
                solana_sdk::instruction::InstructionError::Custom(65), // InvalidArgument
            ),
        )) => {}
        _ => panic!(
            "Expected InvalidArgument error (Custom(65)), got {:?}",
            result
        ),
    }

    assert!(
        get_account_data(&mut banks_client, user_pubkey)
            .await
            .is_none(),
        "no user must be created"
    );
}

/// CreatedAsPublisher tunnel_flags bit must persist across a publisher disconnect
/// (unsubscribe with publisher=false, subscriber=false). This is the durable
/// "user was created as a publisher" marker that delete uses to decrement the
/// correct device counter.
#[tokio::test]
async fn test_publisher_multicast_publisher_persists_through_disconnect() {
    let client_ip = [100, 0, 0, 90];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
    } = f;

    // Atomic CreateSubscribeUser(publisher=true) — sets CreatedAsPublisher.
    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: true,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    let user_created = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(user_created.status, UserStatus::Activated);
    assert_eq!(user_created.publishers, vec![mgroup_pubkey]);
    assert!(
        TunnelFlags::is_set(user_created.tunnel_flags, TunnelFlags::CreatedAsPublisher),
        "CreatedAsPublisher must be set after CreateSubscribeUser(publisher=true)"
    );

    let device_created = get_account_data(&mut banks_client, device_pubkey)
        .await
        .expect("Device should exist")
        .get_device()
        .unwrap();
    assert_eq!(device_created.multicast_publishers_count, 1);
    assert_eq!(device_created.multicast_subscribers_count, 0);

    // Disconnect: unsubscribe as publisher (and subscriber). The CreatedAsPublisher
    // flag must remain set — UpdateMulticastGroupRoles does not touch tunnel_flags.
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: user_ip,
            publisher: false,
            subscriber: false,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicast_publisher_block, false),
        ],
        &payer,
    )
    .await;

    let user_after = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert!(user_after.publishers.is_empty());
    assert!(
        TunnelFlags::is_set(user_after.tunnel_flags, TunnelFlags::CreatedAsPublisher),
        "CreatedAsPublisher must STAY set after a publisher unsubscribes — the flag is the \
         durable record of which device counter to decrement at delete time"
    );
}

/// Atomic DeleteUser of a user that was *created* as a publisher (even if their
/// publishers list is currently empty) must decrement `multicast_publishers_count`,
/// not `multicast_subscribers_count`. The decision is driven by the
/// `CreatedAsPublisher` tunnel_flags bit, not the live publishers list.
#[tokio::test]
async fn test_publisher_disconnect_delete_decrements_publishers_count() {
    let client_ip = [100, 0, 0, 91];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
    } = f;

    // Create publisher.
    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: true,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    // Disconnect — drains the publishers list but keeps the CreatedAsPublisher flag.
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: user_ip,
            publisher: false,
            subscriber: false,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicast_publisher_block, false),
        ],
        &payer,
    )
    .await;

    let user_before_delete = get_account_data(&mut banks_client, user_pubkey)
        .await
        .unwrap()
        .get_user()
        .unwrap();
    assert!(user_before_delete.publishers.is_empty());

    // Atomic DeleteUser. Delete must consult CreatedAsPublisher to pick the right
    // counter — publishers_count down by 1, subscribers_count unchanged.
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::DeletePrepaidUser(UserDeleteArgs {
            dz_prefix_count: 1,
            multicast_publisher_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
            AccountMeta::new(user_before_delete.owner, false),
        ],
        &payer,
    )
    .await;

    let device_after = get_account_data(&mut banks_client, device_pubkey)
        .await
        .unwrap()
        .get_device()
        .unwrap();
    assert_eq!(
        device_after.multicast_publishers_count, 0,
        "publishers_count must drop to 0 (CreatedAsPublisher routes the decrement here)"
    );
    assert_eq!(
        device_after.multicast_subscribers_count, 0,
        "subscribers_count must NOT change — user was created as publisher"
    );
}

// ============================================================================
// Batch (extra_group_count) tests
// ============================================================================

/// Create a second activated multicast group; optionally add it to the pass's
/// pub+sub allowlists.
async fn create_second_group(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    payer: &solana_sdk::signature::Keypair,
    globalstate_pubkey: Pubkey,
    accesspass_pubkey: Pubkey,
    user_ip: Ipv4Addr,
    allowlist: bool,
) -> Pubkey {
    let gs = get_globalstate(banks_client, globalstate_pubkey).await;
    let (mgroup2_pubkey, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "group2".to_string(),
            max_bandwidth: 1000,
            owner: payer.pubkey(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(mgroup2_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        payer,
    )
    .await;

    if allowlist {
        let recent_blockhash = wait_for_new_blockhash(banks_client).await;
        execute_transaction(
            banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::AddMulticastGroupPubAllowlist(
                AddMulticastGroupPubAllowlistArgs {
                    client_ip: user_ip,
                    user_payer: payer.pubkey(),
                },
            ),
            vec![
                AccountMeta::new(mgroup2_pubkey, false),
                AccountMeta::new(accesspass_pubkey, false),
                AccountMeta::new(globalstate_pubkey, false),
                AccountMeta::new(payer.pubkey(), false),
            ],
            payer,
        )
        .await;
        execute_transaction(
            banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::AddMulticastGroupSubAllowlist(
                AddMulticastGroupSubAllowlistArgs {
                    client_ip: user_ip,
                    user_payer: payer.pubkey(),
                },
            ),
            vec![
                AccountMeta::new(mgroup2_pubkey, false),
                AccountMeta::new(accesspass_pubkey, false),
                AccountMeta::new(globalstate_pubkey, false),
                AccountMeta::new(payer.pubkey(), false),
            ],
            payer,
        )
        .await;
    }

    mgroup2_pubkey
}

/// CreateSubscribeUser with an extra group: the user is created Activated with both
/// subscriptions, per-group counters are right, and resources are allocated once.
#[tokio::test]
async fn test_create_subscribe_user_batch_two_groups() {
    let client_ip = [100, 0, 0, 41];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
        ..
    } = f;

    let mgroup2_pubkey = create_second_group(
        &mut banks_client,
        program_id,
        &payer,
        globalstate_pubkey,
        accesspass_pubkey,
        user_ip,
        true,
    )
    .await;

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    // Extra group after the dz_prefix blocks, before the trailing [payer, system].
    try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 1,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
            AccountMeta::new(mgroup2_pubkey, false),
        ],
        &payer,
    )
    .await
    .expect("batch create-subscribe should succeed");

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.subscribers, vec![mgroup_pubkey, mgroup2_pubkey]);
    assert!(user.publishers.is_empty());
    assert_ne!(user.tunnel_id, 0, "tunnel resources allocated once");

    for mgroup_pk in [mgroup_pubkey, mgroup2_pubkey] {
        let mgroup = get_account_data(&mut banks_client, mgroup_pk)
            .await
            .expect("MulticastGroup should exist")
            .get_multicastgroup()
            .unwrap();
        assert_eq!(mgroup.subscriber_count, 1);
        assert_eq!(mgroup.publisher_count, 0);
    }
}

/// A bad extra group (off the allowlist) aborts the whole create: no user account,
/// no counter movement on the good group.
#[tokio::test]
async fn test_create_subscribe_user_batch_atomic_bad_extra_group() {
    let client_ip = [100, 0, 0, 42];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
        ..
    } = f;

    // Second group NOT in the pass's allowlists.
    let mgroup2_pubkey = create_second_group(
        &mut banks_client,
        program_id,
        &payer,
        globalstate_pubkey,
        accesspass_pubkey,
        user_ip,
        false,
    )
    .await;

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 1,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
            AccountMeta::new(mgroup2_pubkey, false),
        ],
        &payer,
    )
    .await;
    match result {
        Err(BanksClientError::TransactionError(
            solana_sdk::transaction::TransactionError::InstructionError(
                0,
                solana_sdk::instruction::InstructionError::Custom(8), // NotAllowed
            ),
        )) => {}
        _ => panic!("Expected NotAllowed error (Custom(8)), got {:?}", result),
    }

    // Nothing survives: no user account, primary group's counter untouched.
    assert!(
        get_account_data(&mut banks_client, user_pubkey)
            .await
            .is_none(),
        "user account must not be created on a failed batch"
    );
    let mgroup = get_account_data(&mut banks_client, mgroup_pubkey)
        .await
        .expect("MulticastGroup should exist")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(mgroup.subscriber_count, 0);
}

/// An `extra_group_count` larger than the supplied accounts is rejected with
/// InvalidArgument instead of misparsing the trailing region.
#[tokio::test]
async fn test_create_subscribe_user_batch_count_exceeding_accounts_rejected() {
    let client_ip = [100, 0, 0, 43];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
        ..
    } = f;

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 3, // no extra accounts supplied
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;

    match result {
        Err(BanksClientError::TransactionError(
            solana_sdk::transaction::TransactionError::InstructionError(
                0,
                solana_sdk::instruction::InstructionError::Custom(65), // InvalidArgument
            ),
        )) => {}
        _ => panic!(
            "Expected InvalidArgument error (Custom(65)), got {:?}",
            result
        ),
    }
}

/// The pre-batch encoding (no extra_group_count byte) still decodes and executes as
/// a single-group create-subscribe — wire compatibility for old clients.
#[tokio::test]
async fn test_create_subscribe_user_batch_old_encoding_single_group() {
    let client_ip = [100, 0, 0, 44];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
        ..
    } = f;

    // Serialize the new args and strip the trailing extra_group_count byte to get
    // the exact bytes a pre-batching (post-RFC-27) client emits: the payload ends
    // at the ip_proof None tag.
    let mut data = borsh::to_vec(&DoubleZeroInstruction::CreateSubscribeUser(
        UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        },
    ))
    .unwrap();
    assert_eq!(data.pop(), Some(0), "last byte must be extra_group_count");

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let accounts = vec![
        AccountMeta::new(user_pubkey, false),
        AccountMeta::new(device_pubkey, false),
        AccountMeta::new(mgroup_pubkey, false),
        AccountMeta::new(accesspass_pubkey, false),
        AccountMeta::new(globalstate_pubkey, false),
        AccountMeta::new(user_tunnel_block, false),
        AccountMeta::new(multicast_publisher_block, false),
        AccountMeta::new(tunnel_ids, false),
        AccountMeta::new(dz_prefix_block, false),
        AccountMeta::new(payer.pubkey(), true),
        AccountMeta::new(solana_system_interface::program::ID, false),
    ];
    let instruction =
        solana_sdk::instruction::Instruction::new_with_bytes(program_id, &data, accounts);
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    let mut tx =
        solana_sdk::transaction::Transaction::new_with_payer(&[instruction], Some(&payer.pubkey()));
    tx.try_sign(&[&payer], recent_blockhash).unwrap();
    banks_client
        .process_transaction(tx)
        .await
        .expect("old encoding should execute single-group");

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("User should exist")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.subscribers, vec![mgroup_pubkey]);
}

/// A duplicate group in a batch (primary repeated as an extra) is rejected with
/// InvalidArgument and no user is created.
#[tokio::test]
async fn test_create_subscribe_user_batch_duplicate_group_rejected() {
    let client_ip = [100, 0, 0, 45];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
        ..
    } = f;

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 1,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
            AccountMeta::new(mgroup_pubkey, false), // primary again as the extra
        ],
        &payer,
    )
    .await;

    match result {
        Err(BanksClientError::TransactionError(
            solana_sdk::transaction::TransactionError::InstructionError(
                0,
                solana_sdk::instruction::InstructionError::Custom(65), // InvalidArgument
            ),
        )) => {}
        _ => panic!(
            "Expected InvalidArgument error (Custom(65)), got {:?}",
            result
        ),
    }

    assert!(
        get_account_data(&mut banks_client, user_pubkey)
            .await
            .is_none(),
        "user account must not be created on a rejected batch"
    );
    let mgroup = get_account_data(&mut banks_client, mgroup_pubkey)
        .await
        .expect("MulticastGroup should exist")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(mgroup.subscriber_count, 0);
}

/// Two identical extra groups (extra-vs-extra duplicate) are rejected with
/// InvalidArgument, exercising the pairwise branch of the duplicate scan.
#[tokio::test]
async fn test_create_subscribe_user_batch_duplicate_extra_rejected() {
    let client_ip = [100, 0, 0, 46];
    let f = setup_create_subscribe_fixture(client_ip).await;
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
        ..
    } = f;

    let mgroup2_pubkey = create_second_group(
        &mut banks_client,
        program_id,
        &payer,
        globalstate_pubkey,
        accesspass_pubkey,
        user_ip,
        true,
    )
    .await;

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 2,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
            AccountMeta::new(mgroup2_pubkey, false),
            AccountMeta::new(mgroup2_pubkey, false), // same extra twice
        ],
        &payer,
    )
    .await;

    match result {
        Err(BanksClientError::TransactionError(
            solana_sdk::transaction::TransactionError::InstructionError(
                0,
                solana_sdk::instruction::InstructionError::Custom(65), // InvalidArgument
            ),
        )) => {}
        _ => panic!(
            "Expected InvalidArgument error (Custom(65)), got {:?}",
            result
        ),
    }
    assert!(
        get_account_data(&mut banks_client, user_pubkey)
            .await
            .is_none(),
        "user account must not be created on a rejected batch"
    );
}

/// CreateSubscribeUser refuses a transit device, and the payer's QA and foundation allowlist
/// membership does not bypass it.
#[tokio::test]
async fn test_create_subscribe_user_refuses_transit_device() {
    let CreateSubscribeFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
    } = setup_create_subscribe_fixture([100, 0, 0, 9]).await;

    let globalstate = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    assert!(globalstate.qa_allowlist.contains(&payer.pubkey()));
    assert!(globalstate.foundation_allowlist.contains(&payer.pubkey()));

    let device = get_device(&mut banks_client, device_pubkey)
        .await
        .expect("Device not found");
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            device_type: Some(DeviceType::Transit),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(device.contributor_pk, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    let err = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: user_ip,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block, false),
            AccountMeta::new(multicast_publisher_block, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await
    .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::UserOnTransitDevice);
    assert!(
        banks_client
            .get_account(user_pubkey)
            .await
            .unwrap()
            .is_none(),
        "no user may be created on a transit device"
    );
}
