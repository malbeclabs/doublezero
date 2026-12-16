use doublezero_serviceability::{
    error::DoubleZeroError,
    instructions::*,
    pda::*,
    processors::{
        accesspass::set::SetAccessPassArgs,
        allowlist::foundation::add::AddFoundationAllowlistArgs,
        contributor::create::ContributorCreateArgs,
        device::{create::DeviceCreateArgs, update::DeviceUpdateArgs},
        multicastgroup::{
            allowlist::{
                publisher::add::AddMulticastGroupPubAllowlistArgs,
                subscriber::{
                    add::AddMulticastGroupSubAllowlistArgs,
                    remove::RemoveMulticastGroupSubAllowlistArgs,
                },
            },
            create::MulticastGroupCreateArgs,
            subscribe::UpdateMulticastGroupRolesArgs,
            update::MulticastGroupUpdateArgs,
        },
        permission::create::PermissionCreateArgs,
        user::create::UserCreateIbrlArgs,
    },
    resource::ResourceType,
    state::{
        accesspass::AccessPassType,
        device::DeviceType,
        permission::permission_flags,
        user::{UserCYOA, UserStatus, UserType},
    },
};
use solana_program_test::*;
use solana_sdk::{
    instruction::{AccountMeta, InstructionError},
    pubkey::Pubkey,
    signer::Signer,
    transaction::TransactionError,
};
use std::net::Ipv4Addr;

mod test_helpers;
use test_helpers::*;

/// Helper: bootstrap global state, config, location, exchange, contributor, device, accesspass,
/// and two activated multicast groups. Returns all the pubkeys needed for subscribe tests.
struct TestFixture {
    banks_client: BanksClient,
    payer: solana_sdk::signature::Keypair,
    program_id: Pubkey,
    globalstate_pubkey: Pubkey,
    _device_pubkey: Pubkey,
    accesspass_pubkey: Pubkey,
    user_pubkey: Pubkey,
    mgroup1_pubkey: Pubkey,
    mgroup2_pubkey: Pubkey,
    _user_ip: Ipv4Addr,
    recent_blockhash: solana_program::hash::Hash,
}

async fn setup_fixture() -> TestFixture {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;

    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);

    // 1. Init global state
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    // 2. Set global config
    let (config_pubkey, _) = get_globalconfig_pda(&program_id);
    let (_link_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::LinkIds);
    let (user_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (multicast_publisher_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);
    let (_vrf_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::VrfIds);

    // 3. Create location
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (location_pubkey, _) = get_location_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateLocation(
            doublezero_serviceability::processors::location::create::LocationCreateArgs {
                code: "la".to_string(),
                name: "Los Angeles".to_string(),
                country: "us".to_string(),
                lat: 1.0,
                lng: 2.0,
                loc_id: 0,
            },
        ),
        vec![
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // 4. Create exchange
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (exchange_pubkey, _) = get_exchange_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateExchange(
            doublezero_serviceability::processors::exchange::create::ExchangeCreateArgs {
                code: "la".to_string(),
                name: "Los Angeles".to_string(),
                lat: 1.0,
                lng: 2.0,
                reserved: 0,
            },
        ),
        vec![
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(config_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // 5. Create contributor
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (contributor_pubkey, _) = get_contributor_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateContributor(ContributorCreateArgs {
            code: "cont".to_string(),
        }),
        vec![
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // 6. Create and activate device
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, gs.account_index + 1);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "la".to_string(),
            device_type: DeviceType::Hybrid,
            public_ip: [100, 0, 0, 1].into(),
            dz_prefixes: "100.1.0.0/23".parse().unwrap(),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "mgmt".to_string(),
            desired_status: Some(
                doublezero_serviceability::state::device::DeviceDesiredStatus::Activated,
            ),
            resource_count: 2,
            agent_ip: std::net::Ipv4Addr::UNSPECIFIED,
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(config_pubkey, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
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

    // 7. Create two multicast groups and activate them
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (mgroup1_pubkey, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);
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
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (mgroup2_pubkey, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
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
        &payer,
    )
    .await;

    // 8. Create access pass with both groups in pub+sub allowlists
    let user_ip: Ipv4Addr = [100, 0, 0, 1].into();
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

    // Add both groups to pub allowlist
    for mgroup_pk in [mgroup1_pubkey, mgroup2_pubkey] {
        execute_transaction(
            &mut banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::AddMulticastGroupPubAllowlist(
                AddMulticastGroupPubAllowlistArgs {
                    client_ip: user_ip,
                    user_payer: payer.pubkey(),
                },
            ),
            vec![
                AccountMeta::new(mgroup_pk, false),
                AccountMeta::new(accesspass_pubkey, false),
                AccountMeta::new(globalstate_pubkey, false),
                AccountMeta::new(payer.pubkey(), false),
            ],
            &payer,
        )
        .await;
    }

    // Add both groups to sub allowlist
    for mgroup_pk in [mgroup1_pubkey, mgroup2_pubkey] {
        execute_transaction(
            &mut banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::AddMulticastGroupSubAllowlist(
                AddMulticastGroupSubAllowlistArgs {
                    client_ip: user_ip,
                    user_payer: payer.pubkey(),
                },
            ),
            vec![
                AccountMeta::new(mgroup_pk, false),
                AccountMeta::new(accesspass_pubkey, false),
                AccountMeta::new(globalstate_pubkey, false),
                AccountMeta::new(payer.pubkey(), false),
            ],
            &payer,
        )
        .await;
    }

    // 9. Create user (Multicast type) — atomic create+activate via onchain allocation
    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::Multicast);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
            client_ip: user_ip,
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            ip_proof: None,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(multicast_publisher_block_pda, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert!(user.holds_pass_seat);

    TestFixture {
        banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        _device_pubkey: device_pubkey,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        mgroup2_pubkey,
        _user_ip: user_ip,
        recent_blockhash,
    }
}

#[tokio::test]
async fn test_adds_publisher_without_reauthorizing_existing_subscriber() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        _user_ip: user_ip,
        ..
    } = fixture;
    let multicast_publisher_block =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0;

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: user_ip,
            publisher: false,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicast_publisher_block, false),
        ],
        &payer,
    )
    .await;

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::RemoveMulticastGroupSubAllowlist(
            RemoveMulticastGroupSubAllowlistArgs {
                client_ip: user_ip,
                user_payer: payer.pubkey(),
            },
        ),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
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
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicast_publisher_block, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .unwrap()
        .get_user()
        .unwrap();
    assert_eq!(user.publishers, vec![mgroup1_pubkey]);
    assert_eq!(user.subscribers, vec![mgroup1_pubkey]);
}

