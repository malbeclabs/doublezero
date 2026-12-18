use doublezero_serviceability::{
    entrypoint::*,
    instructions::*,
    pda::*,
    processors::{
        accesspass::set::SetAccessPassArgs,
        contributor::create::ContributorCreateArgs,
        device::{create::*, delete::*, sethealth::DeviceSetHealthArgs, update::*},
        user::create::UserCreateIbrlArgs,
        *,
    },
    resource::ResourceType,
    state::{
        accesspass::AccessPassType,
        accounttype::AccountType,
        contributor::ContributorStatus,
        device::*,
        resource_extension::ResourceExtensionBorrowed,
        user::{UserCYOA, UserType},
    },
};
use globalconfig::set::SetGlobalConfigArgs;
use solana_program_test::*;
use solana_sdk::{
    hash::Hash,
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
async fn test_device() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;

    /***********************************************************************************************************************************/
    println!("🟢  Start test_device");
    let (program_config_pubkey, _) = get_program_config_pda(&program_id);
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);

    /***********************************************************************************************************************************/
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

    /***********************************************************************************************************************************/
    println!("🟢 2. Set GlobalConfig...");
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
            device_tunnel_block: "10.0.0.0/24".parse().unwrap(), // Private tunnel block
            user_tunnel_block: "169.254.0.0/24".parse().unwrap(), // Link-local tunnel block
            multicastgroup_block: "224.0.0.0/16".parse().unwrap(), // Multicast block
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
    println!("🟢 3. Create Location...");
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
    println!("🟢 4. Create Exchange...");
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
    assert_eq!(contributor.reference_count, 0);
    assert_eq!(contributor.status, ContributorStatus::Activated);

    println!("✅ Contributor initialized successfully",);
    /***********************************************************************************************************************************/
    // Device _la
    println!("🟢 6. Create Device...");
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
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "la".to_string(),
            device_type: DeviceType::Hybrid,
            public_ip: [8, 8, 8, 8].into(), // Global public IP
            dz_prefixes: "110.1.0.0/23".parse().unwrap(), // Global prefix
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

    let device = get_account_data(&mut banks_client, device_pubkey)
        .await
        .expect("Unable to get Account")
        .get_device()
        .unwrap();
    assert_eq!(device.account_type, AccountType::Device);
    assert_eq!(device.code, "la".to_string());
    assert_eq!(device.status, DeviceStatus::Activated);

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

    // check reference counts
    let contributor = get_account_data(&mut banks_client, contributor_pubkey)
        .await
        .expect("Unable to get Account")
        .get_contributor()
        .unwrap();
    assert_eq!(contributor.reference_count, 1);
    //check reference counts
    let location = get_account_data(&mut banks_client, location_pubkey)
        .await
        .expect("Unable to get Account")
        .get_location()
        .unwrap();
    assert_eq!(location.reference_count, 1);
    //check reference counts
    let exchange = get_account_data(&mut banks_client, exchange_pubkey)
        .await
        .expect("Unable to get Account")
        .get_exchange()
        .unwrap();
    assert_eq!(exchange.reference_count, 1);

    println!("✅ Device initialized and activated successfully",);
    /*****************************************************************************************************************************************************/
    println!("🟢 8. Set DesiredStatus to Activated...");
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            desired_status: Some(DeviceDesiredStatus::Activated),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let device_la = get_account_data(&mut banks_client, device_pubkey)
        .await
        .expect("Unable to get Account")
        .get_device()
        .unwrap();
    assert_eq!(device_la.desired_status, DeviceDesiredStatus::Activated);
    assert_eq!(device_la.device_health, DeviceHealth::ReadyForUsers);
    assert_eq!(device_la.status, DeviceStatus::Activated);

    println!("✅ Device updated");
    /*****************************************************************************************************************************************************/
    println!("🟢 7. Set Device Health to ReadyForLinks...");

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetDeviceHealth(DeviceSetHealthArgs {
            health: DeviceHealth::ReadyForLinks,
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let device = get_account_data(&mut banks_client, device_pubkey)
        .await
        .expect("Unable to get Account")
        .get_device()
        .unwrap();
    assert_eq!(device.account_type, AccountType::Device);
    assert_eq!(device.device_health, DeviceHealth::ReadyForLinks);
    assert_eq!(device.status, DeviceStatus::Activated);

    println!("✅ Device ReadyForLinks");
    /*****************************************************************************************************************************************************/
    println!("🟢 7. Set Device Health to ReadyForUsers...");

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetDeviceHealth(DeviceSetHealthArgs {
            health: DeviceHealth::ReadyForUsers,
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let device = get_account_data(&mut banks_client, device_pubkey)
        .await
        .expect("Unable to get Account")
        .get_device()
        .unwrap();
    assert_eq!(device.account_type, AccountType::Device);
    assert_eq!(device.device_health, DeviceHealth::ReadyForUsers);
    assert_eq!(device.status, DeviceStatus::Activated);

    println!("✅ Device activated");
    /*****************************************************************************************************************************************************/
    println!("🟢 8. Update Device...");
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            code: Some("LA2".to_string()),
            device_type: Some(DeviceType::Hybrid),
            contributor_pk: None,
            public_ip: Some([8, 8, 8, 8].into()), // Global public IP
            dz_prefixes: Some("110.1.0.0/23".parse().unwrap()),
            metrics_publisher_pk: Some(Pubkey::default()),
            mgmt_vrf: Some("mgmt".to_string()),
            max_users: None,
            users_count: None,
            status: None,
            desired_status: Some(DeviceDesiredStatus::Activated),
            resource_count: 2,
            reference_count: None,
            max_unicast_users: None,
            max_multicast_subscribers: None,
            unicast_users_count: None,

            max_multicast_publishers: None,
            multicast_subscribers_count: None,
            multicast_publishers_count: None,
            agent_ip: None,
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(location_pubkey, false),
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
    assert_eq!(device_la.code, "la2".to_string());
    assert_eq!(device_la.public_ip.to_string(), "8.8.8.8");
    assert_eq!(device_la.status, DeviceStatus::Activated);

    println!("✅ Device updated");
    /*****************************************************************************************************************************************************/
    println!("🟢 9. Update Device - Drained...");
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            status: Some(DeviceStatus::Drained),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let device_la = get_account_data(&mut banks_client, device_pubkey)
        .await
        .expect("Unable to get Account")
        .get_device()
        .unwrap();
    assert_eq!(device_la.status, DeviceStatus::Drained);

    println!("✅ Device updated to Drained");
    /*****************************************************************************************************************************************************/
    println!("🟢 10. Update Device - Activated...");
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            status: Some(DeviceStatus::Activated),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let device_la = get_account_data(&mut banks_client, device_pubkey)
        .await
        .expect("Unable to get Account")
        .get_device()
        .unwrap();

    assert_eq!(device_la.device_health, DeviceHealth::ReadyForUsers);
    assert_eq!(device_la.status, DeviceStatus::Activated);

    println!("✅ Device updated to Activated");
    /*****************************************************************************************************************************************************/
    println!("🟢 10b. Drain Device before deletion...");
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            status: Some(DeviceStatus::Drained),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let device_la = get_account_data(&mut banks_client, device_pubkey)
        .await
        .expect("Unable to get Account")
        .get_device()
        .unwrap();
    assert_eq!(device_la.status, DeviceStatus::Drained);

    println!("✅ Device drained");
    // Note: atomic DeleteDevice + account close is covered by
    // test_delete_device_atomic_close.
    println!("🟢🟢🟢  End test_device  🟢🟢🟢");
}

#[tokio::test]
async fn test_device_update_metrics_publisher_by_foundation_allowlist_account() {
    let (
        mut banks_client,
        payer,
        program_id,
        _globalstate_pubkey,
        location_pubkey,
        exchange_pubkey,
        contributor_pubkey,
    ) = setup_program_with_location_and_exchange().await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;

    // Create device
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    assert_eq!(globalstate_account.account_index, 3);
    let (device_pubkey, _) = get_device_pda(&program_id, globalstate_account.account_index + 1);
    let (config_pubkey, _) = get_globalconfig_pda(&program_id);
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
            dz_prefixes: "110.1.0.0/23".parse().unwrap(),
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
    let device = get_account_data(&mut banks_client, device_pubkey)
        .await
        .unwrap()
        .get_device()
        .unwrap();
    assert_eq!(device.account_type, AccountType::Device);
    assert_eq!(device.code, "la".to_string());
    assert_eq!(device.status, DeviceStatus::Activated);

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

    // Update device metrics publisher by foundation allowlist account (payer)
    let metrics_publisher_pk = Pubkey::new_unique();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            code: None,
            device_type: None,
            contributor_pk: None,
            public_ip: None,
            dz_prefixes: None,
            metrics_publisher_pk: Some(metrics_publisher_pk),
            mgmt_vrf: None,
            max_users: None,
            users_count: None,
            status: None,
            desired_status: None,
            resource_count: 0,
            reference_count: None,
            max_unicast_users: None,
            max_multicast_subscribers: None,
            unicast_users_count: None,

            max_multicast_publishers: None,
            multicast_subscribers_count: None,
            multicast_publishers_count: None,
            agent_ip: None,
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
    let device = get_account_data(&mut banks_client, device_pubkey)
        .await
        .unwrap()
        .get_device()
        .unwrap();
    assert_eq!(device.account_type, AccountType::Device);
    assert_eq!(device.code, "la".to_string());
    assert_eq!(device.public_ip.to_string(), "100.0.0.1");
    assert_eq!(device.metrics_publisher_pk, metrics_publisher_pk);
}

#[tokio::test]
async fn test_device_update_user_counts_by_foundation() {
    let (
        mut banks_client,
        payer,
        program_id,
        _globalstate_pubkey,
        location_pubkey,
        exchange_pubkey,
        contributor_pubkey,
    ) = setup_program_with_location_and_exchange().await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;

    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, globalstate_account.account_index + 1);
    let (config_pubkey, _) = get_globalconfig_pda(&program_id);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));

    // Create device
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "la".to_string(),
            device_type: DeviceType::Hybrid,
            public_ip: [100, 0, 0, 1].into(),
            dz_prefixes: "110.1.0.0/23".parse().unwrap(),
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

    let device = get_account_data(&mut banks_client, device_pubkey)
        .await
        .unwrap()
        .get_device()
        .unwrap();
    assert_eq!(device.unicast_users_count, 0);

    // Update unicast user count via foundation
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            unicast_users_count: Some(10),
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

    let device = get_account_data(&mut banks_client, device_pubkey)
        .await
        .unwrap()
        .get_device()
        .unwrap();
    assert_eq!(device.unicast_users_count, 10);
}

