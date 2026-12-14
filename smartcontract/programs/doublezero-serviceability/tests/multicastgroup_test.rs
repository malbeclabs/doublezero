use doublezero_serviceability::{
    error::DoubleZeroError,
    instructions::*,
    pda::*,
    processors::{
        multicastgroup::{
            create::*, delete::*, reactivate::MulticastGroupReactivateArgs,
            suspend::MulticastGroupSuspendArgs, update::*,
        },
        permission::create::PermissionCreateArgs,
    },
    resource::ResourceType,
    state::{multicastgroup::*, permission::permission_flags},
};
use solana_program::program_error::ProgramError;
use solana_program_test::*;
use solana_sdk::{
    instruction::{AccountMeta, InstructionError},
    pubkey::Pubkey,
    signature::{Keypair, Signer},
    transaction::TransactionError,
};

mod test_helpers;
use test_helpers::*;

#[tokio::test]
async fn test_multicastgroup_deactivate_fails_when_counts_nonzero() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;

    println!("🟢  Start test_multicastgroup_deactivate_fails_when_counts_nonzero");

    let (_program_config_pubkey, _) = get_program_config_pda(&program_id);
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);

    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (multicastgroup_pubkey, _) =
        get_multicastgroup_pda(&program_id, globalstate_account.account_index + 1);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "la".to_string(),
            max_bandwidth: 1000,
            owner: Pubkey::new_unique(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    // Activate the multicast group so that DeleteMulticastGroup precondition
    // status == Activated is satisfied later in this test.
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            code: None,
            multicast_ip: None,
            max_bandwidth: None,
            publisher_count: Some(1),
            subscriber_count: Some(1),
            use_onchain_allocation: true,
            owner: None,
            private: None,
            max_publishers: None,
            max_subscribers: None,
            feed_count: None,
            expected_private_caps_hash: None,
            autosubscribe: None,
            expected_code: None,
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    let multicastgroup = get_account_data(&mut banks_client, multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(multicastgroup.publisher_count, 1);
    assert_eq!(multicastgroup.subscriber_count, 1);

    // DeleteMulticastGroup should fail because counts are non-zero
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::DeleteMulticastGroup(MulticastGroupDeleteArgs {
            use_onchain_deallocation: true,
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    assert!(
        result.is_err(),
        "DeleteMulticastGroup should fail when publisher/subscriber counts are non-zero"
    );

    // Verify the group is still Activated (delete was rejected)
    let multicastgroup = get_account_data(&mut banks_client, multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(multicastgroup.status, MulticastGroupStatus::Activated);

    println!("✅ MulticastGroup deletion correctly rejected with non-zero counts");
    println!("🟢  End test_multicastgroup_deactivate_fails_when_counts_nonzero");
}

#[tokio::test]
async fn test_multicastgroup_create_with_wrong_index_fails() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;

    println!("🟢  Start test_multicastgroup_create_with_wrong_index_fails");

    let (_program_config_pubkey, _) = get_program_config_pda(&program_id);
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);

    println!("1. Global Initialization...");
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    println!("2. Testing MulticastGroup creation with wrong index...");
    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    assert_eq!(globalstate_account.account_index, 0);

    // Client passes wrong index (999 instead of 1)
    let wrong_index = 999;
    let correct_index = globalstate_account.account_index + 1;

    // Derive PDA with the WRONG index (what a malicious/buggy client might do)
    let (wrong_multicastgroup_pubkey, _) = get_multicastgroup_pda(&program_id, wrong_index);

    // Try to create with wrong index - should fail
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "test".to_string(),
            max_bandwidth: 1000,
            owner: Pubkey::new_unique(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(wrong_multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    assert!(
        result.is_err(),
        "Transaction should have failed with wrong index"
    );
    println!("✅ Correctly rejected wrong index");

    // Verify the correct index still works
    println!("3. Testing MulticastGroup creation with correct index...");
    let (correct_multicastgroup_pubkey, _) = get_multicastgroup_pda(&program_id, correct_index);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "test".to_string(),
            max_bandwidth: 1000,
            owner: Pubkey::new_unique(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(correct_multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    let multicastgroup = get_account_data(&mut banks_client, correct_multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(multicastgroup.index, correct_index);
    assert_eq!(multicastgroup.code, "test".to_string());
    println!("✅ Correct index accepted and stored properly");

    println!("🟢  End test_multicastgroup_create_with_wrong_index_fails");
}

/// ReactivateMulticastGroup requires status == Suspended. From Activated
/// (the natural post-create state) it must fail with InvalidStatus.
#[tokio::test]
async fn test_multicastgroup_reactivate_invalid_status_fails() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;

    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);

    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (multicastgroup_pubkey, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "la".to_string(),
            max_bandwidth: 1000,
            owner: Pubkey::new_unique(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    // Reactivate from Activated must fail.
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::ReactivateMulticastGroup(MulticastGroupReactivateArgs {}),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    assert!(result.is_err(), "reactivate from non-Suspended must fail");
    let err = format!("{:?}", result.unwrap_err());
    assert!(
        err.contains("Custom(7)"),
        "Expected InvalidStatus (Custom(7)), got: {err}"
    );
}

/// SuspendMulticastGroup requires status == Activated. The processor used to
/// guard the legacy Pending state too; the test was named for that source
/// state, but the meaningful check today is "from a non-Activated state, it
/// must fail." We exercise it from Suspended (idempotent suspend rejected).
#[tokio::test]
async fn test_suspend_multicastgroup_from_pending_fails() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;

    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);

    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (multicastgroup_pubkey, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "la".to_string(),
            max_bandwidth: 1000,
            owner: Pubkey::new_unique(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    // First suspend (Activated -> Suspended) succeeds.
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SuspendMulticastGroup(MulticastGroupSuspendArgs {}),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Second suspend (Suspended -> ?) must fail with InvalidStatus.
    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SuspendMulticastGroup(MulticastGroupSuspendArgs {}),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    assert!(
        result.is_err(),
        "suspend from non-Activated status must fail"
    );
    let err = format!("{:?}", result.unwrap_err());
    assert!(
        err.contains("Custom(7)"),
        "Expected InvalidStatus (Custom(7)), got: {err}"
    );
}

/// DeleteMulticastGroup rejects when publisher_count > 0 OR subscriber_count > 0.
/// Verifies both branches of the guard separately, then confirms delete succeeds
/// with both counts at 0.
#[tokio::test]
async fn test_delete_multicastgroup_fails_with_active_publishers_or_subscribers() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;

    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let (multicastgroup_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock);

    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    let gs = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (multicastgroup_pubkey, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);

    let mgroup_owner = solana_sdk::signature::Keypair::new().pubkey();
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "delete-test".to_string(),
            max_bandwidth: 1000,
            owner: mgroup_owner,
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicastgroup_block_pda, false),
        ],
        &payer,
    )
    .await;

    // publisher_count=1, subscriber_count=0 → delete must fail.
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            code: None,
            multicast_ip: None,
            max_bandwidth: None,
            publisher_count: Some(1),
            subscriber_count: Some(0),
            use_onchain_allocation: true,
            owner: None,
            private: None,
            max_publishers: None,
            max_subscribers: None,
            feed_count: None,
            expected_private_caps_hash: None,
            autosubscribe: None,
            expected_code: None,
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicastgroup_block_pda, false),
        ],
        &payer,
    )
    .await;

    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::DeleteMulticastGroup(MulticastGroupDeleteArgs {
            use_onchain_deallocation: true,
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicastgroup_block_pda, false),
            AccountMeta::new(mgroup_owner, false),
        ],
        &payer,
    )
    .await;
    let err = format!(
        "{:?}",
        result.expect_err("delete must reject publisher_count > 0")
    );
    assert!(
        err.contains("Custom(71)"),
        "Expected MulticastGroupNotEmpty (Custom(71)), got: {err}"
    );

    // publisher_count=0, subscriber_count=1 → delete must still fail.
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            code: None,
            multicast_ip: None,
            max_bandwidth: None,
            publisher_count: Some(0),
            subscriber_count: Some(1),
            use_onchain_allocation: true,
            owner: None,
            private: None,
            max_publishers: None,
            max_subscribers: None,
            feed_count: None,
            expected_private_caps_hash: None,
            autosubscribe: None,
            expected_code: None,
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicastgroup_block_pda, false),
        ],
        &payer,
    )
    .await;

    let result = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::DeleteMulticastGroup(MulticastGroupDeleteArgs {
            use_onchain_deallocation: true,
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicastgroup_block_pda, false),
            AccountMeta::new(mgroup_owner, false),
        ],
        &payer,
    )
    .await;
    let err = format!(
        "{:?}",
        result.expect_err("delete must reject subscriber_count > 0")
    );
    assert!(
        err.contains("Custom(71)"),
        "Expected MulticastGroupNotEmpty (Custom(71)), got: {err}"
    );

    // Both counts back to 0 → delete succeeds, status moves to Deleting.
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            code: None,
            multicast_ip: None,
            max_bandwidth: None,
            publisher_count: Some(0),
            subscriber_count: Some(0),
            use_onchain_allocation: true,
            owner: None,
            private: None,
            max_publishers: None,
            max_subscribers: None,
            feed_count: None,
            expected_private_caps_hash: None,
            autosubscribe: None,
            expected_code: None,
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicastgroup_block_pda, false),
        ],
        &payer,
    )
    .await;

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::DeleteMulticastGroup(MulticastGroupDeleteArgs {
            use_onchain_deallocation: true,
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicastgroup_block_pda, false),
            AccountMeta::new(mgroup_owner, false),
        ],
        &payer,
    )
    .await;

    // Atomic delete closes the account (no Deleting status to observe).
    let mgroup = get_account_data(&mut banks_client, multicastgroup_pubkey).await;
    assert!(mgroup.is_none(), "MulticastGroup account should be closed");
}