/// Foundation admin (payer != user.owner) can subscribe a user to a multicast group.
/// Regression test for the bug where process_update_multicastgroup_roles derived the AccessPass PDA
/// using payer_account.key instead of user.owner.
#[tokio::test]
async fn test_subscribe_foundation_admin_payer_differs_from_user_owner() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer, // payer is user.owner (alice)
        program_id,
        accesspass_pubkey, // derived from payer.pubkey() = user.owner
        user_pubkey,
        mgroup1_pubkey,
        globalstate_pubkey,
        ..
    } = fixture;

    // foundation_admin is a different keypair — simulates a foundation admin acting on behalf of the user
    let foundation_admin = solana_sdk::signature::Keypair::new();
    transfer(
        &mut banks_client,
        &payer,
        &foundation_admin.pubkey(),
        10_000_000,
    )
    .await;

    // Add foundation_admin to the foundation allowlist so they can act on behalf of users.
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::AddFoundationAllowlist(AddFoundationAllowlistArgs {
            pubkey: foundation_admin.pubkey(),
        }),
        vec![AccountMeta::new(globalstate_pubkey, false)],
        &payer,
    )
    .await;

    // Subscribe the user as subscriber, signed by foundation_admin (payer != user.owner).
    // Before the fix this would panic with "Invalid AccessPass PDA" because the PDA was
    // derived from payer_account.key (foundation_admin) instead of user.owner (alice).
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
        ],
        &foundation_admin,
    )
    .await
    .expect("Foundation admin should be able to subscribe user to multicast group");

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(user.subscribers.len(), 1);
    assert_eq!(user.status, UserStatus::Activated);
}