#[tokio::test]
async fn test_device_update_multicast_counts_by_foundation_allowlist_account() {
    let (
        mut banks_client,
        payer,
        program_id,
        _globalstate_pubkey,
        location_pubkey,
        exchange_pubkey,
        contributor_pubkey,
    ) = setup_program_with_location_and_exchange().await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;

    // Create device
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    assert_eq!(globalstate_account.account_index, 3);
    let (device_pubkey, _) = get_device_pda(&program_id, globalstate_account.account_index + 1);
    let (config_pubkey, _) = get_globalconfig_pda(&program_id);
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
            dz_prefixes: "110.1.0.0/23".parse().unwrap(),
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

    // Update multicast counts by foundation allowlist account (payer)
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            multicast_subscribers_count: Some(3),
            multicast_publishers_count: Some(1),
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

    let device = get_account_data(&mut banks_client, device_pubkey)
        .await
        .unwrap()
        .get_device()
        .unwrap();
    assert_eq!(device.multicast_subscribers_count, 3);
    assert_eq!(device.multicast_publishers_count, 1);
}

#[tokio::test]
async fn test_device_update_multicast_counts_ignored_for_non_foundation_payer() {
    let (
        mut banks_client,
        payer,
        program_id,
        _globalstate_pubkey,
        location_pubkey,
        exchange_pubkey,
        _contributor_pubkey,
    ) = setup_program_with_location_and_exchange().await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;

    // Fund a fresh keypair that is NOT on the foundation allowlist
    let non_foundation_payer = Keypair::new();
    transfer(
        &mut banks_client,
        &payer,
        &non_foundation_payer.pubkey(),
        100_000_000,
    )
    .await;

    // Create a contributor owned by non_foundation_payer (only foundation members can call
    // CreateContributor, so we sign with payer but pass non_foundation_payer as the owner account)
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (nfp_contributor_pubkey, _) =
        get_contributor_pda(&program_id, globalstate_account.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateContributor(ContributorCreateArgs {
            code: "nfp".to_string(),
        }),
        vec![
            AccountMeta::new(nfp_contributor_pubkey, false),
            AccountMeta::new(non_foundation_payer.pubkey(), false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Create a device linked to the non-foundation-payer-owned contributor
    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, globalstate_account.account_index + 1);
    let (config_pubkey, _) = get_globalconfig_pda(&program_id);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "nfp".to_string(),
            device_type: DeviceType::Hybrid,
            public_ip: [100, 0, 0, 2].into(),
            dz_prefixes: "110.2.0.0/23".parse().unwrap(),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "mgmt".to_string(),
            desired_status: Some(DeviceDesiredStatus::Activated),
            resource_count: 2,
            agent_ip: std::net::Ipv4Addr::UNSPECIFIED,
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(nfp_contributor_pubkey, false),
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

    // Attempt to update multicast counts signed by non_foundation_payer (the contributor owner).
    // The transaction must succeed — contributor.owner check passes — but the foundation-gated
    // block is skipped, so the counts are silently unchanged.
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            multicast_subscribers_count: Some(99),
            multicast_publishers_count: Some(99),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(nfp_contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &non_foundation_payer,
    )
    .await;
    assert!(
        result.is_ok(),
        "UpdateDevice must succeed for non-foundation payer"
    );

    let device = get_account_data(&mut banks_client, device_pubkey)
        .await
        .unwrap()
        .get_device()
        .unwrap();
    assert_eq!(
        device.multicast_subscribers_count, 0,
        "multicast_subscribers_count must be unchanged for non-foundation payer"
    );
    assert_eq!(
        device.multicast_publishers_count, 0,
        "multicast_publishers_count must be unchanged for non-foundation payer"
    );
}

async fn setup_program_with_location_and_exchange(
) -> (BanksClient, Keypair, Pubkey, Pubkey, Pubkey, Pubkey, Pubkey) {
    let program_id = Pubkey::new_unique();
    let mut program_test = ProgramTest::new(
        "doublezero_serviceability",
        program_id,
        processor!(process_instruction),
    );
    program_test.set_compute_max_units(1_000_000);
    let (mut banks_client, payer, recent_blockhash) = program_test.start().await;

    // Start with a fresh program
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

    // Initialize GlobalConfig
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

    // Create Location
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

    // Create Exchange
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

    // Create Contributor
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

    (
        banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        location_pubkey,
        exchange_pubkey,
        contributor_pubkey,
    )
}

async fn wait_for_new_blockhash(banks_client: &mut BanksClient) -> Hash {
    let current_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    let mut new_blockhash = current_blockhash;
    while new_blockhash == current_blockhash {
        new_blockhash = banks_client.get_latest_blockhash().await.unwrap();
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
    }

    new_blockhash
}

#[tokio::test]
async fn test_delete_device_fails_with_reference_count_not_zero() {
    let (
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        location_pubkey,
        exchange_pubkey,
        contributor_pubkey,
    ) = setup_program_with_location_and_exchange().await;

    // Create device
    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, globalstate_account.account_index + 1);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;

    let (config_pubkey, _) = get_globalconfig_pda(&program_id);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "dev1".to_string(),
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

    let device = get_account_data(&mut banks_client, device_pubkey)
        .await
        .unwrap()
        .get_device()
        .unwrap();
    assert_eq!(device.status, DeviceStatus::Activated);
    assert_eq!(device.reference_count, 0);

    // Create access pass and user to increment device.reference_count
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
    let (user_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (multicast_publisher_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);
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

    let device = get_account_data(&mut banks_client, device_pubkey)
        .await
        .unwrap()
        .get_device()
        .unwrap();
    assert_eq!(device.reference_count, 1);

    // Drain device first (delete only allowed from Drained state)
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            status: Some(DeviceStatus::Drained),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // DeleteDevice should fail with ReferenceCountNotZero (error code 13)
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::DeleteDevice(DeviceDeleteArgs::default()),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    match result {
        Err(BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::Custom(13),
        ))) => {}
        _ => panic!(
            "Expected ReferenceCountNotZero error (Custom(13)), got {:?}",
            result
        ),
    }
}

