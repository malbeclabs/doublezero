use doublezero_serviceability::{
    error::DoubleZeroError,
    instructions::*,
    pda::*,
    processors::{
        accesspass::set::SetAccessPassArgs,
        contributor::create::ContributorCreateArgs,
        device::update::DeviceUpdateArgs,
        permission::create::PermissionCreateArgs,
        tenant::create::TenantCreateArgs,
        user::{check_access_pass, create::*, delete::*, requestban::*, update::*},
        *,
    },
    resource::ResourceType,
    state::{
        accesspass::{AccessPassStatus, AccessPassType},
        accounttype::AccountType,
        contributor::ContributorStatus,
        device::*,
        permission::permission_flags,
        user::{UserCYOA, UserStatus, UserType},
    },
};
use globalconfig::set::SetGlobalConfigArgs;
use solana_program_test::*;
use solana_sdk::{
    instruction::{AccountMeta, InstructionError},
    pubkey::Pubkey,
    signature::Keypair,
    signer::Signer,
    transaction::TransactionError,
};
use std::net::Ipv4Addr;

mod test_helpers;
use test_helpers::*;

#[tokio::test]
async fn test_user() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;

    /***********************************************************************************************************************************/
    println!("🟢  Start test_user");

    let (program_config_pubkey, _) = get_program_config_pda(&program_id);
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);

    println!("🟢 1. Global Initialization...");
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::InitGlobalState(),
        vec![
            AccountMeta::new(program_config_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let (config_pubkey, _) = get_globalconfig_pda(&program_id);
    let (device_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DeviceTunnelBlock);
    let (user_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (multicastgroup_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock);
    let (link_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::LinkIds);
    let (segment_routing_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::SegmentRoutingIds);
    let (multicast_publisher_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);
    let (vrf_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::VrfIds);
    let (admin_group_bits_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::AdminGroupBits);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetGlobalConfig(SetGlobalConfigArgs {
            local_asn: 65000,
            remote_asn: 65001,
            device_tunnel_block: "10.0.0.0/24".parse().unwrap(),
            user_tunnel_block: "169.254.0.0/24".parse().unwrap(),
            multicastgroup_block: "224.0.0.0/16".parse().unwrap(),
            multicast_publisher_block: "148.51.120.0/21".parse().unwrap(),
            next_bgp_community: None,
        }),
        vec![
            AccountMeta::new(config_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(device_tunnel_block_pda, false),
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(multicastgroup_block_pda, false),
            AccountMeta::new(link_ids_pda, false),
            AccountMeta::new(segment_routing_ids_pda, false),
            AccountMeta::new(multicast_publisher_block_pda, false),
            AccountMeta::new(vrf_ids_pda, false),
            AccountMeta::new(admin_group_bits_pda, false),
        ],
        &payer,
    )
    .await;

    /***********************************************************************************************************************************/
    println!("🟢 2. Create Location...");
    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    assert_eq!(globalstate_account.account_index, 0);

    let (location_pubkey, _) = get_location_pda(&program_id, globalstate_account.account_index + 1);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateLocation(location::create::LocationCreateArgs {
            code: "la".to_string(),
            name: "Los Angeles".to_string(),
            country: "us".to_string(),
            lat: 1.234,
            lng: 4.567,
            loc_id: 0,
        }),
        vec![
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    /***********************************************************************************************************************************/
    println!("🟢 3. Create Exchange...");

    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    assert_eq!(globalstate_account.account_index, 1);

    let (exchange_pubkey, _) = get_exchange_pda(&program_id, globalstate_account.account_index + 1);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateExchange(exchange::create::ExchangeCreateArgs {
            code: "la".to_string(),
            name: "Los Angeles".to_string(),
            lat: 1.234,
            lng: 4.567,
            reserved: 0,
        }),
        vec![
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(config_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    /***********************************************************************************************************************************/
    println!("🟢 5. Create Contributor...");
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    assert_eq!(globalstate_account.account_index, 2);

    let (contributor_pubkey, _) =
        get_contributor_pda(&program_id, globalstate_account.account_index + 1);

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

    let contributor = get_account_data(&mut banks_client, contributor_pubkey)
        .await
        .expect("Unable to get Account")
        .get_contributor()
        .unwrap();
    assert_eq!(contributor.account_type, AccountType::Contributor);
    assert_eq!(contributor.code, "cont".to_string());
    assert_eq!(contributor.status, ContributorStatus::Activated);

    println!("✅ Contributor initialized successfully",);
    /***********************************************************************************************************************************/
    // Device _la
    println!("🟢 4. Testing Device initialization...");

    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);

    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    assert_eq!(globalstate_account.account_index, 3);

    let (device_pubkey, _) = get_device_pda(&program_id, globalstate_account.account_index + 1);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(device::create::DeviceCreateArgs {
            code: "la".to_string(),
            device_type: DeviceType::Hybrid,
            public_ip: [100, 0, 0, 1].into(),
            dz_prefixes: "100.1.0.0/23".parse().unwrap(),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "mgmt".to_string(),
            desired_status: Some(DeviceDesiredStatus::Activated),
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

    let device_la = get_account_data(&mut banks_client, device_pubkey)
        .await
        .expect("Unable to get Account")
        .get_device()
        .unwrap();
    assert_eq!(device_la.account_type, AccountType::Device);
    assert_eq!(device_la.code, "la".to_string());
    assert_eq!(device_la.status, DeviceStatus::Activated);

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

    let device_la = get_account_data(&mut banks_client, device_pubkey)
        .await
        .expect("Unable to get Device")
        .get_device()
        .unwrap();
    assert_eq!(device_la.max_users, 128);

    println!("✅ Device initialized and activated successfully");
    /***********************************************************************************************************************************/
    println!("🟢 6. Testing Access Pass creation...");

    let user_ip = [100, 0, 0, 1].into();
    let (accesspass_pubkey, _) = get_accesspass_pda(&program_id, &user_ip, &payer.pubkey());

    println!("Testing AccessPass User1 initialization...");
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

    // Check account data
    let user1 = get_account_data(&mut banks_client, accesspass_pubkey)
        .await
        .expect("Unable to get User")
        .get_accesspass()
        .unwrap();
    assert_eq!(user1.account_type, AccountType::AccessPass);
    assert_eq!(user1.status, AccessPassStatus::Requested);
    /***********************************************************************************************************************************/
    // Device _la
    println!("🟢 7. Testing User creation...");
    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    assert_eq!(globalstate_account.account_index, 4);

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::IBRL);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
            client_ip: user_ip,
            user_type: UserType::IBRL,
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
        .expect("Unable to get Account")
        .get_user()
        .unwrap();
    assert_eq!(user.account_type, AccountType::User);
    assert_eq!(user.client_ip.to_string(), "100.0.0.1");
    assert_eq!(user.device_pk, device_pubkey);
    assert_eq!(user.status, UserStatus::Activated);

    println!("✅ User created and activated successfully",);
    /*****************************************************************************************************************************************************/
    println!("🟢 9. Testing User update...");
    let user_before_update = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get Account")
        .get_user()
        .unwrap();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateUser(UserUpdateArgs {
            user_type: Some(UserType::IBRL),
            cyoa_type: Some(UserCYOA::GREOverPrivatePeering),
            // Resource fields (dz_ip / tunnel_id / tunnel_net) are now bitmap-coordinated
            // and not part of this happy-path test.
            validator_pubkey: None,
            tenant_pk: None,
            dz_prefix_count: 1,
            ..UserUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get Account")
        .get_user()
        .unwrap();
    assert_eq!(user.account_type, AccountType::User);
    assert_eq!(user.client_ip.to_string(), "100.0.0.1");
    assert_eq!(user.cyoa_type, UserCYOA::GREOverPrivatePeering);
    assert_eq!(user.status, UserStatus::Activated);
    // Resource fields are preserved when not specified in UpdateUser.
    assert_eq!(user.dz_ip, user_before_update.dz_ip);
    assert_eq!(user.tunnel_id, user_before_update.tunnel_id);
    assert_eq!(user.tunnel_net, user_before_update.tunnel_net);

    println!("✅ User updated");
    /*****************************************************************************************************************************************************/
    println!("🟢 10a. Testing User tenant initial assignment (old_tenant = Pubkey::default())...");

    let tenant_admin = Pubkey::new_unique();
    let tenant_1_code = "tenant-1";
    let (tenant_1_pubkey, _) = get_tenant_pda(&program_id, tenant_1_code);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateTenant(TenantCreateArgs {
            code: tenant_1_code.to_string(),
            administrator: tenant_admin,
            token_account: None,
            metro_routing: true,
            route_liveness: false,
        }),
        vec![
            AccountMeta::new(tenant_1_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(vrf_ids_pda, false),
        ],
        &payer,
    )
    .await;

    // User currently has tenant_pk == Pubkey::default() (initial assignment).
    // Old tenant slot is the system program (Pubkey::default()) passed readonly;
    // the processor must skip the old-tenant logic for that placeholder.
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateUser(UserUpdateArgs {
            tenant_pk: Some(tenant_1_pubkey),
            dz_prefix_count: 1,
            ..UserUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
            AccountMeta::new_readonly(Pubkey::default(), false),
            AccountMeta::new(tenant_1_pubkey, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(user.tenant_pk, tenant_1_pubkey);

    let tenant_1 = get_account_data(&mut banks_client, tenant_1_pubkey)
        .await
        .expect("Unable to get Tenant")
        .get_tenant()
        .unwrap();
    assert_eq!(tenant_1.reference_count, 1);

    println!("✅ Initial tenant assignment succeeded");
    /*****************************************************************************************************************************************************/
    println!("🟢 10b. Testing User tenant reassignment (old_tenant = tenant_1, new_tenant = tenant_2)...");

    let tenant_2_code = "tenant-2";
    let (tenant_2_pubkey, _) = get_tenant_pda(&program_id, tenant_2_code);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateTenant(TenantCreateArgs {
            code: tenant_2_code.to_string(),
            administrator: tenant_admin,
            token_account: None,
            metro_routing: true,
            route_liveness: false,
        }),
        vec![
            AccountMeta::new(tenant_2_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(vrf_ids_pda, false),
        ],
        &payer,
    )
    .await;

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateUser(UserUpdateArgs {
            tenant_pk: Some(tenant_2_pubkey),
            dz_prefix_count: 1,
            ..UserUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
            AccountMeta::new(tenant_1_pubkey, false),
            AccountMeta::new(tenant_2_pubkey, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(user.tenant_pk, tenant_2_pubkey);

    let tenant_1 = get_account_data(&mut banks_client, tenant_1_pubkey)
        .await
        .expect("Unable to get Tenant")
        .get_tenant()
        .unwrap();
    let tenant_2 = get_account_data(&mut banks_client, tenant_2_pubkey)
        .await
        .expect("Unable to get Tenant")
        .get_tenant()
        .unwrap();
    assert_eq!(tenant_1.reference_count, 0);
    assert_eq!(tenant_2.reference_count, 1);

    println!("✅ Tenant reassignment succeeded");
    /*****************************************************************************************************************************************************/
    println!("🟢 10b'. Testing malformed tenant slot (single tenant account) is rejected...");

    // Same shape as 10b but with only ONE tenant account in the leading slot instead of
    // the (old_tenant, new_tenant) pair. After split_trailing_permission peels payer/system,
    // `leading` has length 1 — neither 0 (no tenant change) nor 2 — so the exact-match check
    // must reject it with DoubleZeroError::InvalidArgument (Custom(65)) rather than silently
    // ignoring the stray account. The failed tx does not mutate state, so 10c proceeds
    // against the tenant_2 assignment established above.
    let malformed = execute_transaction_expect_failure(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateUser(UserUpdateArgs {
            tenant_pk: Some(tenant_1_pubkey),
            dz_prefix_count: 1,
            ..UserUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
            AccountMeta::new(tenant_2_pubkey, false),
        ],
        &payer,
    )
    .await;
    // DoubleZeroError::InvalidArgument = Custom(65)
    match malformed {
        Err(BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::Custom(65),
        ))) => {}
        _ => panic!(
            "Expected InvalidArgument error (Custom(65)) for single-tenant shape, got {:?}",
            malformed
        ),
    }

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(
        user.tenant_pk, tenant_2_pubkey,
        "rejected update must not change tenant assignment"
    );

    println!("✅ Malformed tenant slot rejected");
    /*****************************************************************************************************************************************************/
    println!("🟢 10c. Testing tenant reassignment via a USER_ADMIN Permission account (length-5 tail)...");

    // Blocks 10a/10b drove UpdateUser through the legacy foundation path. This
    // block exercises the new Permission-account authorization path AND the
    // highest-risk account layout: the optional tenant pair as *leading*
    // accounts plus the payer's auto-appended Permission PDA on the tail
    // ([old_tenant, new_tenant, payer, system, permission] — length 5), which
    // `split_trailing_permission` must disambiguate. A non-foundation key
    // holding USER_ADMIN reassigns the user from tenant_2 back to tenant_1.
    let user_admin = Keypair::new();
    transfer(
        &mut banks_client,
        &payer,
        &user_admin.pubkey(),
        2_000_000_000,
    )
    .await;

    let (permission_pda, _) = get_permission_pda(&program_id, &user_admin.pubkey());
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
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

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    let mut tx = create_authorized_transaction(
        program_id,
        &DoubleZeroInstruction::UpdateUser(UserUpdateArgs {
            tenant_pk: Some(tenant_1_pubkey),
            dz_prefix_count: 1,
            ..UserUpdateArgs::default()
        }),
        &[
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
            // Leading tenant pair: old_tenant = tenant_2 (current), new_tenant = tenant_1.
            AccountMeta::new(tenant_2_pubkey, false),
            AccountMeta::new(tenant_1_pubkey, false),
        ],
        &user_admin,
        Some(AccountMeta::new_readonly(permission_pda, false)),
    );
    tx.try_sign(&[&user_admin], recent_blockhash).unwrap();
    banks_client
        .process_transaction(tx)
        .await
        .expect("USER_ADMIN permission holder should be able to reassign the user's tenant");

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get User")
        .get_user()
        .unwrap();
    assert_eq!(user.tenant_pk, tenant_1_pubkey);

    let tenant_1 = get_account_data(&mut banks_client, tenant_1_pubkey)
        .await
        .expect("Unable to get Tenant")
        .get_tenant()
        .unwrap();
    let tenant_2 = get_account_data(&mut banks_client, tenant_2_pubkey)
        .await
        .expect("Unable to get Tenant")
        .get_tenant()
        .unwrap();
    assert_eq!(tenant_1.reference_count, 1);
    assert_eq!(tenant_2.reference_count, 0);

    println!("✅ Tenant reassignment via USER_ADMIN Permission account succeeded");
    /*****************************************************************************************************************************************************/
    println!("🟢 11. Testing User deletion (atomic)...");
    // DeleteUser is atomic: deallocates resources + closes the account in one call.
    let user_before_delete = get_account_data(&mut banks_client, user_pubkey)
        .await
        .expect("Unable to get Account")
        .get_user()
        .unwrap();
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
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
            AccountMeta::new(user_before_delete.tenant_pk, false),
            AccountMeta::new(user_before_delete.owner, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey).await;
    assert_eq!(user, None);

    println!("✅ User deleted successfully");

    println!("🟢🟢🟢  End test_user  🟢🟢🟢");
}

#[tokio::test]
async fn test_user_create_tenant_allowlist_validation() {
    let (mut banks_client, payer, program_id, globalstate_pubkey, globalconfig_pubkey) =
        setup_program_with_globalconfig().await;

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    println!("🟢  Start test_user_create_tenant_allowlist_validation");

    let (vrf_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::VrfIds);
    let (user_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (multicast_publisher_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);

    // --- Common infrastructure setup ---

    // Create location
    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (location_pubkey, _) = get_location_pda(&program_id, globalstate_account.account_index + 1);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateLocation(location::create::LocationCreateArgs {
            code: "la".to_string(),
            name: "Los Angeles".to_string(),
            country: "us".to_string(),
            lat: 1.234,
            lng: 4.567,
            loc_id: 0,
        }),
        vec![
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Create exchange
    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (exchange_pubkey, _) = get_exchange_pda(&program_id, globalstate_account.account_index + 1);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateExchange(exchange::create::ExchangeCreateArgs {
            code: "la".to_string(),
            name: "Los Angeles".to_string(),
            lat: 1.234,
            lng: 4.567,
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

    // Create contributor
    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (contributor_pubkey, _) =
        get_contributor_pda(&program_id, globalstate_account.account_index + 1);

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

    // Create device (atomic create+activate via onchain allocation)
    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, globalstate_account.account_index + 1);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(device::create::DeviceCreateArgs {
            code: "la".to_string(),
            device_type: DeviceType::Hybrid,
            public_ip: [100, 0, 0, 1].into(),
            dz_prefixes: "100.1.0.0/23".parse().unwrap(),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "mgmt".to_string(),
            desired_status: Some(DeviceDesiredStatus::Activated),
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
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
        ],
        &payer,
    )
    .await;

    // Update device max_users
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

    // Create tenant_a
    let tenant_a_code = "tenant-a";
    let (tenant_a_pubkey, _) = get_tenant_pda(&program_id, tenant_a_code);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateTenant(TenantCreateArgs {
            code: tenant_a_code.to_string(),
            administrator: payer.pubkey(),
            token_account: None,
            metro_routing: true,
            route_liveness: false,
        }),
        vec![
            AccountMeta::new(tenant_a_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(vrf_ids_pda, false),
        ],
        &payer,
    )
    .await;

    // Create tenant_b
    let tenant_b_code = "tenant-b";
    let (tenant_b_pubkey, _) = get_tenant_pda(&program_id, tenant_b_code);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateTenant(TenantCreateArgs {
            code: tenant_b_code.to_string(),
            administrator: Pubkey::new_unique(),
            token_account: None,
            metro_routing: true,
            route_liveness: false,
        }),
        vec![
            AccountMeta::new(tenant_b_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(vrf_ids_pda, false),
        ],
        &payer,
    )
    .await;

    // ==========================================
    // Scenario 1: Access pass with no tenant, user creation with tenant
    // The access pass has tenant_allowlist = [Pubkey::default()] (empty/no tenant).
    // Creating a user that specifies a tenant should fail.
    // ==========================================
    println!("🟢 Scenario 1: Access pass without tenant, user specifies tenant...");

    let user_ip_1 = [100, 0, 0, 1].into();
    let (accesspass_1_pubkey, _) = get_accesspass_pda(&program_id, &user_ip_1, &payer.pubkey());

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
            accesspass_type: AccessPassType::Prepaid,
            client_ip: user_ip_1,
            last_access_epoch: 9999,
            allow_multiple_ip: false,
            max_unicast_users: 1,
            max_public_multicast_users: 1,
            private_group_users: 0,
        }),
        vec![
            AccountMeta::new(accesspass_1_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
        ],
        &payer,
    )
    .await;

    let (user_1_pubkey, _) = get_user_pda(&program_id, &user_ip_1, UserType::IBRL);

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
            client_ip: user_ip_1,
            user_type: UserType::IBRL,
            cyoa_type: UserCYOA::GREOverDIA,
            tunnel_endpoint: std::net::Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            ip_proof: None,
        }),
        vec![
            AccountMeta::new(user_1_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(accesspass_1_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(multicast_publisher_block_pda, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
            AccountMeta::new(tenant_a_pubkey, false),
        ],
        &payer,
    )
    .await;

    assert!(result.is_err());
    let error_string = format!("{:?}", result.unwrap_err());
    assert!(
        error_string.contains("Custom(79)"),
        "Expected TenantNotInAccessPassAllowlist error (Custom(79)), got: {}",
        error_string
    );

    println!("✅ Scenario 1 passed: correctly rejected tenant when access pass has no tenant");

    // ==========================================
    // Scenario 2: Access pass with tenant_a, user creation with tenant_b
    // The access pass has tenant_allowlist = [tenant_a_pubkey].
    // Creating a user that specifies tenant_b should fail.
    // ==========================================
    println!("🟢 Scenario 2: Access pass with tenant_a, user specifies tenant_b...");

    let user_ip_2 = [100, 0, 0, 2].into();
    let (accesspass_2_pubkey, _) = get_accesspass_pda(&program_id, &user_ip_2, &payer.pubkey());

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
            accesspass_type: AccessPassType::Prepaid,
            client_ip: user_ip_2,
            last_access_epoch: 9999,
            allow_multiple_ip: false,
            max_unicast_users: 1,
            max_public_multicast_users: 1,
            private_group_users: 0,
        }),
        vec![
            AccountMeta::new(accesspass_2_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
            AccountMeta::new(Pubkey::default(), false),
            AccountMeta::new(tenant_a_pubkey, false),
        ],
        &payer,
    )
    .await;

    let (user_2_pubkey, _) = get_user_pda(&program_id, &user_ip_2, UserType::IBRL);

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
            client_ip: user_ip_2,
            user_type: UserType::IBRL,
            cyoa_type: UserCYOA::GREOverDIA,
            tunnel_endpoint: std::net::Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            ip_proof: None,
        }),
        vec![
            AccountMeta::new(user_2_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(accesspass_2_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(multicast_publisher_block_pda, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
            AccountMeta::new(tenant_b_pubkey, false),
        ],
        &payer,
    )
    .await;

    assert!(result.is_err());
    let error_string = format!("{:?}", result.unwrap_err());
    assert!(
        error_string.contains("Custom(79)"),
        "Expected TenantNotInAccessPassAllowlist error (Custom(79)), got: {}",
        error_string
    );

    println!("✅ Scenario 2 passed: correctly rejected mismatched tenant");
    println!("🟢🟢🟢  End test_user_create_tenant_allowlist_validation  🟢🟢🟢");
}

/// Helper: set up global state, config, location, exchange, contributor, device (activated),
/// access pass, user (activated). Returns the keys needed for delete tests.
#[allow(clippy::type_complexity)]
async fn setup_activated_user() -> (BanksClient, Keypair, Pubkey, Pubkey, Pubkey, Pubkey, Pubkey) {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;

    let (program_config_pubkey, _) = get_program_config_pda(&program_id);
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::InitGlobalState(),
        vec![
            AccountMeta::new(program_config_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let (config_pubkey, _) = get_globalconfig_pda(&program_id);
    let (device_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DeviceTunnelBlock);
    let (user_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (multicastgroup_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock);
    let (link_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::LinkIds);
    let (segment_routing_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::SegmentRoutingIds);
    let (multicast_publisher_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);
    let (vrf_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::VrfIds);
    let (admin_group_bits_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::AdminGroupBits);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetGlobalConfig(SetGlobalConfigArgs {
            local_asn: 65000,
            remote_asn: 65001,
            device_tunnel_block: "10.0.0.0/24".parse().unwrap(),
            user_tunnel_block: "169.254.0.0/24".parse().unwrap(),
            multicastgroup_block: "224.0.0.0/24".parse().unwrap(),
            multicast_publisher_block: "232.0.0.0/24".parse().unwrap(),
            next_bgp_community: None,
        }),
        vec![
            AccountMeta::new(config_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(device_tunnel_block_pda, false),
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(multicastgroup_block_pda, false),
            AccountMeta::new(link_ids_pda, false),
            AccountMeta::new(segment_routing_ids_pda, false),
            AccountMeta::new(multicast_publisher_block_pda, false),
            AccountMeta::new(vrf_ids_pda, false),
            AccountMeta::new(admin_group_bits_pda, false),
        ],
        &payer,
    )
    .await;

    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (location_pubkey, _) = get_location_pda(&program_id, globalstate_account.account_index + 1);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateLocation(location::create::LocationCreateArgs {
            code: "la".to_string(),
            name: "Los Angeles".to_string(),
            country: "us".to_string(),
            lat: 1.234,
            lng: 4.567,
            loc_id: 0,
        }),
        vec![
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (exchange_pubkey, _) = get_exchange_pda(&program_id, globalstate_account.account_index + 1);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateExchange(exchange::create::ExchangeCreateArgs {
            code: "la".to_string(),
            name: "Los Angeles".to_string(),
            lat: 1.234,
            lng: 4.567,
            reserved: 0,
        }),
        vec![
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(config_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (contributor_pubkey, _) =
        get_contributor_pda(&program_id, globalstate_account.account_index + 1);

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

    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, globalstate_account.account_index + 1);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(device::create::DeviceCreateArgs {
            code: "la".to_string(),
            device_type: DeviceType::Hybrid,
            public_ip: [100, 0, 0, 1].into(),
            dz_prefixes: "100.1.0.0/23".parse().unwrap(),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "mgmt".to_string(),
            desired_status: Some(DeviceDesiredStatus::Activated),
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

    let user_ip = [100, 0, 0, 1].into();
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

    let (user_pubkey, _) = get_user_pda(&program_id, &user_ip, UserType::IBRL);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
            client_ip: user_ip,
            user_type: UserType::IBRL,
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

    (
        banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        user_pubkey,
        accesspass_pubkey,
    )
}

// Note: the legacy `test_user_delete_from_pending_ban` test was removed —
// the PendingBan intermediate state is no longer reachable now that
// RequestBanUser is atomic.

#[tokio::test]
async fn test_user_delete_from_banned() {
    let (
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        user_pubkey,
        accesspass_pubkey,
    ) = setup_activated_user().await;

    let (user_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    // Atomic RequestBanUser moves the user directly to Banned.
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::RequestBanUser(UserRequestBanArgs {
            dz_prefix_count: 1,
            multicast_publisher_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .unwrap()
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Banned);

    // Atomic DeleteUser closes the account from Banned status.
    let user_owner = user.owner;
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
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
            AccountMeta::new(user_owner, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey).await;
    assert_eq!(user, None);
}

/// Epoch expiry is deprecated: CheckUserAccessPass no longer demotes a unicast user
/// to OutOfCredits when its access pass has last_access_epoch = 0. The user stays
/// Activated, and DeleteUser still closes the account.
#[tokio::test]
async fn test_user_check_access_pass_expired_epoch_stays_activated_and_delete() {
    let (
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        user_pubkey,
        accesspass_pubkey,
    ) = setup_activated_user().await;

    let (user_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));

    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    // Overwrite the access pass with last_access_epoch: 0 so it expires immediately
    let user_ip = [100, 0, 0, 1].into();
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

    // CheckUserAccessPass sees the expired access pass but, since epoch expiry is
    // deprecated, leaves the user Activated instead of demoting it to OutOfCredits.
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CheckUserAccessPass(check_access_pass::CheckUserAccessPassArgs {}),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .unwrap()
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);

    let user_owner = user.owner;

    // Atomic DeleteUser succeeds and closes the account.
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
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
            AccountMeta::new(user_owner, false),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey).await;
    assert_eq!(user, None);
}

/// Re-running CreateIbrlUser with the same arguments is a no-op: it succeeds and changes nothing, so a
/// client that missed the first confirmation can retry safely.
#[tokio::test]
async fn test_user_create_rerun_is_noop() {
    let (
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        user_pubkey,
        accesspass_pubkey,
    ) = setup_activated_user().await;

    let user_before = get_account_data(&mut banks_client, user_pubkey)
        .await
        .unwrap()
        .get_user()
        .unwrap();
    let device_before = get_device(&mut banks_client, device_pubkey).await.unwrap();
    let pass_before = get_account_data(&mut banks_client, accesspass_pubkey)
        .await
        .unwrap()
        .get_accesspass()
        .unwrap();

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
            client_ip: [100, 0, 0, 1].into(),
            user_type: UserType::IBRL,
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
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock).0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0))
                    .0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(
                    &program_id,
                    ResourceType::DzPrefixBlock(device_pubkey, 0),
                )
                .0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    let user_after = get_account_data(&mut banks_client, user_pubkey)
        .await
        .unwrap()
        .get_user()
        .unwrap();
    let device_after = get_device(&mut banks_client, device_pubkey).await.unwrap();
    let pass_after = get_account_data(&mut banks_client, accesspass_pubkey)
        .await
        .unwrap()
        .get_accesspass()
        .unwrap();
    assert_eq!(user_after, user_before);
    assert_eq!(device_after, device_before);
    assert_eq!(pass_after, pass_before);
}

/// A re-run that names a different device must error: success would leave the caller believing it
/// connected to the new device while the user still points at the old one.
#[tokio::test]
async fn test_user_create_existing_different_device_rejected() {
    let (
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        user_pubkey,
        accesspass_pubkey,
    ) = setup_activated_user().await;

    // A second activated device, reusing the contributor/location/exchange the setup created at
    // account indices 1-3.
    let (location_pubkey, _) = get_location_pda(&program_id, 1);
    let (exchange_pubkey, _) = get_exchange_pda(&program_id, 2);
    let (contributor_pubkey, _) = get_contributor_pda(&program_id, 3);
    let (config_pubkey, _) = get_globalconfig_pda(&program_id);
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device2_pubkey, _) = get_device_pda(&program_id, gs.account_index + 1);
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(device::create::DeviceCreateArgs {
            code: "la2".to_string(),
            device_type: DeviceType::Hybrid,
            public_ip: [100, 0, 0, 2].into(),
            dz_prefixes: "100.2.0.0/23".parse().unwrap(),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "mgmt".to_string(),
            desired_status: Some(DeviceDesiredStatus::Activated),
            resource_count: 2,
            agent_ip: std::net::Ipv4Addr::UNSPECIFIED,
        }),
        vec![
            AccountMeta::new(device2_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(config_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device2_pubkey, 0))
                    .0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(
                    &program_id,
                    ResourceType::DzPrefixBlock(device2_pubkey, 0),
                )
                .0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    let err = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
            client_ip: [100, 0, 0, 1].into(),
            user_type: UserType::IBRL,
            cyoa_type: UserCYOA::GREOverDIA,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            ip_proof: None,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device2_pubkey, false),
            AccountMeta::new(accesspass_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock).0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device2_pubkey, 0))
                    .0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(
                    &program_id,
                    ResourceType::DzPrefixBlock(device2_pubkey, 0),
                )
                .0,
                false,
            ),
        ],
        &payer,
    )
    .await
    .unwrap_err();
    match err {
        BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::AccountAlreadyInitialized,
        )) => {}
        other => panic!("expected AccountAlreadyInitialized, got {other:?}"),
    }

    // The user still points at the original device.
    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .unwrap()
        .get_user()
        .unwrap();
    assert_eq!(user.device_pk, device_pubkey);
}

/// A re-run naming a different tenant must error: tenant selects the VRF, so a silent no-op
/// would leave the caller believing the user moved.
#[tokio::test]
async fn test_user_create_existing_different_tenant_rejected() {
    let (
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        user_pubkey,
        accesspass_pubkey,
    ) = setup_activated_user().await;

    let (vrf_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::VrfIds);
    let (tenant_pubkey, _) = get_tenant_pda(&program_id, "tenant1");
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateTenant(TenantCreateArgs {
            code: "tenant1".to_string(),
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

    // The user was created without a tenant, so naming one is a different request.
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    let err = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
            client_ip: [100, 0, 0, 1].into(),
            user_type: UserType::IBRL,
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
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock).0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0))
                    .0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(
                    &program_id,
                    ResourceType::DzPrefixBlock(device_pubkey, 0),
                )
                .0,
                false,
            ),
            AccountMeta::new(tenant_pubkey, false),
        ],
        &payer,
    )
    .await
    .unwrap_err();
    match err {
        BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::AccountAlreadyInitialized,
        )) => {}
        other => panic!("expected AccountAlreadyInitialized, got {other:?}"),
    }

    // The user still has no tenant.
    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .unwrap()
        .get_user()
        .unwrap();
    assert_eq!(user.tenant_pk, Pubkey::default());
}