/// Foundation admin (payer != user.owner) can unsubscribe a user from a multicast group.
/// This is the same regression as test_subscribe_foundation_admin_payer_differs_from_user_owner
/// but exercises the unsubscribe direction (publisher: false, subscriber: false), which is the
/// exact path taken by `user delete` when clearing subscriptions before deleting the user.
#[tokio::test]
async fn test_unsubscribe_foundation_admin_payer_differs_from_user_owner() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer, // payer is user.owner (alice)
        program_id,
        accesspass_pubkey, // derived from payer.pubkey() = user.owner
        user_pubkey,
        mgroup1_pubkey,
        globalstate_pubkey,
        ..
    } = fixture;

    // First subscribe the user as user.owner (alice) so there is a subscription to remove.
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await
    .expect("user.owner should be able to subscribe");

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(user.subscribers.len(), 1);

    // foundation_admin is a different keypair — simulates a foundation admin deleting the user.
    let foundation_admin = solana_sdk::signature::Keypair::new();
    transfer(
        &mut banks_client,
        &payer,
        &foundation_admin.pubkey(),
        10_000_000,
    )
    .await;

    // Add foundation_admin to the foundation allowlist so they can act on behalf of users.
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::AddFoundationAllowlist(AddFoundationAllowlistArgs {
            pubkey: foundation_admin.pubkey(),
        }),
        vec![AccountMeta::new(globalstate_pubkey, false)],
        &payer,
    )
    .await;

    // Unsubscribe the user, signed by foundation_admin (payer != user.owner).
    // Before the fix this would panic with "Invalid AccessPass PDA" because the PDA was
    // derived from payer_account.key (foundation_admin) instead of user.owner (alice).
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: false,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
        ],
        &foundation_admin,
    )
    .await
    .expect("Foundation admin should be able to unsubscribe user from multicast group");

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(user.subscribers.len(), 0);
    assert_eq!(user.status, UserStatus::Activated);
}

/// A payer who is not the access pass owner and not in the foundation allowlist is rejected.
#[tokio::test]
async fn test_subscribe_unauthorized_payer_rejected() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer,
        program_id,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        globalstate_pubkey,
        ..
    } = fixture;

    let other_payer = solana_sdk::signature::Keypair::new();
    transfer(&mut banks_client, &payer, &other_payer.pubkey(), 10_000_000).await;

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
        ],
        &other_payer,
    )
    .await;

    match result {
        Err(BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::Custom(22),
        ))) => {}
        _ => panic!("Expected Unauthorized error (Custom(22)), got {:?}", result),
    }
}

/// A USER_ADMIN Permission holder who is neither the access-pass owner nor a
/// foundation member can strip a user's multicast roles (removal-only). This is the
/// prerequisite cleanup that DeleteUserCommand / RequestBanUserCommand perform before
/// the (USER_ADMIN-authorized) delete/ban instruction. The payer's Permission PDA is
/// passed as the trailing account, mirroring the SDK's authorized-transaction path.
#[tokio::test]
async fn test_unsubscribe_user_admin_permission_allowed() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer, // foundation + user.owner (alice)
        program_id,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        globalstate_pubkey,
        ..
    } = fixture;

    // Subscribe the user (as owner) so there is a role to remove.
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await
    .expect("owner should be able to subscribe");

    // user_admin: not the owner, not in the foundation allowlist, but granted USER_ADMIN.
    let user_admin = solana_sdk::signature::Keypair::new();
    transfer(&mut banks_client, &payer, &user_admin.pubkey(), 10_000_000).await;

    let (permission_pda, _) = get_permission_pda(&program_id, &user_admin.pubkey());
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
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
        &payer, // foundation creates the permission
    )
    .await;

    // user_admin removes the role, appending their Permission PDA as the trailing account.
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    try_execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: false,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
        ],
        &user_admin,
        &[AccountMeta::new_readonly(permission_pda, false)],
    )
    .await
    .expect("USER_ADMIN holder should be able to remove roles (removal-only cleanup)");

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(user.subscribers.len(), 0);
    assert_eq!(user.status, UserStatus::Activated);
}

/// The USER_ADMIN cleanup path is removal-only: a USER_ADMIN holder cannot ADD roles
/// (subscribe/publish) on behalf of another user, even with their Permission account
/// attached — that still requires the access-pass owner or a foundation member.
#[tokio::test]
async fn test_subscribe_user_admin_permission_rejected() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer,
        program_id,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        globalstate_pubkey,
        ..
    } = fixture;

    let user_admin = solana_sdk::signature::Keypair::new();
    transfer(&mut banks_client, &payer, &user_admin.pubkey(), 10_000_000).await;

    let (permission_pda, _) = get_permission_pda(&program_id, &user_admin.pubkey());
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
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

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    let result = try_execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: true, // attempting to ADD a role
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
        ],
        &user_admin,
        &[AccountMeta::new_readonly(permission_pda, false)],
    )
    .await;

    match result {
        Err(BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::Custom(22),
        ))) => {}
        _ => panic!("Expected Unauthorized error (Custom(22)), got {:?}", result),
    }
}