// Note: legacy `test_device_delete_from_pending` was removed because devices no longer
// transition through Pending — onchain allocation in CreateDevice activates the device
// immediately. Legacy delete (without resource accounts) from Drained is covered by
// `test_device_delete_from_drained`.

#[tokio::test]
async fn test_device_delete_from_drained() {
    let (
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        location_pubkey,
        exchange_pubkey,
        contributor_pubkey,
    ) = setup_program_with_location_and_exchange().await;

    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, globalstate_account.account_index + 1);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;

    let (config_pubkey, _) = get_globalconfig_pda(&program_id);

    // Create device
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "dev1".to_string(),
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

    // Update max_users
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

    let device = get_account_data(&mut banks_client, device_pubkey)
        .await
        .unwrap()
        .get_device()
        .unwrap();
    assert_eq!(device.status, DeviceStatus::Activated);

    // Delete from Activated should fail (must drain first)
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::DeleteDevice(DeviceDeleteArgs::default()),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    assert!(result.is_err());
    let error_string = format!("{:?}", result.unwrap_err());
    assert!(
        error_string.contains("Custom(7)"),
        "Expected InvalidStatus (Custom(7)), got: {}",
        error_string
    );

    // Drain device
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            status: Some(DeviceStatus::Drained),
            desired_status: Some(DeviceDesiredStatus::Drained),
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

    let device = get_account_data(&mut banks_client, device_pubkey)
        .await
        .unwrap()
        .get_device()
        .unwrap();
    assert_eq!(device.status, DeviceStatus::Drained);

    // Delete from Drained should succeed
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::DeleteDevice(DeviceDeleteArgs::default()),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let device = get_account_data(&mut banks_client, device_pubkey)
        .await
        .unwrap()
        .get_device()
        .unwrap();
    assert_eq!(device.status, DeviceStatus::Deleting);
}