/// A second buyer with their own pass at the same client IP hits the first buyer's user account.
/// That must error rather than succeed for an account they do not own.
#[tokio::test]
async fn test_user_create_existing_different_owner_rejected() {
    let (
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        user_pubkey,
        _accesspass_pubkey,
    ) = setup_activated_user().await;

    let payer_b = Keypair::new();
    transfer(&mut banks_client, &payer, &payer_b.pubkey(), 10_000_000_000).await;

    // B's own pass for the same client IP.
    let user_ip: Ipv4Addr = [100, 0, 0, 1].into();
    let (accesspass_b, _) = get_accesspass_pda(&program_id, &user_ip, &payer_b.pubkey());
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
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
            AccountMeta::new(accesspass_b, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(payer_b.pubkey(), false),
        ],
        &payer,
    )
    .await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    let err = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
            client_ip: user_ip,
            user_type: UserType::IBRL,
            cyoa_type: UserCYOA::GREOverDIA,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            ip_proof: None,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(accesspass_b, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock).0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0))
                    .0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(
                    &program_id,
                    ResourceType::DzPrefixBlock(device_pubkey, 0),
                )
                .0,
                false,
            ),
        ],
        &payer_b,
    )
    .await
    .unwrap_err();
    match err {
        BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::AccountAlreadyInitialized,
        )) => {}
        other => panic!("expected AccountAlreadyInitialized, got {other:?}"),
    }

    // Creation accepts only the per-IP address.
    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (old_user_pubkey, _) = get_user_old_pda(&program_id, gs.account_index + 1);
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    let err = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
            client_ip: user_ip,
            user_type: UserType::IBRL,
            cyoa_type: UserCYOA::GREOverDIA,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            ip_proof: None,
        }),
        vec![
            AccountMeta::new(old_user_pubkey, false),
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(accesspass_b, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock).0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0))
                    .0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(
                    &program_id,
                    ResourceType::DzPrefixBlock(device_pubkey, 0),
                )
                .0,
                false,
            ),
        ],
        &payer_b,
    )
    .await
    .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::InvalidUserPubkey);
    assert!(account_is_closed(&mut banks_client, old_user_pubkey).await);

    // The user still belongs to the original owner.
    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .unwrap()
        .get_user()
        .unwrap();
    assert_eq!(user.owner, payer.pubkey());
}