/// An ACCESS_PASS_ADMIN Permission holder who is neither the access-pass owner nor a foundation
/// member CAN add roles (subscribe) on behalf of another owner. Granting roles manages the pass's
/// entitlements, so it is gated on ACCESS_PASS_ADMIN — distinct from the USER_ADMIN removal-only
/// cleanup path above. This is the path the oracle uses to subscribe validator-owned users
/// (accesspass.user_payer = validator) once it operates on its Permission account rather than
/// foundation membership. The Permission path has no owns-it restriction, so the cross-owner
/// subscribe succeeds.
#[tokio::test]
async fn test_subscribe_access_pass_admin_permission_allowed() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer, // foundation + user.owner (alice)
        program_id,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        globalstate_pubkey,
        ..
    } = fixture;

    // access_pass_admin: not the owner, not in the foundation allowlist, granted ACCESS_PASS_ADMIN.
    let access_pass_admin = solana_sdk::signature::Keypair::new();
    transfer(
        &mut banks_client,
        &payer,
        &access_pass_admin.pubkey(),
        10_000_000,
    )
    .await;

    let (permission_pda, _) = get_permission_pda(&program_id, &access_pass_admin.pubkey());
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreatePermission(PermissionCreateArgs {
            user_payer: access_pass_admin.pubkey(),
            permissions: permission_flags::ACCESS_PASS_ADMIN,
        }),
        vec![
            AccountMeta::new(permission_pda, false),
            AccountMeta::new_readonly(globalstate_pubkey, false),
        ],
        &payer, // foundation creates the permission
    )
    .await;

    // access_pass_admin subscribes the user, appending their Permission PDA as the trailing account.
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    try_execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
        ],
        &access_pass_admin,
        &[AccountMeta::new_readonly(permission_pda, false)],
    )
    .await
    .expect("ACCESS_PASS_ADMIN holder should be able to add a subscriber role cross-owner");

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert!(user.subscribers.contains(&mgroup1_pubkey));
    assert_eq!(user.status, UserStatus::Activated);
}

// --- Onchain allocation tests ---

/// First publisher subscribe with onchain allocation allocates dz_ip directly,
/// user stays Activated (no Updating round-trip).
#[tokio::test]
async fn test_subscribe_onchain_first_publisher_allocates_dz_ip() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer,
        program_id,
        recent_blockhash,
        globalstate_pubkey,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        ..
    } = fixture;

    let user_before = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    let dz_ip_before = user_before.dz_ip;

    let (multicast_publisher_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);

    // Subscribe as publisher with onchain allocation
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: true,
            subscriber: false,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicast_publisher_block_pda, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(
        user.status,
        UserStatus::Activated,
        "Onchain allocation should keep user Activated (no Updating)"
    );
    assert_eq!(user.publishers.len(), 1);
    assert_ne!(
        user.dz_ip, dz_ip_before,
        "dz_ip should have been allocated from MulticastPublisherBlock"
    );
    assert_ne!(
        user.dz_ip,
        Ipv4Addr::UNSPECIFIED,
        "dz_ip should not be UNSPECIFIED"
    );
    assert_ne!(
        user.dz_ip, user.client_ip,
        "dz_ip should differ from client_ip"
    );
}

/// Subscriber subscribe with onchain allocation should not allocate dz_ip.
#[tokio::test]
async fn test_subscribe_onchain_subscriber_no_allocation() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer,
        program_id,
        recent_blockhash,
        globalstate_pubkey,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        ..
    } = fixture;

    let user_before = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();

    let (multicast_publisher_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);

    // Subscribe as subscriber only with onchain allocation
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicast_publisher_block_pda, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.subscribers.len(), 1);
    assert_eq!(
        user.dz_ip, user_before.dz_ip,
        "dz_ip should not change for subscriber-only subscription"
    );
}

/// Second publisher subscribe with onchain allocation should not reallocate dz_ip.
#[tokio::test]
async fn test_subscribe_onchain_second_publisher_no_reallocation() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer,
        program_id,
        recent_blockhash,
        globalstate_pubkey,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        mgroup2_pubkey,
        ..
    } = fixture;

    let (multicast_publisher_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);

    // Subscribe as publisher to first group with onchain allocation
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: true,
            subscriber: false,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicast_publisher_block_pda, false),
        ],
        &payer,
    )
    .await;

    let user_after_first = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    let dz_ip_after_first = user_after_first.dz_ip;
    assert_ne!(dz_ip_after_first, Ipv4Addr::UNSPECIFIED);

    // Subscribe as publisher to second group with onchain allocation
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: true,
            subscriber: false,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup2_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicast_publisher_block_pda, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.publishers.len(), 2);
    assert_eq!(
        user.dz_ip, dz_ip_after_first,
        "dz_ip should not change on second publisher subscription"
    );
}