#[tokio::test]
async fn test_delete_device_atomic_close() {
    let (
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        location_pubkey,
        exchange_pubkey,
        contributor_pubkey,
    ) = setup_program_with_location_and_exchange().await;

    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, globalstate_account.account_index + 1);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;

    // Check initial reference counts
    let contributor = get_account_data(&mut banks_client, contributor_pubkey)
        .await
        .unwrap()
        .get_contributor()
        .unwrap();
    let initial_contributor_refcount = contributor.reference_count;
    let location = get_account_data(&mut banks_client, location_pubkey)
        .await
        .unwrap()
        .get_location()
        .unwrap();
    let initial_location_refcount = location.reference_count;
    let exchange = get_account_data(&mut banks_client, exchange_pubkey)
        .await
        .unwrap()
        .get_exchange()
        .unwrap();
    let initial_exchange_refcount = exchange.reference_count;

    let (config_pubkey, _) = get_globalconfig_pda(&program_id);

    // Create device (atomic create+activate, allocates TunnelIds + DzPrefixBlock resources)
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "dev1".to_string(),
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

    // Update max_users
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

    assert_eq!(
        get_account_data(&mut banks_client, device_pubkey)
            .await
            .unwrap()
            .get_device()
            .unwrap()
            .status,
        DeviceStatus::Activated
    );

    // Verify resource accounts exist
    assert!(get_account_data(&mut banks_client, tunnel_ids_pda)
        .await
        .is_some());
    assert!(get_account_data(&mut banks_client, dz_prefix_pda)
        .await
        .is_some());

    // Drain device (required before delete)
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            status: Some(DeviceStatus::Drained),
            desired_status: Some(DeviceDesiredStatus::Drained),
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

    // Atomic delete with resource_count: 2
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::DeleteDevice(DeviceDeleteArgs { resource_count: 2 }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
            AccountMeta::new(payer.pubkey(), false),
            AccountMeta::new(payer.pubkey(), false),
            AccountMeta::new(payer.pubkey(), false),
        ],
        &payer,
    )
    .await;

    // Device account should be closed
    assert!(
        get_account_data(&mut banks_client, device_pubkey)
            .await
            .is_none(),
        "Device account should be closed"
    );

    // Resource accounts should be closed
    assert!(
        get_account_data(&mut banks_client, tunnel_ids_pda)
            .await
            .is_none(),
        "TunnelIds resource should be closed"
    );
    assert!(
        get_account_data(&mut banks_client, dz_prefix_pda)
            .await
            .is_none(),
        "DzPrefixBlock resource should be closed"
    );

    // Reference counts should be decremented back to initial
    let contributor = get_account_data(&mut banks_client, contributor_pubkey)
        .await
        .unwrap()
        .get_contributor()
        .unwrap();
    assert_eq!(contributor.reference_count, initial_contributor_refcount);

    let location = get_account_data(&mut banks_client, location_pubkey)
        .await
        .unwrap()
        .get_location()
        .unwrap();
    assert_eq!(location.reference_count, initial_location_refcount);

    let exchange = get_account_data(&mut banks_client, exchange_pubkey)
        .await
        .unwrap()
        .get_exchange()
        .unwrap();
    assert_eq!(exchange.reference_count, initial_exchange_refcount);
}