/// A non-foundation key holding a MULTICAST_ADMIN Permission account can create a
/// multicast group — exercises the new Permission-account authorization path.
#[tokio::test]
async fn test_multicastgroup_create_with_permission_account_allowed() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;

    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    // A key that is NOT in the foundation allowlist, granted MULTICAST_ADMIN.
    let mcast_admin = Keypair::new();
    transfer(
        &mut banks_client,
        &payer,
        &mcast_admin.pubkey(),
        1_000_000_000,
    )
    .await;

    let (permission_pda, _) = get_permission_pda(&program_id, &mcast_admin.pubkey());
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreatePermission(PermissionCreateArgs {
            user_payer: mcast_admin.pubkey(),
            permissions: permission_flags::MULTICAST_ADMIN,
        }),
        vec![
            AccountMeta::new(permission_pda, false),
            AccountMeta::new_readonly(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // mcast_admin creates a multicast group, passing its Permission PDA as the
    // optional trailing account that authorize() reads.
    let globalstate = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (mgroup_pubkey, _) = get_multicastgroup_pda(&program_id, globalstate.account_index + 1);
    let group_owner = Pubkey::new_unique();
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    let mut tx = create_transaction_with_extra_accounts(
        program_id,
        &DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "permmg".to_string(),
            max_bandwidth: 1000,
            owner: group_owner,
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        &vec![
            AccountMeta::new(mgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &mcast_admin,
        &[AccountMeta::new_readonly(permission_pda, false)],
    );
    tx.try_sign(&[&mcast_admin], recent_blockhash).unwrap();
    banks_client
        .process_transaction(tx)
        .await
        .expect("MULTICAST_ADMIN permission holder should be able to create a multicast group");

    let mgroup = get_account_data(&mut banks_client, mgroup_pubkey)
        .await
        .expect("mgroup")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(mgroup.code, "permmg".to_string());
    assert_eq!(mgroup.owner, group_owner);

    println!("✅ CreateMulticastGroup with MULTICAST_ADMIN permission succeeded");
}

#[tokio::test]
async fn test_multicastgroup_update_sets_private_and_caps() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);

    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (multicastgroup_pubkey, _) =
        get_multicastgroup_pda(&program_id, globalstate_account.account_index + 1);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "trading-company-private".to_string(),
            max_bandwidth: 1000,
            owner: Pubkey::new_unique(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    let created = get_account_data(&mut banks_client, multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            private: Some(true),
            max_publishers: Some(2),
            max_subscribers: Some(10),
            ..Default::default()
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let capped = get_account_data(&mut banks_client, multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(
        capped,
        MulticastGroup {
            private: true,
            max_publishers: 2,
            max_subscribers: 10,
            ..created
        }
    );

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            max_bandwidth: Some(2000),
            ..Default::default()
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let updated = get_account_data(&mut banks_client, multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(
        updated,
        MulticastGroup {
            max_bandwidth: 2000,
            ..capped
        }
    );
}

#[tokio::test]
async fn test_multicastgroup_update_private_requires_multicast_admin() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);

    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (multicastgroup_pubkey, _) =
        get_multicastgroup_pda(&program_id, globalstate_account.account_index + 1);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "trading-company-private".to_string(),
            max_bandwidth: 1000,
            owner: Pubkey::new_unique(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    let stranger = Keypair::new();
    transfer(&mut banks_client, &payer, &stranger.pubkey(), 1_000_000_000).await;

    let err = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            private: Some(true),
            max_publishers: Some(2),
            max_subscribers: Some(10),
            ..Default::default()
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &stranger,
    )
    .await
    .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::NotAllowed);

    let group = get_account_data(&mut banks_client, multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert!(!group.private);
    assert_eq!(group.max_publishers, 0);
    assert_eq!(group.max_subscribers, 0);
}

#[tokio::test]
async fn test_multicastgroup_update_refuses_caps_that_changed_after_the_read() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);

    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (multicastgroup_pubkey, _) =
        get_multicastgroup_pda(&program_id, globalstate_account.account_index + 1);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "trading-company-private".to_string(),
            max_bandwidth: 1000,
            owner: Pubkey::new_unique(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    let read_at_create = MulticastGroup::private_caps_hash(false, 0, 0);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            private: Some(true),
            max_publishers: Some(2),
            max_subscribers: Some(10),
            expected_private_caps_hash: Some(read_at_create),
            ..Default::default()
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let capped = get_account_data(&mut banks_client, multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert!(capped.private);
    assert_eq!(capped.max_publishers, 2);
    assert_eq!(capped.max_subscribers, 10);

    // A second writer that also read the group at create sends every field at once.
    let err = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            max_bandwidth: Some(2000),
            private: Some(false),
            max_publishers: Some(5),
            max_subscribers: Some(5),
            expected_private_caps_hash: Some(read_at_create),
            ..Default::default()
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await
    .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::PrivateCapsChanged);

    let unchanged = get_account_data(&mut banks_client, multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(unchanged, capped);
}

/// Create a group through `CreateMulticastGroup` and return its key and the program's state.
async fn create_group_for_autosubscribe(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    payer: &Keypair,
    recent_blockhash: solana_program::hash::Hash,
) -> (Pubkey, Pubkey, MulticastGroup) {
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    init_globalstate_and_config(banks_client, program_id, payer, recent_blockhash).await;

    let globalstate_account = get_globalstate(banks_client, globalstate_pubkey).await;
    let (multicastgroup_pubkey, _) =
        get_multicastgroup_pda(&program_id, globalstate_account.account_index + 1);

    execute_transaction(
        banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "auto-group".to_string(),
            max_bandwidth: 1000,
            owner: Pubkey::new_unique(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        payer,
    )
    .await;

    let created = get_account_data(banks_client, multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    (globalstate_pubkey, multicastgroup_pubkey, created)
}

#[tokio::test]
async fn test_multicastgroup_update_sets_autosubscribe() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let (globalstate_pubkey, multicastgroup_pubkey, created) =
        create_group_for_autosubscribe(&mut banks_client, program_id, &payer, recent_blockhash)
            .await;
    // A new group joins no role automatically.
    assert_eq!(created.autosubscribe, 0);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            autosubscribe: Some(AUTOSUBSCRIBE_SUBSCRIBER | AUTOSUBSCRIBE_PUBLISHER),
            ..Default::default()
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let both = get_account_data(&mut banks_client, multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(
        both,
        MulticastGroup {
            autosubscribe: AUTOSUBSCRIBE_ALL,
            ..created.clone()
        }
    );

    // An update that leaves the field out keeps the stored value.
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            max_bandwidth: Some(2000),
            ..Default::default()
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let kept = get_account_data(&mut banks_client, multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(
        kept,
        MulticastGroup {
            max_bandwidth: 2000,
            ..both
        }
    );

    // Zero turns automatic joins off again.
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            autosubscribe: Some(0),
            ..Default::default()
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let off = get_account_data(&mut banks_client, multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(
        off,
        MulticastGroup {
            autosubscribe: 0,
            ..kept
        }
    );
}

#[tokio::test]
async fn test_multicastgroup_update_refuses_an_undefined_autosubscribe_bit() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let (globalstate_pubkey, multicastgroup_pubkey, created) =
        create_group_for_autosubscribe(&mut banks_client, program_id, &payer, recent_blockhash)
            .await;

    let mut transaction = create_transaction(
        program_id,
        &DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            autosubscribe: Some(0x04),
            ..Default::default()
        }),
        &vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    );
    transaction.sign(&[&payer], wait_for_new_blockhash(&mut banks_client).await);
    let outcome = banks_client
        .process_transaction_with_metadata(transaction)
        .await
        .expect("banks client failure");
    let ProgramError::Custom(invalid_argument) = DoubleZeroError::InvalidArgument.into() else {
        panic!("InvalidArgument must map to ProgramError::Custom");
    };
    assert_eq!(
        outcome.result.unwrap_err(),
        TransactionError::InstructionError(0, InstructionError::Custom(invalid_argument))
    );
    // Other checks in the update path also return InvalidArgument, so pin the undefined-bit
    // check by its message. It is the last program log before "consumed" and "failed".
    let logs = outcome.metadata.expect("metadata").log_messages;
    assert_eq!(
        logs[logs.len() - 3],
        "Program log: Invalid autosubscribe: 0x04. Only the bits 0x03 are defined",
        "{logs:#?}"
    );

    let unchanged = get_account_data(&mut banks_client, multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(unchanged, created);
}

#[tokio::test]
async fn test_multicastgroup_update_autosubscribe_requires_multicast_admin() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let (globalstate_pubkey, multicastgroup_pubkey, created) =
        create_group_for_autosubscribe(&mut banks_client, program_id, &payer, recent_blockhash)
            .await;

    let stranger = Keypair::new();
    transfer(&mut banks_client, &payer, &stranger.pubkey(), 1_000_000_000).await;

    let err = try_execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            autosubscribe: Some(AUTOSUBSCRIBE_SUBSCRIBER),
            ..Default::default()
        }),
        vec![
            AccountMeta::new(multicastgroup_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &stranger,
    )
    .await
    .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::NotAllowed);

    let unchanged = get_account_data(&mut banks_client, multicastgroup_pubkey)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(unchanged, created);
}

/// A group created before the flag existed is one byte short. Setting the flag grows the account
/// by that byte.
#[tokio::test]
async fn test_multicastgroup_update_sets_autosubscribe_on_a_group_before_the_flag() {
    let program_id = Pubkey::new_unique();
    let (group, _) = get_multicastgroup_pda(&program_id, 9_999);
    let mut old = multicast_group(Pubkey::new_unique(), Pubkey::default());
    old.pop();
    let old_len = old.len();

    let (mut banks_client, payer, recent_blockhash) =
        init_test_with_accounts(program_id, &[(group, old)]).await;
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);

    let before = get_account_data(&mut banks_client, group)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(before.autosubscribe, 0);

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            autosubscribe: Some(AUTOSUBSCRIBE_SUBSCRIBER),
            ..Default::default()
        }),
        vec![
            AccountMeta::new(group, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let account = banks_client.get_account(group).await.unwrap().unwrap();
    assert_eq!(account.data.len(), old_len + 1);
    let after = get_account_data(&mut banks_client, group)
        .await
        .expect("Unable to get Account")
        .get_multicastgroup()
        .unwrap();
    assert_eq!(
        after,
        MulticastGroup {
            autosubscribe: AUTOSUBSCRIBE_SUBSCRIBER,
            ..before
        }
    );
}