/// Duplicate publisher subscribe to the same multicast group is a no-op:
/// status unchanged, no double-counting on `user.publishers` or `mgroup.publisher_count`.
#[tokio::test]
async fn test_duplicate_publisher_subscribe_is_noop() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer,
        program_id,
        recent_blockhash,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        globalstate_pubkey,
        ..
    } = fixture;

    let (multicast_publisher_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);

    // First subscribe as publisher (atomic onchain: stays Activated, allocates dz_ip).
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: true,
            subscriber: false,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicast_publisher_block_pda, false),
        ],
        &payer,
    )
    .await;

    let after_first = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    let dz_ip_after_first = after_first.dz_ip;
    assert_eq!(after_first.publishers.len(), 1);
    let mgroup_after_first = get_account_data(&mut banks_client, mgroup1_pubkey)
        .await
        .unwrap()
        .get_multicastgroup()
        .unwrap();
    assert_eq!(mgroup_after_first.publisher_count, 1);

    // Subscribe again with the same client_ip — same group, same role.
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: true,
            subscriber: false,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicast_publisher_block_pda, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(
        user.status,
        UserStatus::Activated,
        "Duplicate subscribe should not change status"
    );
    assert_eq!(user.publishers.len(), 1, "Should not duplicate publisher");
    assert_eq!(
        user.dz_ip, dz_ip_after_first,
        "dz_ip should not change on duplicate subscribe"
    );

    let mgroup = get_account_data(&mut banks_client, mgroup1_pubkey)
        .await
        .expect("Unable to get MulticastGroup")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(
        mgroup.publisher_count, 1,
        "Should not double-count publisher"
    );
}

// ============================================================================
// Batch (extra_group_count) tests
// ============================================================================

/// Batch subscribe to two groups in one transaction: both subscriptions land and
/// each group's subscriber_count is incremented.
#[tokio::test]
async fn test_batch_subscribe_two_groups_one_transaction() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        mgroup2_pubkey,
        ..
    } = fixture;

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 1,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
            AccountMeta::new(mgroup2_pubkey, false),
        ],
        &payer,
    )
    .await
    .expect("batch subscribe to two groups should succeed");

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(user.subscribers, vec![mgroup1_pubkey, mgroup2_pubkey]);
    assert_eq!(user.status, UserStatus::Activated);

    for mgroup_pk in [mgroup1_pubkey, mgroup2_pubkey] {
        let mgroup = get_account_data(&mut banks_client, mgroup_pk)
            .await
            .expect("Unable to get MulticastGroup")
            .get_multicastgroup()
            .unwrap();
        assert_eq!(mgroup.subscriber_count, 1);
    }
}

/// Batch publisher add from empty allocates dz_ip exactly once; a batch removal of
/// all publisher roles deallocates it (dz_ip reverts to client_ip).
#[tokio::test]
async fn test_batch_publisher_add_and_remove_allocates_dz_ip_once() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        mgroup2_pubkey,
        ..
    } = fixture;

    let accounts = vec![
        AccountMeta::new(mgroup1_pubkey, false),
        AccountMeta::new(accesspass_pubkey, false),
        AccountMeta::new(user_pubkey, false),
        AccountMeta::new(globalstate_pubkey, false),
        AccountMeta::new(
            get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
            false,
        ),
        AccountMeta::new(mgroup2_pubkey, false),
    ];

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: true,
            subscriber: false,
            use_onchain_allocation: true,
            extra_group_count: 1,
        }),
        accounts.clone(),
        &payer,
    )
    .await
    .expect("batch publisher add should succeed");

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(user.publishers, vec![mgroup1_pubkey, mgroup2_pubkey]);
    assert_ne!(
        user.dz_ip,
        Ipv4Addr::UNSPECIFIED,
        "dz_ip should be allocated"
    );
    assert_ne!(
        user.dz_ip, user.client_ip,
        "dz_ip should come from MulticastPublisherBlock, not client_ip"
    );
    for mgroup_pk in [mgroup1_pubkey, mgroup2_pubkey] {
        let mgroup = get_account_data(&mut banks_client, mgroup_pk)
            .await
            .expect("Unable to get MulticastGroup")
            .get_multicastgroup()
            .unwrap();
        assert_eq!(mgroup.publisher_count, 1);
    }

    // Batch removal of both publisher roles: exactly one deallocation
    // (dz_ip reverts to client_ip on the non-empty -> empty transition).
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: false,
            use_onchain_allocation: true,
            extra_group_count: 1,
        }),
        accounts,
        &payer,
    )
    .await
    .expect("batch publisher removal should succeed");

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert!(user.publishers.is_empty());
    assert_eq!(
        user.dz_ip, user.client_ip,
        "dz_ip should be deallocated back to client_ip"
    );
    for mgroup_pk in [mgroup1_pubkey, mgroup2_pubkey] {
        let mgroup = get_account_data(&mut banks_client, mgroup_pk)
            .await
            .expect("Unable to get MulticastGroup")
            .get_multicastgroup()
            .unwrap();
        assert_eq!(mgroup.publisher_count, 0);
    }
}