/// The atomic delete closes only the device's own resource extensions: with the global state in
/// resource slot `slot`, it fails before closing anything. `as_contributor_owner` signs as the
/// owner of a fresh contributor who holds no admin rights; otherwise the foundation payer signs.
async fn assert_delete_device_rejects_globalstate_in_slot(as_contributor_owner: bool, slot: usize) {
    let (
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        location_pubkey,
        exchange_pubkey,
        foundation_contributor,
    ) = setup_program_with_location_and_exchange().await;
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;

    let (signer, contributor_pubkey) = if as_contributor_owner {
        let owner = Keypair::new();
        transfer(&mut banks_client, &payer, &owner.pubkey(), 10_000_000_000).await;
        let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
        let (contributor, _) = get_contributor_pda(&program_id, gs.account_index + 1);
        execute_transaction(
            &mut banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::CreateContributor(ContributorCreateArgs {
                code: "operator".to_string(),
            }),
            vec![
                AccountMeta::new(contributor, false),
                AccountMeta::new(owner.pubkey(), false),
                AccountMeta::new(globalstate_pubkey, false),
            ],
            &payer,
        )
        .await;
        (owner, contributor)
    } else {
        (payer.insecure_clone(), foundation_contributor)
    };

    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, gs.account_index + 1);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));
    let (config_pubkey, _) = get_globalconfig_pda(&program_id);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "dev1".to_string(),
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
        &signer,
    )
    .await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            status: Some(DeviceStatus::Drained),
            desired_status: Some(DeviceDesiredStatus::Drained),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &signer,
    )
    .await;

    let mut resources = [tunnel_ids_pda, dz_prefix_pda];
    resources[slot] = globalstate_pubkey;
    let watched = [
        globalstate_pubkey,
        device_pubkey,
        tunnel_ids_pda,
        dz_prefix_pda,
    ];
    let mut before = vec![];
    for key in watched {
        before.push(banks_client.get_account(key).await.unwrap());
    }

    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::DeleteDevice(DeviceDeleteArgs { resource_count: 2 }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(resources[0], false),
            AccountMeta::new(resources[1], false),
            AccountMeta::new(signer.pubkey(), false),
            AccountMeta::new(signer.pubkey(), false),
            AccountMeta::new(signer.pubkey(), false),
        ],
        &signer,
    )
    .await;

    assert_eq!(
        result.unwrap_err().unwrap(),
        TransactionError::InstructionError(0, InstructionError::InvalidSeeds)
    );
    for (key, before) in watched.iter().zip(before) {
        assert_eq!(banks_client.get_account(*key).await.unwrap(), before);
    }
}

#[tokio::test]
async fn test_delete_device_rejects_globalstate_as_tunnel_ids() {
    assert_delete_device_rejects_globalstate_in_slot(false, 0).await;
}

#[tokio::test]
async fn test_delete_device_rejects_globalstate_as_tunnel_ids_from_contributor_owner() {
    assert_delete_device_rejects_globalstate_in_slot(true, 0).await;
}

#[tokio::test]
async fn test_delete_device_rejects_globalstate_as_dz_prefix_block_from_contributor_owner() {
    assert_delete_device_rejects_globalstate_in_slot(true, 1).await;
}