/// A re-run must not fail on a device that filled up after the first create: the exists check
/// returns before the capacity gates.
#[tokio::test]
async fn test_user_create_rerun_succeeds_on_full_device() {
    let (
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        user_pubkey,
        accesspass_pubkey,
    ) = setup_activated_user().await;

    // Shrink the device cap to exactly its current occupancy.
    let (location_pubkey, _) = get_location_pda(&program_id, 1);
    let (contributor_pubkey, _) = get_contributor_pda(&program_id, 3);
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            max_users: Some(1),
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
    let device = get_device(&mut banks_client, device_pubkey).await.unwrap();
    assert_eq!(device.max_users, 1);
    assert_eq!(device.users_count, 1);

    // Full for a new user, but a retry of the existing one still succeeds.
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
            client_ip: [100, 0, 0, 1].into(),
            user_type: UserType::IBRL,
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
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock).0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0))
                    .0,
                false,
            ),
            AccountMeta::new(
                get_resource_extension_pda(
                    &program_id,
                    ResourceType::DzPrefixBlock(device_pubkey, 0),
                )
                .0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    let user = get_account_data(&mut banks_client, user_pubkey)
        .await
        .unwrap()
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
}

/// A re-run against a banned user fails fast with InvalidStatus: a ban is terminal, so a no-op
/// success would leave the caller polling a user that never activates.
#[tokio::test]
async fn test_user_create_rerun_on_banned_user_rejected() {
    let (
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        device_pubkey,
        user_pubkey,
        accesspass_pubkey,
    ) = setup_activated_user().await;

    let (user_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::RequestBanUser(UserRequestBanArgs {
            dz_prefix_count: 1,
            multicast_publisher_count: 0,
        }),
        vec![
            AccountMeta::new(user_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
        ],
        &payer,
    )
    .await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    let err = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
            client_ip: [100, 0, 0, 1].into(),
            user_type: UserType::IBRL,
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
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock).0,
                false,
            ),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
        ],
        &payer,
    )
    .await
    .unwrap_err();
    match err {
        BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::Custom(7),
        )) => {}
        other => panic!("expected InvalidStatus (Custom(7)), got {other:?}"),
    }
}