/// A batch is atomic: one group off the subscriber allowlist fails the whole
/// transaction and no group or user state changes.
#[tokio::test]
async fn test_batch_atomicity_group_off_allowlist_rolls_back() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        ..
    } = fixture;

    // A third activated group, NOT in the pass's allowlists.
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (mgroup3_pubkey, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "group3".to_string(),
            max_bandwidth: 1000,
            owner: payer.pubkey(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(mgroup3_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 1,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
            AccountMeta::new(mgroup3_pubkey, false),
        ],
        &payer,
    )
    .await;

    match result {
        Err(BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::Custom(8), // NotAllowed
        ))) => {}
        _ => panic!("Expected NotAllowed error (Custom(8)), got {:?}", result),
    }

    // Nothing applied: the allowlisted group's subscription rolled back with the batch.
    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert!(
        user.subscribers.is_empty(),
        "batch must roll back atomically"
    );
    let mgroup1 = get_account_data(&mut banks_client, mgroup1_pubkey)
        .await
        .expect("Unable to get MulticastGroup")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(mgroup1.subscriber_count, 0);
}

/// An `extra_group_count` larger than the supplied accounts is rejected with
/// InvalidArgument instead of misparsing the trailing region.
#[tokio::test]
async fn test_batch_extra_group_count_exceeding_accounts_rejected() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        ..
    } = fixture;

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 2, // no extra accounts supplied
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    match result {
        Err(BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::Custom(65), // InvalidArgument
        ))) => {}
        _ => panic!(
            "Expected InvalidArgument error (Custom(65)), got {:?}",
            result
        ),
    }
}

/// The pre-batch encoding (no extra_group_count byte) still decodes and executes as
/// a single-group role change — wire compatibility for old clients.
#[tokio::test]
async fn test_batch_old_encoding_without_count_byte_single_group() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        ..
    } = fixture;

    // Serialize the new args and strip the trailing extra_group_count byte to get
    // the exact bytes an old client emits.
    let mut data = borsh::to_vec(&DoubleZeroInstruction::UpdateMulticastGroupRoles(
        UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 0,
        },
    ))
    .unwrap();
    assert_eq!(data.pop(), Some(0), "last byte must be extra_group_count");

    let accounts = vec![
        AccountMeta::new(mgroup1_pubkey, false),
        AccountMeta::new(accesspass_pubkey, false),
        AccountMeta::new(user_pubkey, false),
        AccountMeta::new(globalstate_pubkey, false),
        AccountMeta::new(
            get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
            false,
        ),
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
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(user.subscribers, vec![mgroup1_pubkey]);
}

/// A duplicate group in a batch (primary repeated as an extra) is rejected with
/// InvalidArgument: aliased accounts would make counter state depend on write order.
#[tokio::test]
async fn test_batch_duplicate_group_rejected() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        ..
    } = fixture;

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 1,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
            AccountMeta::new(mgroup1_pubkey, false), // primary again as the extra
        ],
        &payer,
    )
    .await;

    match result {
        Err(BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::Custom(65), // InvalidArgument
        ))) => {}
        _ => panic!(
            "Expected InvalidArgument error (Custom(65)), got {:?}",
            result
        ),
    }

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert!(user.subscribers.is_empty());
}

/// Two identical extra groups (extra-vs-extra duplicate) are rejected with
/// InvalidArgument, exercising the pairwise branch of the duplicate scan.
#[tokio::test]
async fn test_batch_duplicate_extra_group_rejected() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        mgroup2_pubkey,
        ..
    } = fixture;

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 2,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
            AccountMeta::new(mgroup2_pubkey, false),
            AccountMeta::new(mgroup2_pubkey, false), // same extra twice
        ],
        &payer,
    )
    .await;

    match result {
        Err(BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::Custom(65), // InvalidArgument
        ))) => {}
        _ => panic!(
            "Expected InvalidArgument error (Custom(65)), got {:?}",
            result
        ),
    }

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert!(user.subscribers.is_empty());
}