/// A drained device with one dz_prefix, created and paid for by the foundation payer for a
/// contributor whose owner (`operator`) holds no admin rights. The payer is the device owner and
/// the stored owner of both resource accounts.
struct DrainedOperatorDevice {
    banks_client: BanksClient,
    payer: Keypair,
    operator: Keypair,
    program_id: Pubkey,
    recent_blockhash: Hash,
    globalstate: Pubkey,
    location: Pubkey,
    exchange: Pubkey,
    contributor: Pubkey,
    device: Pubkey,
    tunnel_ids: Pubkey,
    dz_prefix_block: Pubkey,
}

impl DrainedOperatorDevice {
    async fn setup() -> Self {
        Self::setup_with_dz_prefixes("100.1.0.0/23").await
    }

    /// The same device with `dz_prefixes`, one DzPrefixBlock each.
    async fn setup_with_dz_prefixes(dz_prefixes: &str) -> Self {
        let dz_prefixes: doublezero_program_common::types::NetworkV4List =
            dz_prefixes.parse().unwrap();
        let (
            mut banks_client,
            payer,
            program_id,
            globalstate,
            location,
            exchange,
            _foundation_contributor,
        ) = setup_program_with_location_and_exchange().await;
        let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;

        let operator = Keypair::new();
        transfer(
            &mut banks_client,
            &payer,
            &operator.pubkey(),
            10_000_000_000,
        )
        .await;
        let gs = get_globalstate(&mut banks_client, globalstate).await;
        let (contributor, _) = get_contributor_pda(&program_id, gs.account_index + 1);
        execute_transaction(
            &mut banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::CreateContributor(ContributorCreateArgs {
                code: "operator".to_string(),
            }),
            vec![
                AccountMeta::new(contributor, false),
                AccountMeta::new(operator.pubkey(), false),
                AccountMeta::new(globalstate, false),
            ],
            &payer,
        )
        .await;

        let gs = get_globalstate(&mut banks_client, globalstate).await;
        let (device, _) = get_device_pda(&program_id, gs.account_index + 1);
        let (tunnel_ids, _, _) =
            get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device, 0));
        let dz_prefix_block_pdas: Vec<Pubkey> = (0..dz_prefixes.len())
            .map(|i| {
                get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device, i)).0
            })
            .collect();
        let dz_prefix_block = dz_prefix_block_pdas[0];
        let (config_pubkey, _) = get_globalconfig_pda(&program_id);

        execute_transaction(
            &mut banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
                code: "dev1".to_string(),
                device_type: DeviceType::Hybrid,
                public_ip: [100, 0, 0, 1].into(),
                dz_prefixes: dz_prefixes.clone(),
                metrics_publisher_pk: Pubkey::default(),
                mgmt_vrf: "mgmt".to_string(),
                desired_status: Some(DeviceDesiredStatus::Activated),
                resource_count: dz_prefixes.len() as u8 + 1,
                agent_ip: std::net::Ipv4Addr::UNSPECIFIED,
            }),
            [
                vec![
                    AccountMeta::new(device, false),
                    AccountMeta::new(contributor, false),
                    AccountMeta::new(location, false),
                    AccountMeta::new(exchange, false),
                    AccountMeta::new(globalstate, false),
                    AccountMeta::new(config_pubkey, false),
                    AccountMeta::new(tunnel_ids, false),
                ],
                dz_prefix_block_pdas
                    .iter()
                    .map(|pk| AccountMeta::new(*pk, false))
                    .collect(),
            ]
            .concat(),
            &payer,
        )
        .await;
        execute_transaction(
            &mut banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
                status: Some(DeviceStatus::Drained),
                desired_status: Some(DeviceDesiredStatus::Drained),
                ..DeviceUpdateArgs::default()
            }),
            vec![
                AccountMeta::new(device, false),
                AccountMeta::new(contributor, false),
                AccountMeta::new(location, false),
                AccountMeta::new(location, false),
                AccountMeta::new(globalstate, false),
            ],
            &operator,
        )
        .await;

        Self {
            banks_client,
            payer,
            operator,
            program_id,
            recent_blockhash,
            globalstate,
            location,
            exchange,
            contributor,
            device,
            tunnel_ids,
            dz_prefix_block,
        }
    }

    /// The operator deletes the device atomically, closing `resources` and refunding each one to
    /// the matching entry of `refunds`.
    async fn delete(
        &mut self,
        resources: &[Pubkey],
        refunds: &[Pubkey],
    ) -> Result<(), BanksClientError> {
        let mut accounts = vec![
            AccountMeta::new(self.device, false),
            AccountMeta::new(self.contributor, false),
            AccountMeta::new(self.globalstate, false),
            AccountMeta::new(self.location, false),
            AccountMeta::new(self.exchange, false),
        ];
        accounts.extend(resources.iter().map(|pk| AccountMeta::new(*pk, false)));
        accounts.extend(refunds.iter().map(|pk| AccountMeta::new(*pk, false)));
        accounts.push(AccountMeta::new(self.payer.pubkey(), false));
        try_execute_transaction(
            &mut self.banks_client,
            self.recent_blockhash,
            self.program_id,
            DoubleZeroInstruction::DeleteDevice(DeviceDeleteArgs {
                resource_count: resources.len() as u8,
            }),
            accounts,
            &self.operator,
        )
        .await
    }

    async fn snapshot(&mut self) -> Vec<Option<solana_sdk::account::Account>> {
        let mut out = vec![];
        for key in [self.device, self.tunnel_ids, self.dz_prefix_block] {
            out.push(self.banks_client.get_account(key).await.unwrap());
        }
        out
    }
}

#[tokio::test]
async fn test_delete_device_rejects_missing_dz_prefix_block() {
    let mut t = DrainedOperatorDevice::setup().await;
    let before = t.snapshot().await;
    let payer = t.payer.pubkey();

    let result = t.delete(&[t.tunnel_ids], &[payer]).await;

    assert_eq!(
        result.unwrap_err().unwrap(),
        TransactionError::InstructionError(
            0,
            InstructionError::Custom(65) // InvalidArgument
        )
    );
    assert_eq!(t.snapshot().await, before);
}

#[tokio::test]
async fn test_delete_device_rejects_refund_to_another_account() {
    let mut t = DrainedOperatorDevice::setup().await;
    let before = t.snapshot().await;
    let (payer, operator) = (t.payer.pubkey(), t.operator.pubkey());

    // The payer funded both resources, so the operator cannot take either refund.
    for refunds in [[operator, payer], [payer, operator]] {
        let result = t.delete(&[t.tunnel_ids, t.dz_prefix_block], &refunds).await;
        assert_eq!(
            result.unwrap_err().unwrap(),
            TransactionError::InstructionError(
                0,
                InstructionError::Custom(1) // InvalidOwnerPubkey
            )
        );
    }
    assert_eq!(t.snapshot().await, before);
}

#[tokio::test]
async fn test_delete_device_refunds_resource_owner() {
    let mut t = DrainedOperatorDevice::setup().await;
    let payer = t.payer.pubkey();
    let before = t.snapshot().await;
    let rent: u64 = before.iter().map(|a| a.as_ref().unwrap().lamports).sum();
    let payer_before = t.banks_client.get_balance(payer).await.unwrap();

    t.delete(&[t.tunnel_ids, t.dz_prefix_block], &[payer, payer])
        .await
        .unwrap();

    assert_eq!(t.snapshot().await, vec![None, None, None]);
    // The operator signed and paid the fee, so the payer gets back exactly the rent it funded.
    assert_eq!(
        t.banks_client.get_balance(payer).await.unwrap(),
        payer_before + rent
    );
}

#[tokio::test]
async fn test_delete_device_refunds_resource_owner_after_operator_rebuilds_dz_prefix_block() {
    let mut t = DrainedOperatorDevice::setup().await;
    let payer = t.payer.pubkey();
    let (globalconfig, _) = get_globalconfig_pda(&t.program_id);

    // The operator moves the device to another dz_prefix, which rebuilds the DzPrefixBlock that
    // the payer funded. The operator signs and pays for the rebuild.
    let recent_blockhash = wait_for_new_blockhash(&mut t.banks_client).await;
    execute_transaction(
        &mut t.banks_client,
        recent_blockhash,
        t.program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            dz_prefixes: Some("100.2.0.0/23".parse().unwrap()),
            resource_count: 2,
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(t.device, false),
            AccountMeta::new(t.contributor, false),
            AccountMeta::new(t.location, false),
            AccountMeta::new(t.location, false),
            AccountMeta::new(t.globalstate, false),
            AccountMeta::new(globalconfig, false),
            AccountMeta::new(t.tunnel_ids, false),
            AccountMeta::new(t.dz_prefix_block, false),
        ],
        &t.operator,
    )
    .await;

    let device = t.banks_client.get_account(t.device).await.unwrap().unwrap();
    assert_eq!(
        Device::try_from(&device.data[..]).unwrap().dz_prefixes,
        "100.2.0.0/23".parse().unwrap()
    );

    // The rebuilt account still names the payer that funded it.
    let account = t
        .banks_client
        .get_account(t.dz_prefix_block)
        .await
        .unwrap()
        .unwrap();
    let mut data = account.data.clone();
    let resource = ResourceExtensionBorrowed::inplace_from(&mut data[..]).unwrap();
    assert_eq!(resource.owner, payer);

    // So the operator still cannot take its rent, and the payer still can.
    let operator = t.operator.pubkey();
    let result = t
        .delete(&[t.tunnel_ids, t.dz_prefix_block], &[payer, operator])
        .await;
    assert_eq!(
        result.unwrap_err().unwrap(),
        TransactionError::InstructionError(
            0,
            InstructionError::Custom(1) // InvalidOwnerPubkey
        )
    );
    t.delete(&[t.tunnel_ids, t.dz_prefix_block], &[payer, payer])
        .await
        .unwrap();
    assert_eq!(t.snapshot().await, vec![None, None, None]);
}