/// A USER_ADMIN Permission holder can strip roles across a batch: the trailing
/// Permission PDA (after payer/system) coexists with the extra group accounts in
/// the leading region — split_trailing_permission peels it by PDA match.
#[tokio::test]
async fn test_batch_removal_with_trailing_permission_pda() {
    let fixture = setup_fixture().await;
    let TestFixture {
        mut banks_client,
        payer, // foundation + user.owner
        program_id,
        globalstate_pubkey,
        accesspass_pubkey,
        user_pubkey,
        mgroup1_pubkey,
        mgroup2_pubkey,
        ..
    } = fixture;

    // Subscribe the user to both groups (as owner, batched) so there are roles to strip.
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: true,
            use_onchain_allocation: true,
            extra_group_count: 1,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
            AccountMeta::new(mgroup2_pubkey, false),
        ],
        &payer,
    )
    .await
    .expect("owner batch subscribe should succeed");

    // user_admin: not the owner, not in the foundation allowlist, granted USER_ADMIN.
    let user_admin = solana_sdk::signature::Keypair::new();
    transfer(&mut banks_client, &payer, &user_admin.pubkey(), 10_000_000).await;

    let (permission_pda, _) = get_permission_pda(&program_id, &user_admin.pubkey());
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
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

    // Batch removal signed by user_admin, Permission PDA appended after payer/system.
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    try_execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: [100, 0, 0, 1].into(),
            publisher: false,
            subscriber: false,
            use_onchain_allocation: true,
            extra_group_count: 1,
        }),
        vec![
            AccountMeta::new(mgroup1_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
            AccountMeta::new(mgroup2_pubkey, false),
        ],
        &user_admin,
        &[AccountMeta::new_readonly(permission_pda, false)],
    )
    .await
    .expect("USER_ADMIN batch removal with trailing Permission PDA should succeed");

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert!(
        user.subscribers.is_empty(),
        "both roles stripped in one batch"
    );
    for mgroup_pk in [mgroup1_pubkey, mgroup2_pubkey] {
        let mgroup = get_account_data(&mut banks_client, mgroup_pk)
            .await
            .expect("Unable to get MulticastGroup")
            .get_multicastgroup()
            .unwrap();
        assert_eq!(mgroup.subscriber_count, 0);
    }
}

async fn set_group_counts_and_caps(
    fixture: &mut TestFixture,
    mgroup_pubkey: Pubkey,
    args: MulticastGroupUpdateArgs,
) {
    let recent_blockhash = fixture.banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut fixture.banks_client,
        recent_blockhash,
        fixture.program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(args),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(fixture.globalstate_pubkey, false),
        ],
        &fixture.payer,
    )
    .await;
}

async fn try_set_roles(
    fixture: &mut TestFixture,
    mgroup_pubkey: Pubkey,
    publisher: bool,
    subscriber: bool,
) -> Result<(), BanksClientError> {
    let recent_blockhash = fixture.banks_client.get_latest_blockhash().await.unwrap();
    try_execute_transaction(
        &mut fixture.banks_client,
        recent_blockhash,
        fixture.program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip: fixture._user_ip,
            publisher,
            subscriber,
            use_onchain_allocation: true,
            extra_group_count: 0,
        }),
        vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(fixture.accesspass_pubkey, false),
            AccountMeta::new(fixture.user_pubkey, false),
            AccountMeta::new(fixture.globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(
                    &fixture.program_id,
                    ResourceType::MulticastPublisherBlock,
                )
                .0,
                false,
            ),
        ],
        &fixture.payer,
    )
    .await
}

#[tokio::test]
async fn test_subscribe_refused_at_max_subscribers() {
    let mut fixture = setup_fixture().await;
    let mgroup_pubkey = fixture.mgroup1_pubkey;

    set_group_counts_and_caps(
        &mut fixture,
        mgroup_pubkey,
        MulticastGroupUpdateArgs {
            private: Some(true),
            subscriber_count: Some(1),
            max_subscribers: Some(1),
            ..Default::default()
        },
    )
    .await;

    let err = try_set_roles(&mut fixture, mgroup_pubkey, false, true)
        .await
        .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::MulticastGroupMaxSubscribersExceeded);

    set_group_counts_and_caps(
        &mut fixture,
        mgroup_pubkey,
        MulticastGroupUpdateArgs {
            max_subscribers: Some(2),
            ..Default::default()
        },
    )
    .await;

    try_set_roles(&mut fixture, mgroup_pubkey, false, true)
        .await
        .unwrap();

    let mgroup = get_account_data(&mut fixture.banks_client, mgroup_pubkey)
        .await
        .unwrap()
        .get_multicastgroup()
        .unwrap();
    assert_eq!(mgroup.subscriber_count, 2);
    let user = get_account_data(&mut fixture.banks_client, fixture.user_pubkey)
        .await
        .unwrap()
        .get_user()
        .unwrap();
    assert_eq!(user.subscribers, vec![mgroup_pubkey]);
}