impl DrainedOperatorDevice {
    /// `signer` moves the device from two dz_prefixes to one, which closes DzPrefixBlock 1.
    async fn shrink_to_one_dz_prefix(
        &mut self,
        signer_is_operator: bool,
    ) -> Result<(), BanksClientError> {
        let (globalconfig, _) = get_globalconfig_pda(&self.program_id);
        let (second_block, _, _) = get_resource_extension_pda(
            &self.program_id,
            ResourceType::DzPrefixBlock(self.device, 1),
        );
        let recent_blockhash = wait_for_new_blockhash(&mut self.banks_client).await;
        let signer = if signer_is_operator {
            &self.operator
        } else {
            &self.payer
        };
        try_execute_transaction(
            &mut self.banks_client,
            recent_blockhash,
            self.program_id,
            DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
                dz_prefixes: Some("100.1.0.0/23".parse().unwrap()),
                resource_count: 3,
                ..DeviceUpdateArgs::default()
            }),
            vec![
                AccountMeta::new(self.device, false),
                AccountMeta::new(self.contributor, false),
                AccountMeta::new(self.globalstate, false),
                AccountMeta::new(globalconfig, false),
                AccountMeta::new(self.tunnel_ids, false),
                AccountMeta::new(self.dz_prefix_block, false),
                AccountMeta::new(second_block, false),
            ],
            signer,
        )
        .await
    }
}

const TWO_DZ_PREFIXES: &str = "100.1.0.0/23,100.3.0.0/23";

#[tokio::test]
async fn test_update_device_refuses_operator_shrink_of_blocks_it_did_not_fund() {
    let mut t = DrainedOperatorDevice::setup_with_dz_prefixes(TWO_DZ_PREFIXES).await;
    let (second_block, _, _) =
        get_resource_extension_pda(&t.program_id, ResourceType::DzPrefixBlock(t.device, 1));
    let mut before = t.snapshot().await;
    before.push(t.banks_client.get_account(second_block).await.unwrap());

    // The payer funded both blocks, so the operator cannot close one and take its rent.
    let result = t.shrink_to_one_dz_prefix(true).await;

    assert_eq!(
        result.unwrap_err().unwrap(),
        TransactionError::InstructionError(
            0,
            InstructionError::Custom(1) // InvalidOwnerPubkey
        )
    );
    let mut after = t.snapshot().await;
    after.push(t.banks_client.get_account(second_block).await.unwrap());
    assert_eq!(after, before);
}

#[tokio::test]
async fn test_update_device_shrink_refunds_the_block_owner() {
    let mut t = DrainedOperatorDevice::setup_with_dz_prefixes(TWO_DZ_PREFIXES).await;
    let (second_block, _, _) =
        get_resource_extension_pda(&t.program_id, ResourceType::DzPrefixBlock(t.device, 1));
    let rent = t
        .banks_client
        .get_account(second_block)
        .await
        .unwrap()
        .unwrap()
        .lamports;
    let payer = t.payer.pubkey();
    let payer_before = t.banks_client.get_balance(payer).await.unwrap();

    // The payer funded the block, so it can close it and gets its rent back.
    t.shrink_to_one_dz_prefix(false).await.unwrap();

    assert_eq!(
        t.banks_client.get_account(second_block).await.unwrap(),
        None
    );
    // The payer also paid the fee of its one signature.
    assert_eq!(
        t.banks_client.get_balance(payer).await.unwrap(),
        payer_before + rent - 5_000
    );
}

// Note: legacy `test_delete_device_atomic_close_from_pending` was removed because devices
// no longer transition through Pending — onchain allocation in CreateDevice activates the
// device immediately. Atomic close from a drained device is covered by
// `test_delete_device_atomic_close`.

#[tokio::test]
async fn test_delete_device_atomic_close_fails_with_references() {
    let (
        mut banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        location_pubkey,
        exchange_pubkey,
        contributor_pubkey,
    ) = setup_program_with_location_and_exchange().await;

    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, globalstate_account.account_index + 1);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;

    let (config_pubkey, _) = get_globalconfig_pda(&program_id);

    // Create device
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "dev1".to_string(),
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

    // Update max_users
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

    // Create user to increment reference_count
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
    let (user_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (multicast_publisher_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);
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

    assert_eq!(
        get_account_data(&mut banks_client, device_pubkey)
            .await
            .unwrap()
            .get_device()
            .unwrap()
            .reference_count,
        1
    );

    // Drain device
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            status: Some(DeviceStatus::Drained),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Atomic delete should fail with ReferenceCountNotZero
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::DeleteDevice(DeviceDeleteArgs { resource_count: 2 }),
        vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
            AccountMeta::new(payer.pubkey(), false),
            AccountMeta::new(payer.pubkey(), false),
            AccountMeta::new(payer.pubkey(), false),
        ],
        &payer,
    )
    .await;

    match result {
        Err(BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::Custom(13),
        ))) => {}
        _ => panic!(
            "Expected ReferenceCountNotZero error (Custom(13)), got {:?}",
            result
        ),
    }
}