#[tokio::test]
async fn test_publish_refused_at_max_publishers() {
    let mut fixture = setup_fixture().await;
    let mgroup_pubkey = fixture.mgroup1_pubkey;

    set_group_counts_and_caps(
        &mut fixture,
        mgroup_pubkey,
        MulticastGroupUpdateArgs {
            private: Some(true),
            publisher_count: Some(1),
            max_publishers: Some(1),
            ..Default::default()
        },
    )
    .await;

    let err = try_set_roles(&mut fixture, mgroup_pubkey, true, false)
        .await
        .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::MulticastGroupMaxPublishersExceeded);

    set_group_counts_and_caps(
        &mut fixture,
        mgroup_pubkey,
        MulticastGroupUpdateArgs {
            max_publishers: Some(2),
            ..Default::default()
        },
    )
    .await;

    try_set_roles(&mut fixture, mgroup_pubkey, true, false)
        .await
        .unwrap();

    let mgroup = get_account_data(&mut fixture.banks_client, mgroup_pubkey)
        .await
        .unwrap()
        .get_multicastgroup()
        .unwrap();
    assert_eq!(mgroup.publisher_count, 2);
    let user = get_account_data(&mut fixture.banks_client, fixture.user_pubkey)
        .await
        .unwrap()
        .get_user()
        .unwrap();
    assert_eq!(user.publishers, vec![mgroup_pubkey]);
}

#[tokio::test]
async fn test_unsubscribe_allowed_at_max_subscribers() {
    let mut fixture = setup_fixture().await;
    let mgroup_pubkey = fixture.mgroup1_pubkey;

    try_set_roles(&mut fixture, mgroup_pubkey, false, true)
        .await
        .unwrap();
    set_group_counts_and_caps(
        &mut fixture,
        mgroup_pubkey,
        MulticastGroupUpdateArgs {
            private: Some(true),
            max_subscribers: Some(1),
            ..Default::default()
        },
    )
    .await;

    try_set_roles(&mut fixture, mgroup_pubkey, false, false)
        .await
        .unwrap();

    let mgroup = get_account_data(&mut fixture.banks_client, mgroup_pubkey)
        .await
        .unwrap()
        .get_multicastgroup()
        .unwrap();
    assert_eq!(mgroup.subscriber_count, 0);
    let user = get_account_data(&mut fixture.banks_client, fixture.user_pubkey)
        .await
        .unwrap()
        .get_user()
        .unwrap();
    assert!(user.subscribers.is_empty());
}

#[tokio::test]
async fn test_subscribe_ignores_max_subscribers_on_group_that_is_not_private() {
    let mut fixture = setup_fixture().await;
    let mgroup_pubkey = fixture.mgroup1_pubkey;

    set_group_counts_and_caps(
        &mut fixture,
        mgroup_pubkey,
        MulticastGroupUpdateArgs {
            subscriber_count: Some(1),
            max_subscribers: Some(1),
            ..Default::default()
        },
    )
    .await;

    try_set_roles(&mut fixture, mgroup_pubkey, false, true)
        .await
        .unwrap();

    let mgroup = get_account_data(&mut fixture.banks_client, mgroup_pubkey)
        .await
        .unwrap()
        .get_multicastgroup()
        .unwrap();
    assert_eq!(mgroup.subscriber_count, 2);
}

#[tokio::test]
async fn test_private_group_with_caps_of_0_admits_nobody() {
    let mut fixture = setup_fixture().await;
    let mgroup_pubkey = fixture.mgroup1_pubkey;

    set_group_counts_and_caps(
        &mut fixture,
        mgroup_pubkey,
        MulticastGroupUpdateArgs {
            private: Some(true),
            ..Default::default()
        },
    )
    .await;

    let err = try_set_roles(&mut fixture, mgroup_pubkey, false, true)
        .await
        .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::MulticastGroupMaxSubscribersExceeded);
    let err = try_set_roles(&mut fixture, mgroup_pubkey, true, false)
        .await
        .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::MulticastGroupMaxPublishersExceeded);
}
