use doublezero_serviceability::{
    error::DoubleZeroError,
    instructions::DoubleZeroInstruction,
    pda::{
        get_accesspass_pda, get_bond_mirror_pda, get_feed_pda, get_globalstate_pda,
        get_multicastgroup_pda, get_permission_pda, get_resource_extension_pda,
    },
    processors::{
        bond_mirror::write::BondMirrorWriteArgs,
        feed::{
            create::{FeedCreateArgs, MAX_FEEDS_PER_BOND},
            delete::FeedDeleteArgs,
            retire::FeedRetireArgs,
            update::FeedUpdateArgs,
        },
        globalstate::setfeatureflags::SetFeatureFlagsArgs,
        multicastgroup::{
            allowlist::publisher::add::AddMulticastGroupPubAllowlistArgs,
            create::MulticastGroupCreateArgs,
            delete::MulticastGroupDeleteArgs,
            update::{FeedCountUpdate, MulticastGroupUpdateArgs},
        },
        permission::create::PermissionCreateArgs,
    },
    resource::ResourceType,
    state::{
        accounttype::AccountType,
        bond_mirror::{stream_code_hash, BondMirror, BondTier},
        feature_flags::FeatureFlag,
        feed::{Feed, FeedChain, FeedStatus},
        permission::permission_flags,
    },
};
use solana_program_test::*;
use solana_sdk::{instruction::AccountMeta, pubkey::Pubkey, signature::Signer};

mod test_helpers;
use test_helpers::*;

async fn feed_count(banks_client: &mut BanksClient, group: Pubkey) -> u32 {
    get_account_data(banks_client, group)
        .await
        .expect("Unable to get MulticastGroup")
        .get_multicastgroup()
        .unwrap()
        .feed_count
}

/// Plausible RFC-29 bond terms: a builder, the bond behind it, the spec it conforms to, the SLA
/// it declared, and a 1 Gbps commitment.
fn bonded_args(code: &str, exchange: Pubkey) -> FeedCreateArgs {
    FeedCreateArgs {
        code: code.to_string(),
        name: format!("Bonded {code}"),
        exchange,
        group_count: 1,
        builder: Pubkey::new_unique(),
        bond_ref: Pubkey::new_unique(),
        spec_id: "top-of-book@v1.0.0".to_string(),
        sla_hash: [9u8; 32],
        committed_rate_bits_per_sec: 1_000_000_000,
        ..Default::default()
    }
}

async fn get_feed(banks_client: &mut BanksClient, feed_pubkey: Pubkey) -> Feed {
    get_account_data(banks_client, feed_pubkey)
        .await
        .expect("Unable to get Feed")
        .get_feed()
        .unwrap()
}

/// Initialize global state so the default payer is on the foundation allowlist and thus authorized
/// for feed catalog instructions.
async fn init_globalstate(
    banks_client: &mut solana_program_test::BanksClient,
    program_id: Pubkey,
    payer: &solana_sdk::signature::Keypair,
    recent_blockhash: solana_program::hash::Hash,
) -> Pubkey {
    init_globalstate_and_config(banks_client, program_id, payer, recent_blockhash).await;
    get_globalstate_pda(&program_id).0
}

#[tokio::test]
async fn test_feed_create_get_update_delete() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 3).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "shreds", &exchange);

    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: "shreds".to_string(),
            name: "Shreds".to_string(),
            exchange,
            group_count: 2,
            ..Default::default()
        }),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[
            group_metas(&groups[..2]),
            vec![feed_name_meta(&program_id, "Shreds")],
        ]
        .concat(),
    )
    .await;

    let feed = get_feed(&mut banks_client, feed_pubkey).await;
    assert_eq!(feed.account_type, AccountType::Feed);
    assert_eq!(feed.code, "shreds".to_string());
    assert_eq!(feed.name, "Shreds".to_string());
    assert_eq!(feed.owner, payer.pubkey());
    assert_eq!(feed.exchange, exchange);
    assert_eq!(feed.groups, groups[..2]);
    assert_eq!(feed_count(&mut banks_client, groups[0]).await, 1);
    assert_eq!(feed_count(&mut banks_client, groups[1]).await, 1);

    // Rename the feed and swap both groups for group C (exchange is immutable, it is a seed).
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            name: Some("Shreds v2".to_string()),
            added_group_count: 1,
            removed_group_count: 2,
            expected_groups_hash: Feed::groups_hash(&[groups[0], groups[1]]),
            feed_chain: None,
            expected_name: None,
        }),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[
            group_metas(&[groups[2], groups[0], groups[1]]),
            vec![
                feed_name_meta(&program_id, "Shreds"),
                feed_name_meta(&program_id, "Shreds v2"),
            ],
        ]
        .concat(),
    )
    .await;

    let feed = get_feed(&mut banks_client, feed_pubkey).await;
    assert_eq!(feed.name, "Shreds v2".to_string());
    assert_eq!(feed.exchange, exchange);
    assert_eq!(feed.groups, vec![groups[2]]);
    assert_eq!(feed_count(&mut banks_client, groups[0]).await, 0);
    assert_eq!(feed_count(&mut banks_client, groups[1]).await, 0);
    assert_eq!(feed_count(&mut banks_client, groups[2]).await, 1);

    let name_meta = current_feed_name_meta(&mut banks_client, program_id, feed_pubkey).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::DeleteFeed(FeedDeleteArgs {}),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[group_metas(&[groups[2]]), vec![name_meta]].concat(),
    )
    .await;

    assert_eq!(get_account_data(&mut banks_client, feed_pubkey).await, None);
    assert_eq!(feed_count(&mut banks_client, groups[2]).await, 0);
}

#[tokio::test]
async fn test_feed_create_and_update_persist_chain() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "shreds", &exchange);
    let accounts = vec![
        AccountMeta::new(feed_pubkey, false),
        AccountMeta::new(globalstate_pubkey, false),
    ];

    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: "shreds".to_string(),
            name: "Shreds".to_string(),
            exchange,
            group_count: 1,
            feed_chain: FeedChain::Solana,
            ..Default::default()
        }),
        accounts.clone(),
        &payer,
        &[
            group_metas(&[groups[0]]),
            vec![feed_name_meta(&program_id, "Shreds")],
        ]
        .concat(),
    )
    .await;

    let feed = get_feed(&mut banks_client, feed_pubkey).await;
    assert_eq!(feed.feed_chain, FeedChain::Solana);

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            feed_chain: Some(FeedChain::Hyperliquid),
            ..Default::default()
        }),
        accounts,
        &payer,
    )
    .await;

    let feed = get_feed(&mut banks_client, feed_pubkey).await;
    assert_eq!(feed.feed_chain, FeedChain::Hyperliquid);
    assert_eq!(feed.code, "shreds");
}

#[tokio::test]
async fn test_feed_same_code_different_exchange_allowed() {
    // One code is one SKU offered in many metros; each (code, exchange) is a distinct feed account.
    // Each feed still needs a name of its own.
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let tokyo = Pubkey::new_unique();
    let london = Pubkey::new_unique();
    let (tokyo_feed, _) = get_feed_pda(&program_id, "shreds", &tokyo);
    let (london_feed, _) = get_feed_pda(&program_id, "shreds", &london);
    assert_ne!(tokyo_feed, london_feed);

    for (exchange, feed_pubkey, name) in [
        (tokyo, tokyo_feed, "Shreds Tokyo"),
        (london, london_feed, "Shreds London"),
    ] {
        execute_transaction_with_extra_accounts(
            &mut banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
                code: "shreds".to_string(),
                name: name.to_string(),
                exchange,
                group_count: 1,
                ..Default::default()
            }),
            vec![
                AccountMeta::new(feed_pubkey, false),
                AccountMeta::new(globalstate_pubkey, false),
            ],
            &payer,
            &[
                group_metas(&[groups[0]]),
                vec![feed_name_meta(&program_id, name)],
            ]
            .concat(),
        )
        .await;
    }
    assert_eq!(feed_count(&mut banks_client, groups[0]).await, 2);

    for (exchange, feed_pubkey) in [(tokyo, tokyo_feed), (london, london_feed)] {
        let feed = get_account_data(&mut banks_client, feed_pubkey)
            .await
            .expect("Unable to get Feed")
            .get_feed()
            .unwrap();
        assert_eq!(feed.code, "shreds");
        assert_eq!(feed.exchange, exchange);
    }
}

#[tokio::test]
async fn test_feed_create_duplicate_rejected() {
    // The same (code, exchange) derives the same PDA, so a second create hits the already-created
    // account.
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "dupe", &exchange);

    let create = |name: &str| {
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: "dupe".to_string(),
            name: name.to_string(),
            exchange,
            group_count: 1,
            ..Default::default()
        })
    };

    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        create("First"),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[
            group_metas(&[groups[0]]),
            vec![feed_name_meta(&program_id, "First")],
        ]
        .concat(),
    )
    .await;

    let result = try_execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        create("Second"),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[
            group_metas(&[groups[0]]),
            vec![feed_name_meta(&program_id, "Second")],
        ]
        .concat(),
    )
    .await;

    let error_string = format!("{:?}", result.unwrap_err());
    assert!(
        error_string.contains("AccountAlreadyInitialized"),
        "Expected AccountAlreadyInitialized, got: {error_string}"
    );
}

#[tokio::test]
async fn test_feed_create_empty_groups_rejected() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "empty", &exchange);

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: "empty".to_string(),
            name: "Empty".to_string(),
            exchange,
            ..Default::default()
        }),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[feed_name_meta(&program_id, "Empty")],
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::InvalidArgument));
}

#[tokio::test]
async fn test_feed_create_duplicate_group_rejected() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "dupgrp", &exchange);

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: "dupgrp".to_string(),
            name: "Dup group".to_string(),
            exchange,
            group_count: 2,
            ..Default::default()
        }),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[
            group_metas(&[groups[0], groups[0]]),
            vec![feed_name_meta(&program_id, "Dup group")],
        ]
        .concat(),
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::InvalidArgument));
}

#[tokio::test]
async fn test_feed_create_default_exchange_rejected() {
    // Every feed is scoped to a real metro; the default pubkey is not a valid exchange.
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let (feed_pubkey, _) = get_feed_pda(&program_id, "nodef", &Pubkey::default());

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: "nodef".to_string(),
            name: "No default".to_string(),
            exchange: Pubkey::default(),
            group_count: 1,
            ..Default::default()
        }),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[
            group_metas(&[groups[0]]),
            vec![feed_name_meta(&program_id, "No default")],
        ]
        .concat(),
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::InvalidArgument));
}

#[tokio::test]
async fn test_feed_create_unauthorized_caller_rejected() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "unauth", &exchange);

    // test_payer() is funded but not on the foundation allowlist, so it is not authorized.
    let unauthorized = test_payer();
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: "unauth".to_string(),
            name: "Unauthorized".to_string(),
            exchange,
            group_count: 1,
            ..Default::default()
        }),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &unauthorized,
        &[
            group_metas(&[groups[0]]),
            vec![feed_name_meta(&program_id, "Unauthorized")],
        ]
        .concat(),
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));
}

/// Enable `allow-bonded-feeds` so the RFC-29 create path is reachable.
async fn enable_bonded_feeds(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    globalstate_pubkey: Pubkey,
    payer: &solana_sdk::signature::Keypair,
) {
    let recent_blockhash = wait_for_new_blockhash(banks_client).await;
    execute_transaction(
        banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetFeatureFlags(SetFeatureFlagsArgs {
            feature_flags: FeatureFlag::AllowBondedFeeds.to_mask(),
        }),
        vec![AccountMeta::new(globalstate_pubkey, false)],
        payer,
    )
    .await;
}

/// The RFC-29 fields ship dormant. Until an operator sets `allow-bonded-feeds` on the cluster, a
/// create carrying a builder is refused outright rather than silently dropping the bond terms.
#[tokio::test]
async fn test_feed_create_bonded_rejected_while_flag_clear() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "dormant", &exchange);

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(bonded_args("dormant", exchange)),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[
            group_metas(&[groups[0]]),
            vec![feed_name_meta(&program_id, "Bonded dormant")],
        ]
        .concat(),
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));
}

/// A pre-RFC-29 create still works with the flag clear, and the feed it makes is Active: a catalog
/// feed has no builder to attest, so nothing gates it.
#[tokio::test]
async fn test_feed_create_catalog_stays_active_with_flag_clear() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "catalog", &exchange);

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: "catalog".to_string(),
            name: "Catalog".to_string(),
            exchange,
            group_count: 1,
            ..Default::default()
        }),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[
            group_metas(&[groups[0]]),
            vec![feed_name_meta(&program_id, "Catalog")],
        ]
        .concat(),
    )
    .await;

    let feed = get_feed(&mut banks_client, feed_pubkey).await;
    assert_eq!(feed.status, FeedStatus::Active);
    assert_eq!(feed.builder, Pubkey::default());
}

/// The bond terms travel together. A builder without the rest describes a feed nothing downstream
/// can measure, so create refuses it rather than storing a half-declared feed. The service-level
/// hash is the one term a bonded feed may leave unset.
#[tokio::test]
async fn test_feed_create_partial_bond_terms_rejected() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;
    enable_bonded_feeds(&mut banks_client, program_id, globalstate_pubkey, &payer).await;

    // One term dropped per case, each on its own feed code so the PDAs do not collide.
    let mut cases = Vec::new();
    for code in ["nobond", "nospec", "norate"] {
        let exchange = Pubkey::new_unique();
        let mut args = bonded_args(code, exchange);
        match code {
            "nobond" => args.bond_ref = Pubkey::default(),
            "nospec" => args.spec_id = String::new(),
            _ => args.committed_rate_bits_per_sec = 0,
        }
        cases.push((get_feed_pda(&program_id, code, &exchange).0, args));
    }

    for (feed_pubkey, args) in cases {
        let result = try_execute_and_get_error(
            &mut banks_client,
            program_id,
            DoubleZeroInstruction::CreateFeed(args.clone()),
            vec![
                AccountMeta::new(feed_pubkey, false),
                AccountMeta::new(globalstate_pubkey, false),
            ],
            &payer,
            &[
                group_metas(&[groups[0]]),
                vec![feed_name_meta(&program_id, &args.name)],
            ]
            .concat(),
        )
        .await;

        assert_custom_at_ix0(&result, custom_code(DoubleZeroError::InvalidArgument));
    }
}

/// A bonded feed cannot name a chain. A feed with both a builder and a chain would not show clearly
/// who gets the rewards.
#[tokio::test]
async fn test_feed_create_bonded_with_a_chain_rejected() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;
    enable_bonded_feeds(&mut banks_client, program_id, globalstate_pubkey, &payer).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "polymarket", &exchange);
    let mut args = bonded_args("polymarket", exchange);
    args.feed_chain = FeedChain::Solana;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[
            group_metas(&[groups[0]]),
            vec![feed_name_meta(&program_id, &args.name)],
        ]
        .concat(),
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::InvalidArgument));
}

/// Bond terms without a builder are refused too: they would be recorded against nobody.
#[tokio::test]
async fn test_feed_create_bond_terms_without_builder_rejected() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;
    enable_bonded_feeds(&mut banks_client, program_id, globalstate_pubkey, &payer).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "orphan", &exchange);
    let mut args = bonded_args("orphan", exchange);
    args.builder = Pubkey::default();

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[
            group_metas(&[groups[0]]),
            vec![feed_name_meta(&program_id, &args.name)],
        ]
        .concat(),
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::InvalidArgument));
}

/// A bond mirror as the relayer would write it: `tier` covers up to its own ceiling, and the
/// builder declared `committed_rate_bits_per_sec` when it posted the bond.
fn bond_mirror(bond_ref: Pubkey, builder: Pubkey, tier: BondTier, bump_seed: u8) -> Vec<u8> {
    borsh::to_vec(&BondMirror {
        account_type: AccountType::BondMirror,
        owner: Pubkey::new_unique(),
        bump_seed,
        bond_ref,
        builder,
        tier,
        committed_rate_bits_per_sec: tier.max_rate_bits_per_sec(),
        source_slot: 1,
        relayer: Pubkey::new_unique(),
        feed_key: Pubkey::default(),
        groups_created: 0,
        feeds_created: 0,
        stream_code_hash: [0; 32],
    })
    .unwrap()
}

/// The groups [`init_bonded_for`] seeds, at fixed addresses so a test can name them: the
/// builder's own group on its bond, a group someone else owns, and a group the builder owns on
/// another bond.
fn builder_group(program_id: &Pubkey) -> Pubkey {
    get_multicastgroup_pda(program_id, 9_999).0
}
fn strangers_group(program_id: &Pubkey) -> Pubkey {
    get_multicastgroup_pda(program_id, 9_998).0
}
fn other_bond_group(program_id: &Pubkey) -> Pubkey {
    get_multicastgroup_pda(program_id, 9_997).0
}
fn second_builder_group(program_id: &Pubkey) -> Pubkey {
    get_multicastgroup_pda(program_id, 9_996).0
}
// A group the builder owns on its bond, by its data, in an account another program owns.
fn foreign_group(program_id: &Pubkey) -> Pubkey {
    get_multicastgroup_pda(program_id, 9_994).0
}

/// Start a cluster with `allow-bonded-feeds` set and one bond already mirrored for `builder`.
/// The returned payer is the foundation key, which is authorized; `builder` is whoever the caller
/// named and holds nothing.
async fn init_bonded_for(
    builder: Pubkey,
    tier: BondTier,
) -> (
    BanksClient,
    Pubkey,
    solana_sdk::signature::Keypair,
    Pubkey,
    Pubkey,
) {
    init_bonded_with(builder, |bond_ref, bump| {
        bond_mirror(bond_ref, builder, tier, bump)
    })
    .await
}

/// [`init_bonded_for`], with the mirror bytes from `mirror(bond_ref, bump)`.
async fn init_bonded_with(
    builder: Pubkey,
    mirror: impl FnOnce(Pubkey, u8) -> Vec<u8>,
) -> (
    BanksClient,
    Pubkey,
    solana_sdk::signature::Keypair,
    Pubkey,
    Pubkey,
) {
    let program_id = Pubkey::new_unique();
    let bond_ref = Pubkey::new_unique();
    let (mirror_pubkey, bump) = get_bond_mirror_pda(&program_id, &bond_ref);

    let (mut banks_client, payer, recent_blockhash) = init_test_with_owned_accounts(
        program_id,
        &[
            (mirror_pubkey, mirror(bond_ref, bump), program_id),
            (
                builder_group(&program_id),
                multicast_group(builder, bond_ref),
                program_id,
            ),
            (
                strangers_group(&program_id),
                multicast_group(Pubkey::new_unique(), bond_ref),
                program_id,
            ),
            (
                other_bond_group(&program_id),
                multicast_group(builder, Pubkey::new_unique()),
                program_id,
            ),
            (
                second_builder_group(&program_id),
                multicast_group(builder, bond_ref),
                program_id,
            ),
            (
                foreign_group(&program_id),
                multicast_group(builder, bond_ref),
                Pubkey::new_unique(),
            ),
        ],
    )
    .await;

    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    enable_bonded_feeds(&mut banks_client, program_id, globalstate_pubkey, &payer).await;

    (
        banks_client,
        program_id,
        payer,
        globalstate_pubkey,
        bond_ref,
    )
}

/// Start a cluster with `allow-bonded-feeds` set and one bond already mirrored. Returns the
/// builder and the bond it posted; the mirror PDA is seeded by the bond.
async fn init_bonded(
    tier: BondTier,
) -> (
    BanksClient,
    Pubkey,
    solana_sdk::signature::Keypair,
    Pubkey,
    Pubkey,
    Pubkey,
) {
    let builder = Pubkey::new_unique();
    let (banks_client, program_id, payer, globalstate_pubkey, bond_ref) =
        init_bonded_for(builder, tier).await;
    (
        banks_client,
        program_id,
        payer,
        globalstate_pubkey,
        builder,
        bond_ref,
    )
}

/// CreateFeed's fixed accounts. The harness appends payer and system_program, and the bond
/// mirror rides after those as an extra account.
fn feed_accounts(feed: Pubkey, globalstate: Pubkey) -> Vec<AccountMeta> {
    vec![
        AccountMeta::new(feed, false),
        AccountMeta::new(globalstate, false),
    ]
}

/// A bond whose tier covers the rate lets the feed through.
#[tokio::test]
async fn test_feed_create_covered_by_bond_tier() {
    let (mut banks_client, program_id, payer, globalstate_pubkey, builder, bond_ref) =
        init_bonded(BondTier::UpTo5Gbps).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let exchange = create_exchange(&mut banks_client, program_id, &payer).await;
    let (feed_pubkey, _) = get_feed_pda(&program_id, "covered", &exchange);
    let (mirror_pubkey, _) = get_bond_mirror_pda(&program_id, &bond_ref);

    let mut args = bonded_args("covered", exchange);
    args.builder = builder;
    args.bond_ref = bond_ref;
    args.committed_rate_bits_per_sec = 5_000_000_000;
    let expected = args.clone();

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &[
            AccountMeta::new(groups[0], false),
            AccountMeta::new(mirror_pubkey, false),
            feed_name_meta(&program_id, &args.name),
            AccountMeta::new_readonly(exchange, false),
        ],
    )
    .await;

    let feed = get_feed(&mut banks_client, feed_pubkey).await;
    assert_eq!(feed.builder, builder);
    assert_eq!(feed.bond_ref, expected.bond_ref);
    assert_eq!(feed.spec_id, expected.spec_id);
    assert_eq!(feed.sla_hash, expected.sla_hash);
    assert_eq!(feed.committed_rate_bits_per_sec, 5_000_000_000);
    // Active at once: the bond checked at create is the admission.
    assert_eq!(feed.status, FeedStatus::Active);

    // The bond is now spent on this feed.
    let mirror = get_account_data(&mut banks_client, mirror_pubkey)
        .await
        .expect("Unable to get BondMirror")
        .get_bond_mirror()
        .unwrap();
    assert_eq!(mirror.feed_key, feed_pubkey);
}

/// An update cannot give a bonded feed a chain, but it can set the chain back to unspecified.
#[tokio::test]
async fn test_feed_update_refuses_a_chain_on_a_bonded_feed() {
    let (mut banks_client, program_id, payer, globalstate_pubkey, builder, bond_ref) =
        init_bonded(BondTier::UpTo5Gbps).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let exchange = create_exchange(&mut banks_client, program_id, &payer).await;
    let (feed_pubkey, _) = get_feed_pda(&program_id, "polymarket", &exchange);
    let (mirror_pubkey, _) = get_bond_mirror_pda(&program_id, &bond_ref);

    let mut args = bonded_args("polymarket", exchange);
    args.builder = builder;
    args.bond_ref = bond_ref;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &[
            AccountMeta::new(groups[0], false),
            AccountMeta::new(mirror_pubkey, false),
            feed_name_meta(&program_id, &args.name),
            AccountMeta::new_readonly(exchange, false),
        ],
    )
    .await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            feed_chain: Some(FeedChain::Solana),
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::InvalidArgument));

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            feed_chain: Some(FeedChain::Unspecified),
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
    )
    .await;
    assert_eq!(
        get_feed(&mut banks_client, feed_pubkey).await.feed_chain as u8,
        0
    );
}

/// One bit over the tier ceiling is refused. The bond was sized against the tier, so a rate
/// above it is a feed the bond does not back.
#[tokio::test]
async fn test_feed_create_rate_above_tier_rejected() {
    let (mut banks_client, program_id, payer, globalstate_pubkey, builder, bond_ref) =
        init_bonded(BondTier::UpTo1Gbps).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "overtier", &exchange);
    let (mirror_pubkey, _) = get_bond_mirror_pda(&program_id, &bond_ref);

    let mut args = bonded_args("overtier", exchange);
    args.builder = builder;
    args.bond_ref = bond_ref;
    args.committed_rate_bits_per_sec = 1_000_000_001;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &[
            AccountMeta::new(groups[0], false),
            AccountMeta::new(mirror_pubkey, false),
            feed_name_meta(&program_id, &args.name),
        ],
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::BondDoesNotCoverRate));
}

/// A builder with no mirror at all cannot create a feed. The account is absent, so there is
/// nothing to check the rate against.
#[tokio::test]
async fn test_feed_create_without_bond_mirror_rejected() {
    let (mut banks_client, program_id, payer, globalstate_pubkey, builder, _) =
        init_bonded(BondTier::UpTo5Gbps).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    // A bond the relayer has never written a mirror for.
    let unmirrored_bond = Pubkey::new_unique();
    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "nomirror", &exchange);
    let (mirror_pubkey, _) = get_bond_mirror_pda(&program_id, &unmirrored_bond);

    let mut args = bonded_args("nomirror", exchange);
    args.builder = builder;
    args.bond_ref = unmirrored_bond;

    // The account is passed but was never created, so it arrives empty.
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &[
            AccountMeta::new(groups[0], false),
            AccountMeta::new(mirror_pubkey, false),
            feed_name_meta(&program_id, &args.name),
        ],
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::BondDoesNotCoverRate));
}

/// One bond, the accounts a bonded create needs, and the group each feed lists.
struct OnBond {
    program_id: Pubkey,
    globalstate: Pubkey,
    builder: Pubkey,
    bond_ref: Pubkey,
    group: Pubkey,
    /// Activated exchanges that `CreateExchange` made, one for each metro the test uses.
    exchanges: Vec<Pubkey>,
}

impl OnBond {
    fn mirror(&self) -> Pubkey {
        get_bond_mirror_pda(&self.program_id, &self.bond_ref).0
    }

    /// Create bonded feed `code` in `exchange`, signed by `payer`. Returns the feed's address.
    async fn create(
        &self,
        banks_client: &mut BanksClient,
        payer: &solana_sdk::signature::Keypair,
        code: &str,
        exchange: Pubkey,
    ) -> (
        Pubkey,
        Result<(), solana_sdk::transaction::TransactionError>,
    ) {
        let (feed_pubkey, _) = get_feed_pda(&self.program_id, code, &exchange);
        let mut args = bonded_args(code, exchange);
        args.builder = self.builder;
        args.bond_ref = self.bond_ref;
        // Feed names are unique, so each metro's feed on the stream takes its own name.
        args.name = format!("{code} {exchange}");
        let name_meta = feed_name_meta(&self.program_id, &args.name);
        let result = try_execute_and_get_error(
            banks_client,
            self.program_id,
            DoubleZeroInstruction::CreateFeed(args),
            feed_accounts(feed_pubkey, self.globalstate),
            payer,
            &[
                AccountMeta::new(self.group, false),
                AccountMeta::new(self.mirror(), false),
                name_meta,
                AccountMeta::new_readonly(exchange, false),
            ],
        )
        .await;
        (feed_pubkey, result)
    }

    async fn read_mirror(&self, banks_client: &mut BanksClient) -> BondMirror {
        get_account_data(banks_client, self.mirror())
            .await
            .expect("Unable to get BondMirror")
            .get_bond_mirror()
            .unwrap()
    }
}

/// A bond on the catalog path: the foundation payer creates feeds for a builder that holds
/// nothing.
async fn admin_on_bond(metros: usize) -> (BanksClient, solana_sdk::signature::Keypair, OnBond) {
    let (mut banks_client, program_id, payer, globalstate, builder, bond_ref) =
        init_bonded(BondTier::UpTo5Gbps).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;
    let exchanges = create_exchanges(&mut banks_client, program_id, &payer, metros).await;
    let bond = OnBond {
        program_id,
        globalstate,
        builder,
        bond_ref,
        group: groups[0],
        exchanges,
    };
    (banks_client, payer, bond)
}

/// A bond on the builder's own path: the builder signs, and lists its own group.
async fn builder_on_bond_with(
    metros: usize,
    mirror: impl FnOnce(Pubkey, u8) -> Vec<u8>,
) -> (BanksClient, solana_sdk::signature::Keypair, OnBond) {
    let builder = test_payer();
    let (mut banks_client, program_id, foundation, globalstate, bond_ref) =
        init_bonded_with(builder.pubkey(), mirror).await;
    let exchanges = create_exchanges(&mut banks_client, program_id, &foundation, metros).await;
    let bond = OnBond {
        program_id,
        globalstate,
        builder: builder.pubkey(),
        bond_ref,
        group: builder_group(&program_id),
        exchanges,
    };
    (banks_client, builder, bond)
}

/// A mirror whose bond already backs `feeds_created` feeds of stream `code`.
fn claimed_mirror(
    builder: Pubkey,
    code: &str,
    feeds_created: u8,
) -> impl FnOnce(Pubkey, u8) -> Vec<u8> {
    let hash = stream_code_hash(code);
    move |bond_ref, bump| {
        let mut mirror =
            BondMirror::try_from(&bond_mirror(bond_ref, builder, BondTier::UpTo5Gbps, bump)[..])
                .unwrap();
        mirror.feed_key = Pubkey::new_unique();
        mirror.feeds_created = feeds_created;
        mirror.stream_code_hash = hash;
        borsh::to_vec(&mirror).unwrap()
    }
}

/// One bond backs one stream in many metros. The second metro's feed takes the same bond, and
/// `feed_key` keeps pointing at the first feed.
#[tokio::test]
async fn test_a_bond_backs_its_stream_in_a_second_metro() {
    let (mut banks_client, payer, bond) = admin_on_bond(2).await;

    let (first, result) = bond
        .create(&mut banks_client, &payer, "perps", bond.exchanges[0])
        .await;
    result.expect("the first metro should claim the bond");
    let (_, result) = bond
        .create(&mut banks_client, &payer, "perps", bond.exchanges[1])
        .await;
    result.expect("a second metro on the same stream should share the bond");

    let mirror = bond.read_mirror(&mut banks_client).await;
    assert_eq!(mirror.feeds_created, 2);
    assert_eq!(mirror.feed_key, first);
    assert_eq!(mirror.stream_code_hash, stream_code_hash("perps"));
}

/// A bond backs one stream. A feed with another code needs another bond, in the same metro or
/// not.
#[tokio::test]
async fn test_a_bond_refuses_a_second_stream() {
    let builder = test_payer().pubkey();
    let (mut banks_client, payer, bond) = builder_on_bond_with(2, |bond_ref, bump| {
        bond_mirror(bond_ref, builder, BondTier::UpTo5Gbps, bump)
    })
    .await;
    let exchange = bond.exchanges[0];

    let (_, result) = bond
        .create(&mut banks_client, &payer, "perps", exchange)
        .await;
    result.expect("the first feed should claim the bond");

    for exchange in [exchange, bond.exchanges[1]] {
        let (_, result) = bond
            .create(&mut banks_client, &payer, "options", exchange)
            .await;
        assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNotOnBondStream));
    }
    assert_eq!(bond.read_mirror(&mut banks_client).await.feeds_created, 1);
}

/// A bond backs at most `MAX_FEEDS_PER_BOND` feeds. The 64th fits, the 65th does not.
#[tokio::test]
async fn test_a_bond_refuses_its_sixty_fifth_feed() {
    let (mut banks_client, payer, bond) = admin_on_bond(usize::from(MAX_FEEDS_PER_BOND) + 1).await;

    for n in 0..MAX_FEEDS_PER_BOND - 1 {
        let (_, result) = bond
            .create(
                &mut banks_client,
                &payer,
                "perps",
                bond.exchanges[usize::from(n)],
            )
            .await;
        result.expect("a feed below the limit should fit");
    }
    assert_eq!(
        bond.read_mirror(&mut banks_client).await.feeds_created,
        MAX_FEEDS_PER_BOND - 1
    );

    let (_, result) = bond
        .create(
            &mut banks_client,
            &payer,
            "perps",
            bond.exchanges[usize::from(MAX_FEEDS_PER_BOND) - 1],
        )
        .await;
    result.expect("the 64th feed should fit");
    assert_eq!(
        bond.read_mirror(&mut banks_client).await.feeds_created,
        MAX_FEEDS_PER_BOND
    );

    let (_, result) = bond
        .create(
            &mut banks_client,
            &payer,
            "perps",
            bond.exchanges[usize::from(MAX_FEEDS_PER_BOND)],
        )
        .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::BondFeedLimitReached));
}

/// A second create in the same metro fails on the feed that is already there, and the failed
/// create does not use up one of the bond's feeds.
#[tokio::test]
async fn test_a_repeat_metro_fails_without_moving_the_counter() {
    let (mut banks_client, payer, bond) = admin_on_bond(1).await;
    let exchange = bond.exchanges[0];

    let (_, result) = bond
        .create(&mut banks_client, &payer, "perps", exchange)
        .await;
    result.expect("the first feed should claim the bond");
    let (_, result) = bond
        .create(&mut banks_client, &payer, "perps", exchange)
        .await;

    assert_eq!(
        result,
        Err(solana_sdk::transaction::TransactionError::InstructionError(
            0,
            solana_sdk::instruction::InstructionError::AccountAlreadyInitialized
        ))
    );
    assert_eq!(bond.read_mirror(&mut banks_client).await.feeds_created, 1);
}

/// An admin creating a bonded feed is held to the bond's stream too. The catalog permission
/// lets the admin act for the builder. It does not let the bond back a second stream.
#[tokio::test]
async fn test_an_admin_bonded_feed_obeys_the_stream() {
    let (mut banks_client, payer, bond) = admin_on_bond(2).await;

    let (_, result) = bond
        .create(&mut banks_client, &payer, "perps", bond.exchanges[0])
        .await;
    result.expect("the first feed should claim the bond");
    let (_, result) = bond
        .create(&mut banks_client, &payer, "options", bond.exchanges[1])
        .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNotOnBondStream));
}

/// A mirror written before the stream fields existed has a feed but no stream. The next create
/// sets the stream from its own code and counts the old feed.
#[tokio::test]
async fn test_an_old_mirror_takes_the_next_code() {
    let builder = test_payer().pubkey();
    let (mut banks_client, payer, bond) = builder_on_bond_with(1, move |bond_ref, bump| {
        let mut data = claimed_mirror(builder, "unused", 0)(bond_ref, bump);
        // The old layout ends before `feeds_created` and `stream_code_hash`.
        data.truncate(data.len() - 33);
        data
    })
    .await;

    let (_, result) = bond
        .create(&mut banks_client, &payer, "perps", bond.exchanges[0])
        .await;
    result.expect("an old mirror should take the next code");

    let mirror = bond.read_mirror(&mut banks_client).await;
    assert_eq!(mirror.stream_code_hash, stream_code_hash("perps"));
    assert_eq!(mirror.feeds_created, 2);
}

/// A bonded feed cannot be deleted. Its bond mirror counts this feed and may name it as the first
/// feed the bond backs, so closing the feed would leave the mirror out of step with the ledger.
/// Retirement is the path out, and it lands with the lifecycle work.
#[tokio::test]
async fn test_bonded_feed_cannot_be_deleted() {
    let (mut banks_client, program_id, payer, globalstate_pubkey, builder, bond_ref) =
        init_bonded(BondTier::UpTo5Gbps).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let (mirror_pubkey, _) = get_bond_mirror_pda(&program_id, &bond_ref);
    let exchange = create_exchange(&mut banks_client, program_id, &payer).await;
    let (feed_pubkey, _) = get_feed_pda(&program_id, "nodelete", &exchange);

    let mut args = bonded_args("nodelete", exchange);
    args.builder = builder;
    args.bond_ref = bond_ref;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &[
            AccountMeta::new(groups[0], false),
            AccountMeta::new(mirror_pubkey, false),
            feed_name_meta(&program_id, &args.name),
            AccountMeta::new_readonly(exchange, false),
        ],
    )
    .await;

    let name_meta = current_feed_name_meta(&mut banks_client, program_id, feed_pubkey).await;
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::DeleteFeed(FeedDeleteArgs {}),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &[group_metas(&[groups[0]]), vec![name_meta]].concat(),
    )
    .await;

    assert_custom_at_ix0(
        &result,
        custom_code(DoubleZeroError::BondedFeedCannotBeDeleted),
    );

    // Still there, and still holding the bond.
    let feed = get_feed(&mut banks_client, feed_pubkey).await;
    assert_eq!(feed.builder, builder);
}

/// Leaving the mirror account out entirely is refused too, rather than skipping the check.
#[tokio::test]
async fn test_feed_create_omitting_bond_mirror_rejected() {
    let (mut banks_client, program_id, payer, globalstate_pubkey, builder, bond_ref) =
        init_bonded(BondTier::UpTo5Gbps).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "omitted", &exchange);

    let mut args = bonded_args("omitted", exchange);
    args.builder = builder;
    args.bond_ref = bond_ref;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[
            group_metas(&[groups[0]]),
            vec![feed_name_meta(&program_id, &args.name)],
        ]
        .concat(),
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::BondMirrorMissing));
}

/// RFC-29 grants a builder publish rights to its own feed's groups. No instruction does that as
/// part of `CreateFeed`, and none needs to: the groups are created with `owner` set to the builder,
/// and `AddMulticastGroupPubAllowlist` authorizes on `mgroup.owner == payer`. So the builder grants
/// its own rights, without the catalog admin who created the feed.
///
/// This walks the whole path with two distinct signers to prove the second step does not need the
/// first one's authority.
#[tokio::test]
async fn test_builder_grants_its_own_publish_rights() {
    let program_id = Pubkey::new_unique();
    // Funded, but not on the foundation allowlist: it cannot create a feed or a multicast group.
    let builder = test_payer();
    let bond_ref = Pubkey::new_unique();
    let (mirror_pubkey, bump) = get_bond_mirror_pda(&program_id, &bond_ref);

    let (mut banks_client, admin, recent_blockhash) = init_test_with_accounts(
        program_id,
        &[(
            mirror_pubkey,
            bond_mirror(bond_ref, builder.pubkey(), BondTier::UpTo1Gbps, bump),
        )],
    )
    .await;

    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let (multicastgroup_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock);
    init_globalstate_and_config(&mut banks_client, program_id, &admin, recent_blockhash).await;
    enable_bonded_feeds(&mut banks_client, program_id, globalstate_pubkey, &admin).await;

    // The admin creates the groups, owned by the builder. Group creation needs MULTICAST_ADMIN,
    // which is why the builder cannot do this part itself.
    let mut groups = Vec::new();
    for code in ["mkt-a", "mkt-b"] {
        let gs = get_account_data(&mut banks_client, globalstate_pubkey)
            .await
            .unwrap()
            .get_global_state()
            .unwrap();
        let (mgroup_pubkey, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);

        let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
        execute_transaction(
            &mut banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
                code: code.to_string(),
                max_bandwidth: 1_000_000_000,
                owner: builder.pubkey(),
                use_onchain_allocation: true,
                bond_ref: Pubkey::default(),
            }),
            vec![
                AccountMeta::new(mgroup_pubkey, false),
                AccountMeta::new(globalstate_pubkey, false),
                AccountMeta::new(multicastgroup_block_pda, false),
            ],
            &admin,
        )
        .await;
        groups.push(mgroup_pubkey);
    }

    // The admin creates the bonded feed over those groups.
    let exchange = create_exchange(&mut banks_client, program_id, &admin).await;
    let (feed_pubkey, _) = get_feed_pda(&program_id, "rights", &exchange);
    let mut args = bonded_args("rights", exchange);
    args.builder = builder.pubkey();
    args.bond_ref = bond_ref;
    args.group_count = 2;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &admin,
        &[
            group_metas(&groups),
            vec![AccountMeta::new(mirror_pubkey, false)],
            vec![feed_name_meta(&program_id, &args.name)],
            vec![AccountMeta::new_readonly(exchange, false)],
        ]
        .concat(),
    )
    .await;

    // The builder signs from here. The first call creates its access pass; the second adds to it.
    let client_ip = [100, 0, 0, 28].into();
    let (accesspass_pubkey, _) = get_accesspass_pda(&program_id, &client_ip, &builder.pubkey());

    for mgroup_pubkey in &groups {
        let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
        execute_transaction(
            &mut banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::AddMulticastGroupPubAllowlist(
                AddMulticastGroupPubAllowlistArgs {
                    client_ip,
                    user_payer: builder.pubkey(),
                },
            ),
            vec![
                AccountMeta::new(*mgroup_pubkey, false),
                AccountMeta::new(accesspass_pubkey, false),
                AccountMeta::new(globalstate_pubkey, false),
                AccountMeta::new(builder.pubkey(), false),
            ],
            &builder,
        )
        .await;
    }

    let accesspass = get_account_data(&mut banks_client, accesspass_pubkey)
        .await
        .unwrap()
        .get_accesspass()
        .unwrap();
    for mgroup_pubkey in &groups {
        assert!(
            accesspass.mgroup_pub_allowlist.contains(mgroup_pubkey),
            "builder cannot publish to {mgroup_pubkey}"
        );
    }

    // The feed still holds the same group set, so what the builder may publish to and what the
    // feed sells are the same list.
    let feed = get_feed(&mut banks_client, feed_pubkey).await;
    assert_eq!(feed.groups, groups);
}

/// A relayer updating a mirror must not wipe the feed that claimed the bond.
///
/// The cross-instruction invariant between A3 and A6, and the one a relayer could break by
/// accident. `CreateFeed` writes `feed_key` when the first feed claims the bond. A relayer
/// rebuilding the mirror from Solana alone would zero it, so `WriteBondMirror` carries the value
/// forward and never takes it from the caller.
#[tokio::test]
async fn test_a_mirror_update_keeps_the_claiming_feed() {
    // Deliberately not `init_bonded`, which plants the mirror by writing account bytes. Every hop
    // here goes through a real instruction, so the create path is exercised too rather than
    // assumed.
    let program_id = Pubkey::new_unique();
    let builder = Pubkey::new_unique();
    let bond_ref = Pubkey::new_unique();

    let (mut banks_client, payer, recent_blockhash) =
        init_test_with_accounts(program_id, &[]).await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;
    enable_bonded_feeds(&mut banks_client, program_id, globalstate_pubkey, &payer).await;

    // The foundation payer grants itself BOND_ORACLE and writes the first mirror, which is what
    // the relayer will do.
    let (permission_pubkey, _) = get_permission_pda(&program_id, &payer.pubkey());
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreatePermission(PermissionCreateArgs {
            user_payer: payer.pubkey(),
            permissions: permission_flags::BOND_ORACLE,
        }),
        vec![
            AccountMeta::new(permission_pubkey, false),
            AccountMeta::new_readonly(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let (mirror_pubkey, _) = get_bond_mirror_pda(&program_id, &bond_ref);
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::WriteBondMirror(BondMirrorWriteArgs {
            bond_ref,
            builder,
            tier: BondTier::UpTo1Gbps,
            committed_rate_bits_per_sec: 1_000_000_000,
            source_slot: 1,
        }),
        vec![
            AccountMeta::new(mirror_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[AccountMeta::new_readonly(permission_pubkey, false)],
    )
    .await;

    let exchange = create_exchange(&mut banks_client, program_id, &payer).await;
    let (feed_pubkey, _) = get_feed_pda(&program_id, "claimed", &exchange);

    let mut args = bonded_args("claimed", exchange);
    args.builder = builder;
    args.bond_ref = bond_ref;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &[
            AccountMeta::new(groups[0], false),
            AccountMeta::new(mirror_pubkey, false),
            AccountMeta::new_readonly(exchange, false),
            feed_name_meta(&program_id, &args.name),
        ],
    )
    .await;

    let claimed = get_account_data(&mut banks_client, mirror_pubkey)
        .await
        .unwrap()
        .get_bond_mirror()
        .unwrap();
    assert_eq!(claimed.feed_key, feed_pubkey, "the feed spent the bond");

    // The relayer re-mirrors at a newer slot, as it would after seeing the bond change on Solana.
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::WriteBondMirror(BondMirrorWriteArgs {
            bond_ref,
            builder,
            tier: BondTier::Unmetered,
            committed_rate_bits_per_sec: 1_000_000_000,
            source_slot: claimed.source_slot + 1,
        }),
        vec![
            AccountMeta::new(mirror_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[AccountMeta::new_readonly(permission_pubkey, false)],
    )
    .await;

    let after = get_account_data(&mut banks_client, mirror_pubkey)
        .await
        .unwrap()
        .get_bond_mirror()
        .unwrap();
    assert_eq!(after.tier, BondTier::Unmetered, "the update landed");
    assert_eq!(
        after.feed_key, feed_pubkey,
        "the bond is still spent on its feed"
    );
}

/// A relayer updating a mirror must not forget which stream the bond backs.
#[tokio::test]
async fn test_a_mirror_update_keeps_the_stream() {
    // Deliberately not `init_bonded`, which plants the mirror by writing account bytes. Every hop
    // here goes through a real instruction, so the create path is exercised too rather than
    // assumed.
    let program_id = Pubkey::new_unique();
    let builder = Pubkey::new_unique();
    let bond_ref = Pubkey::new_unique();

    let (mut banks_client, payer, recent_blockhash) =
        init_test_with_accounts(program_id, &[]).await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;
    enable_bonded_feeds(&mut banks_client, program_id, globalstate_pubkey, &payer).await;

    // The foundation payer grants itself BOND_ORACLE and writes the first mirror, which is what
    // the relayer will do.
    let (permission_pubkey, _) = get_permission_pda(&program_id, &payer.pubkey());
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreatePermission(PermissionCreateArgs {
            user_payer: payer.pubkey(),
            permissions: permission_flags::BOND_ORACLE,
        }),
        vec![
            AccountMeta::new(permission_pubkey, false),
            AccountMeta::new_readonly(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    let (mirror_pubkey, _) = get_bond_mirror_pda(&program_id, &bond_ref);
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::WriteBondMirror(BondMirrorWriteArgs {
            bond_ref,
            builder,
            tier: BondTier::UpTo1Gbps,
            committed_rate_bits_per_sec: 1_000_000_000,
            source_slot: 1,
        }),
        vec![
            AccountMeta::new(mirror_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[AccountMeta::new_readonly(permission_pubkey, false)],
    )
    .await;

    let exchange = create_exchange(&mut banks_client, program_id, &payer).await;
    let (feed_pubkey, _) = get_feed_pda(&program_id, "perps", &exchange);

    let mut args = bonded_args("perps", exchange);
    args.builder = builder;
    args.bond_ref = bond_ref;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(args),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &[
            AccountMeta::new(groups[0], false),
            AccountMeta::new(mirror_pubkey, false),
            AccountMeta::new_readonly(exchange, false),
        ],
    )
    .await;

    let claimed = get_account_data(&mut banks_client, mirror_pubkey)
        .await
        .unwrap()
        .get_bond_mirror()
        .unwrap();
    assert_eq!(claimed.feed_key, feed_pubkey, "the feed spent the bond");

    // The relayer re-mirrors at a newer slot, as it would after seeing the bond change on Solana.
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::WriteBondMirror(BondMirrorWriteArgs {
            bond_ref,
            builder,
            tier: BondTier::Unmetered,
            committed_rate_bits_per_sec: 1_000_000_000,
            source_slot: claimed.source_slot + 1,
        }),
        vec![
            AccountMeta::new(mirror_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
        &[AccountMeta::new_readonly(permission_pubkey, false)],
    )
    .await;

    let after = get_account_data(&mut banks_client, mirror_pubkey)
        .await
        .unwrap()
        .get_bond_mirror()
        .unwrap();
    assert_eq!(after.feeds_created, 1);
    assert_eq!(after.stream_code_hash, stream_code_hash("perps"));
}

/// RFC-29's claim, in one test. A builder holding no permission deploys a feed because it posted a
/// bond, and nothing grants it anything. Before A7 this failed with `NotAllowed`, because the bond
/// bought tier coverage on top of a permission an admin still had to hand over.
#[tokio::test]
async fn test_a_builder_with_no_permission_deploys_against_its_own_bond() {
    let builder = test_payer();
    let (mut banks_client, program_id, foundation, globalstate_pubkey, bond_ref) =
        init_bonded_for(builder.pubkey(), BondTier::UpTo5Gbps).await;

    let exchange = create_exchange(&mut banks_client, program_id, &foundation).await;
    let (feed_pubkey, _) = get_feed_pda(&program_id, "ownbond", &exchange);
    let (mirror_pubkey, _) = get_bond_mirror_pda(&program_id, &bond_ref);

    let mut args = bonded_args("ownbond", exchange);
    args.builder = builder.pubkey();
    args.bond_ref = bond_ref;
    args.committed_rate_bits_per_sec = 5_000_000_000;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &[
            AccountMeta::new(builder_group(&program_id), false),
            AccountMeta::new(mirror_pubkey, false),
            feed_name_meta(&program_id, &args.name),
            AccountMeta::new_readonly(exchange, false),
        ],
    )
    .await;

    let feed = get_feed(&mut banks_client, feed_pubkey).await;
    assert_eq!(feed.builder, builder.pubkey());
    // The builder paid, so the builder owns the feed and can halt it without an admin.
    assert_eq!(feed.owner, builder.pubkey());
    assert_eq!(feed.status, FeedStatus::Active);
}

/// `builder` is a caller-supplied argument, so the bond has to authorize the key that posted it
/// and nobody else. Without that binding, anyone could point at a funded mirror and deploy a feed
/// on the strength of someone else's bond.
#[tokio::test]
async fn test_a_bond_does_not_authorize_a_builder_that_did_not_post_it() {
    let real_builder = Pubkey::new_unique();
    let (mut banks_client, program_id, _foundation, globalstate_pubkey, bond_ref) =
        init_bonded_for(real_builder, BondTier::UpTo5Gbps).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &_foundation, 1).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "notmine", &exchange);
    let (mirror_pubkey, _) = get_bond_mirror_pda(&program_id, &bond_ref);

    let mut args = bonded_args("notmine", exchange);
    args.builder = real_builder;
    args.bond_ref = bond_ref;
    args.committed_rate_bits_per_sec = 5_000_000_000;

    // test_payer() is funded and holds no permission. The mirror it points at is real and covers
    // the rate; the only thing wrong is that it belongs to someone else.
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &test_payer(),
        &[
            AccountMeta::new(groups[0], false),
            AccountMeta::new(mirror_pubkey, false),
            feed_name_meta(&program_id, &args.name),
        ],
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));
}

/// A builder that has posted no bond has nothing to authorize with, so it falls through to the
/// permission it does not hold.
#[tokio::test]
async fn test_a_builder_with_no_bond_is_refused() {
    let builder = test_payer();
    let (mut banks_client, program_id, _foundation, globalstate_pubkey, _bond_ref) =
        init_bonded_for(builder.pubkey(), BondTier::UpTo5Gbps).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &_foundation, 1).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "nobond", &exchange);

    let mut args = bonded_args("nobond", exchange);
    args.builder = builder.pubkey();
    // A bond nobody mirrored. No mirror account rides along, so there is nothing to read.
    args.bond_ref = Pubkey::new_unique();
    args.committed_rate_bits_per_sec = 5_000_000_000;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &[
            group_metas(&[groups[0]]),
            vec![feed_name_meta(&program_id, &args.name)],
        ]
        .concat(),
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));
}

/// The bond check is deliberately split: whether the caller is a builder speaking about its own
/// bond decides authorization, and whether that bond is big enough decides the feed. So a builder
/// whose tier falls short is told that, rather than being told it is not allowed to try.
#[tokio::test]
async fn test_a_builder_whose_tier_falls_short_is_told_which() {
    let builder = test_payer();
    let (mut banks_client, program_id, _foundation, globalstate_pubkey, bond_ref) =
        init_bonded_for(builder.pubkey(), BondTier::UpTo1Gbps).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "toosmall", &exchange);
    let (mirror_pubkey, _) = get_bond_mirror_pda(&program_id, &bond_ref);

    let mut args = bonded_args("toosmall", exchange);
    args.builder = builder.pubkey();
    args.bond_ref = bond_ref;
    args.committed_rate_bits_per_sec = 5_000_000_000;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &[
            AccountMeta::new(builder_group(&program_id), false),
            AccountMeta::new(mirror_pubkey, false),
            feed_name_meta(&program_id, &args.name),
        ],
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::BondDoesNotCoverRate));
}

/// The gate reads the mirror rather than trusting one is there.
///
/// The address is derived from `bond_ref`, a caller-supplied argument, so anyone can name a bond
/// nobody posted and attach the empty account its seeds derive. An earlier version of this gate
/// took that for a bond: it skipped `authorize` and answered with a bond error, which told an
/// unauthorized caller apart from an authorized one.
#[tokio::test]
async fn test_an_empty_account_at_the_mirror_address_authorizes_nothing() {
    let builder = test_payer();
    let (mut banks_client, program_id, _foundation, globalstate_pubkey, _bond_ref) =
        init_bonded_for(builder.pubkey(), BondTier::UpTo5Gbps).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &_foundation, 1).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "hollow", &exchange);

    // A bond nobody posted, and the empty account its seeds derive.
    let invented_bond = Pubkey::new_unique();
    let (hollow_mirror, _) = get_bond_mirror_pda(&program_id, &invented_bond);

    let mut args = bonded_args("hollow", exchange);
    args.builder = builder.pubkey();
    args.bond_ref = invented_bond;
    args.committed_rate_bits_per_sec = 5_000_000_000;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &[
            AccountMeta::new(groups[0], false),
            AccountMeta::new(hollow_mirror, false),
            feed_name_meta(&program_id, &args.name),
        ],
    )
    .await;

    // NotAllowed, not a bond error: the caller has no permission and no bond, and must not be
    // able to tell those apart from a caller who has one.
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));
}

/// A real mirror belonging to someone else authorizes nothing either, even when the caller names
/// itself as the builder. The mirror's own record is what counts, not the argument.
#[tokio::test]
async fn test_another_builders_mirror_does_not_authorize_the_payer() {
    let other_builder = Pubkey::new_unique();
    let (mut banks_client, program_id, _foundation, globalstate_pubkey, bond_ref) =
        init_bonded_for(other_builder, BondTier::UpTo5Gbps).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &_foundation, 1).await;

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "notmine2", &exchange);
    let (mirror_pubkey, _) = get_bond_mirror_pda(&program_id, &bond_ref);

    // The caller names itself, which is what makes `value.builder == payer` true, while the mirror
    // records somebody else.
    let mut args = bonded_args("notmine2", exchange);
    args.builder = test_payer().pubkey();
    args.bond_ref = bond_ref;
    args.committed_rate_bits_per_sec = 5_000_000_000;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &test_payer(),
        &[
            AccountMeta::new(groups[0], false),
            AccountMeta::new(mirror_pubkey, false),
            feed_name_meta(&program_id, &args.name),
        ],
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));
}

/// A seat on a feed joins every group the feed lists, so a builder's own feed may list only its
/// own groups. Each case is refused at create, whichever way the group fails.
#[tokio::test]
async fn test_a_builder_may_list_only_its_own_groups() {
    let builder = test_payer();
    let (mut banks_client, program_id, _foundation, globalstate_pubkey, bond_ref) =
        init_bonded_for(builder.pubkey(), BondTier::UpTo5Gbps).await;
    let (mirror_pubkey, _) = get_bond_mirror_pda(&program_id, &bond_ref);

    for (code, group) in [
        ("strangers", strangers_group(&program_id)),
        ("otherbond", other_bond_group(&program_id)),
        ("foreign", foreign_group(&program_id)),
    ] {
        let exchange = Pubkey::new_unique();
        let (feed_pubkey, _) = get_feed_pda(&program_id, code, &exchange);
        let mut args = bonded_args(code, exchange);
        args.builder = builder.pubkey();
        args.bond_ref = bond_ref;

        let result = try_execute_and_get_error(
            &mut banks_client,
            program_id,
            DoubleZeroInstruction::CreateFeed(args.clone()),
            feed_accounts(feed_pubkey, globalstate_pubkey),
            &builder,
            &[
                AccountMeta::new(group, false),
                AccountMeta::new(mirror_pubkey, false),
                feed_name_meta(&program_id, &args.name),
            ],
        )
        .await;

        assert_custom_at_ix0(&result, custom_code(DoubleZeroError::GroupNotOnBond));
    }
}

/// A bonded feed's builder may change its groups, held to the same rule as at create, and may not
/// set a chain. Anyone else still needs the catalog permission.
#[tokio::test]
async fn test_a_builder_changes_its_feeds_groups_within_its_own() {
    let builder = test_payer();
    let (mut banks_client, program_id, foundation, globalstate_pubkey, bond_ref) =
        init_bonded_for(builder.pubkey(), BondTier::UpTo5Gbps).await;
    let (mirror_pubkey, _) = get_bond_mirror_pda(&program_id, &bond_ref);

    // The builder creates the feed with a group it created on its bond.
    let exchange = create_exchange(&mut banks_client, program_id, &foundation).await;
    let (feed_pubkey, _) = get_feed_pda(&program_id, "mine", &exchange);
    let mut args = bonded_args("mine", exchange);
    args.builder = builder.pubkey();
    args.bond_ref = bond_ref;
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &[
            AccountMeta::new(builder_group(&program_id), false),
            AccountMeta::new(mirror_pubkey, false),
            feed_name_meta(&program_id, &args.name),
            AccountMeta::new_readonly(exchange, false),
        ],
    )
    .await;

    // The builder renames the feed and keeps its own group: allowed, no permission needed.
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            name: Some("Renamed".to_string()),
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &[
            feed_name_meta(&program_id, &args.name),
            feed_name_meta(&program_id, "Renamed"),
        ],
    )
    .await;
    assert_eq!(
        get_feed(&mut banks_client, feed_pubkey).await.name,
        "Renamed"
    );

    // The builder adds a second group of its own.
    let both = vec![
        builder_group(&program_id),
        second_builder_group(&program_id),
    ];
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            added_group_count: 1,
            expected_groups_hash: Feed::groups_hash(&[builder_group(&program_id)]),
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &group_metas(&[second_builder_group(&program_id)]),
    )
    .await;
    assert_eq!(get_feed(&mut banks_client, feed_pubkey).await.groups, both);

    // The builder cannot drop a group: its subscribers would keep it after they leave the feed.
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            removed_group_count: 1,
            expected_groups_hash: Feed::groups_hash(&both),
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &group_metas(&[builder_group(&program_id)]),
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));

    // A stranger's group, the builder's own on another bond, or one whose account another program
    // owns, is refused, as at create.
    for refused in [
        strangers_group(&program_id),
        other_bond_group(&program_id),
        foreign_group(&program_id),
    ] {
        let result = try_execute_and_get_error(
            &mut banks_client,
            program_id,
            DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
                added_group_count: 1,
                expected_groups_hash: Feed::groups_hash(&both),
                ..Default::default()
            }),
            feed_accounts(feed_pubkey, globalstate_pubkey),
            &builder,
            &group_metas(&[refused]),
        )
        .await;
        assert_custom_at_ix0(&result, custom_code(DoubleZeroError::GroupNotOnBond));
    }

    // The builder may not set a chain.
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            feed_chain: Some(FeedChain::Unspecified),
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));

    // Someone who is neither the builder nor an admin is refused.
    let stranger = solana_sdk::signature::Keypair::new();
    transfer(
        &mut banks_client,
        &foundation,
        &stranger.pubkey(),
        100_000_000,
    )
    .await;
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            name: Some("Hijacked".to_string()),
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &stranger,
        &[
            feed_name_meta(&program_id, "Renamed"),
            feed_name_meta(&program_id, "Hijacked"),
        ],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));

    // With allow-bonded-feeds clear, the builder is held to the catalog permission like anyone.
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetFeatureFlags(SetFeatureFlagsArgs { feature_flags: 0 }),
        vec![AccountMeta::new(globalstate_pubkey, false)],
        &foundation,
    )
    .await;
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            name: Some("Flagless".to_string()),
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &[
            feed_name_meta(&program_id, "Renamed"),
            feed_name_meta(&program_id, "Flagless"),
        ],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));
    enable_bonded_feeds(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &foundation,
    )
    .await;

    // Once the builder retires the feed, its groups are fixed.
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::RetireFeed(FeedRetireArgs {}),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
    )
    .await;
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            name: Some("Late".to_string()),
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &[
            feed_name_meta(&program_id, "Renamed"),
            feed_name_meta(&program_id, "Late"),
        ],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));
}

async fn update_group(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    globalstate_pubkey: Pubkey,
    payer: &solana_sdk::signature::Keypair,
    group: Pubkey,
    args: MulticastGroupUpdateArgs,
) -> Result<(), solana_sdk::transaction::TransactionError> {
    try_execute_and_get_error(
        banks_client,
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(args),
        vec![
            AccountMeta::new(group, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        payer,
        &[],
    )
    .await
}

async fn create_catalog_feed(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    globalstate_pubkey: Pubkey,
    payer: &solana_sdk::signature::Keypair,
    code: &str,
    groups: &[Pubkey],
) -> Pubkey {
    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, code, &exchange);
    let recent_blockhash = wait_for_new_blockhash(banks_client).await;
    execute_transaction_with_extra_accounts(
        banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: code.to_string(),
            name: code.to_string(),
            exchange,
            group_count: u8::try_from(groups.len()).unwrap(),
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        payer,
        &[group_metas(groups), vec![feed_name_meta(&program_id, code)]].concat(),
    )
    .await;
    feed_pubkey
}

/// A feed must not list a private group, because a feed seat would then add a user to a group
/// that is for members only. Both the create and an update that adds the group are refused.
#[tokio::test]
async fn test_a_feed_cannot_list_a_private_group() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 2).await;
    let result = update_group(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        groups[0],
        MulticastGroupUpdateArgs {
            private: Some(true),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(result, Ok(()));

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "private", &exchange);
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: "private".to_string(),
            name: "Private".to_string(),
            exchange,
            group_count: 1,
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &[
            group_metas(&[groups[0]]),
            vec![feed_name_meta(&program_id, "Private")],
        ]
        .concat(),
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::PrivateGroupInFeed));

    let feed_pubkey = create_catalog_feed(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        "public",
        &[groups[1]],
    )
    .await;
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            added_group_count: 1,
            expected_groups_hash: Feed::groups_hash(&[groups[1]]),
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &group_metas(&[groups[0]]),
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::PrivateGroupInFeed));
    assert_eq!(
        get_feed(&mut banks_client, feed_pubkey).await.groups,
        vec![groups[1]]
    );
    assert_eq!(feed_count(&mut banks_client, groups[0]).await, 0);
}

/// A group that a feed lists cannot become private until the last feed removes it.
#[tokio::test]
async fn test_a_group_that_a_feed_lists_cannot_become_private() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 2).await;
    let feed_pubkey = create_catalog_feed(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        "listed",
        &[groups[0]],
    )
    .await;
    let private = MulticastGroupUpdateArgs {
        private: Some(true),
        ..Default::default()
    };

    let result = update_group(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        groups[0],
        private.clone(),
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::GroupListedByFeed));

    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            added_group_count: 1,
            removed_group_count: 1,
            expected_groups_hash: Feed::groups_hash(&[groups[0]]),
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &group_metas(&[groups[1], groups[0]]),
    )
    .await;
    assert_eq!(feed_count(&mut banks_client, groups[0]).await, 0);

    let result = update_group(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        groups[0],
        private,
    )
    .await;
    assert_eq!(result, Ok(()));
    let group = get_account_data(&mut banks_client, groups[0])
        .await
        .unwrap()
        .get_multicastgroup()
        .unwrap();
    assert!(group.private);
}

/// A group created before the program counted feeds reads a count of 0, so an admin sets it.
#[tokio::test]
async fn test_an_admin_sets_the_feed_count_of_an_old_group() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let result = update_group(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        groups[0],
        MulticastGroupUpdateArgs {
            feed_count: Some(FeedCountUpdate {
                expected: 0,
                new: 4,
            }),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(result, Ok(()));
    assert_eq!(feed_count(&mut banks_client, groups[0]).await, 4);
}

/// An update removes only groups the feed lists, each once, and adds only groups it does not
/// list yet, so no count moves twice.
#[tokio::test]
async fn test_feed_update_refuses_a_group_change_that_would_miscount() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 3).await;
    let feed_pubkey = create_catalog_feed(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        "counted",
        &[groups[0], groups[1]],
    )
    .await;

    for (added, removed) in [
        (vec![], vec![groups[2]]),
        (vec![], vec![groups[0], groups[0]]),
        (vec![groups[0]], vec![]),
    ] {
        let result = try_execute_and_get_error(
            &mut banks_client,
            program_id,
            DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
                added_group_count: u8::try_from(added.len()).unwrap(),
                removed_group_count: u8::try_from(removed.len()).unwrap(),
                expected_groups_hash: Feed::groups_hash(&[groups[0], groups[1]]),
                ..Default::default()
            }),
            feed_accounts(feed_pubkey, globalstate_pubkey),
            &payer,
            &group_metas(&[added, removed].concat()),
        )
        .await;
        assert_custom_at_ix0(&result, custom_code(DoubleZeroError::InvalidArgument));
    }
    assert_eq!(feed_count(&mut banks_client, groups[0]).await, 1);
    assert_eq!(feed_count(&mut banks_client, groups[1]).await, 1);
}

/// An admin deletes a group that a feed lists. The feed delete then skips that group, because no
/// account is left to change, and subtracts one from the count of the other group.
#[tokio::test]
async fn test_feed_delete_skips_a_deleted_group() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 2).await;
    let feed_pubkey = create_catalog_feed(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        "orphaned",
        &groups,
    )
    .await;

    let (multicast_group_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock);
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::DeleteMulticastGroup(MulticastGroupDeleteArgs {
            use_onchain_deallocation: true,
        }),
        vec![
            AccountMeta::new(groups[1], false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(multicast_group_block, false),
            AccountMeta::new(payer.pubkey(), false),
        ],
        &payer,
    )
    .await;
    assert!(account_is_closed(&mut banks_client, groups[1]).await);

    let name_meta = current_feed_name_meta(&mut banks_client, program_id, feed_pubkey).await;
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::DeleteFeed(FeedDeleteArgs {}),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &[group_metas(&[groups[1], groups[0]]), vec![name_meta]].concat(),
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::InvalidArgument));

    let name_meta = current_feed_name_meta(&mut banks_client, program_id, feed_pubkey).await;
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::DeleteFeed(FeedDeleteArgs {}),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &[group_metas(&groups), vec![name_meta]].concat(),
    )
    .await;
    assert_eq!(result, Ok(()));
    assert!(account_is_closed(&mut banks_client, feed_pubkey).await);
    assert_eq!(feed_count(&mut banks_client, groups[0]).await, 0);
}

/// A group has the maximum count of 4,294,967,295. A feed create that adds this group fails, and
/// the count does not change.
#[tokio::test]
async fn test_feed_create_refuses_a_group_at_its_maximum_feed_count() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;
    let result = update_group(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        groups[0],
        MulticastGroupUpdateArgs {
            feed_count: Some(FeedCountUpdate {
                expected: 0,
                new: u32::MAX,
            }),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(result, Ok(()));

    let exchange = Pubkey::new_unique();
    let (feed_pubkey, _) = get_feed_pda(&program_id, "full", &exchange);
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: "full".to_string(),
            name: "Full".to_string(),
            exchange,
            group_count: 1,
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &[
            group_metas(&[groups[0]]),
            vec![feed_name_meta(&program_id, "Full")],
        ]
        .concat(),
    )
    .await;
    assert_eq!(
        result,
        Err(solana_sdk::transaction::TransactionError::InstructionError(
            0,
            solana_sdk::instruction::InstructionError::ArithmeticOverflow
        ))
    );
    assert_eq!(feed_count(&mut banks_client, groups[0]).await, u32::MAX);
}

/// A feed lists a group, and an admin sets the count of that group to 0 by mistake. The feed delete
/// fails until an admin sets the count back to 1.
#[tokio::test]
async fn test_feed_delete_refuses_a_group_whose_count_is_zero() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;
    let feed_pubkey = create_catalog_feed(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        "stale",
        &groups,
    )
    .await;
    for feed_count in [0, 1] {
        let result = update_group(
            &mut banks_client,
            program_id,
            globalstate_pubkey,
            &payer,
            groups[0],
            MulticastGroupUpdateArgs {
                feed_count: Some(FeedCountUpdate {
                    expected: 1 - feed_count,
                    new: feed_count,
                }),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(result, Ok(()));

        let name_meta = current_feed_name_meta(&mut banks_client, program_id, feed_pubkey).await;
        let result = try_execute_and_get_error(
            &mut banks_client,
            program_id,
            DoubleZeroInstruction::DeleteFeed(FeedDeleteArgs {}),
            feed_accounts(feed_pubkey, globalstate_pubkey),
            &payer,
            &[group_metas(&groups), vec![name_meta]].concat(),
        )
        .await;
        if feed_count == 0 {
            assert_eq!(
                result,
                Err(solana_sdk::transaction::TransactionError::InstructionError(
                    0,
                    solana_sdk::instruction::InstructionError::ArithmeticOverflow
                ))
            );
        } else {
            assert_eq!(result, Ok(()));
        }
    }
    assert!(account_is_closed(&mut banks_client, feed_pubkey).await);
    assert_eq!(feed_count(&mut banks_client, groups[0]).await, 0);
}

/// Operator 1 reads the feed with group A. Operator 2 adds group C before operator 1's update
/// lands. Operator 1's update carries the hash of the old list, so it fails and changes nothing.
#[tokio::test]
async fn test_feed_update_refuses_a_group_change_on_a_list_that_changed() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 3).await;
    let feed_pubkey = create_catalog_feed(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        "raced",
        &[groups[0]],
    )
    .await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            added_group_count: 1,
            expected_groups_hash: Feed::groups_hash(&[groups[0]]),
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &group_metas(&[groups[2]]),
    )
    .await;
    assert_eq!(result, Ok(()));

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            added_group_count: 1,
            removed_group_count: 1,
            expected_groups_hash: Feed::groups_hash(&[groups[0]]),
            ..Default::default()
        }),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &payer,
        &group_metas(&[groups[1], groups[0]]),
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedGroupsChanged));
    assert_eq!(
        get_feed(&mut banks_client, feed_pubkey).await.groups,
        vec![groups[0], groups[2]]
    );
    assert_eq!(feed_count(&mut banks_client, groups[0]).await, 1);
    assert_eq!(feed_count(&mut banks_client, groups[1]).await, 0);
}

/// A feed lists a group. One call that sets the group's count to 0 and marks it private fails,
/// because the program checks the count that was stored before the call.
#[tokio::test]
async fn test_a_listed_group_cannot_become_private_with_a_count_of_zero_in_the_same_call() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;
    create_catalog_feed(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        "listed",
        &groups,
    )
    .await;

    let result = update_group(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        groups[0],
        MulticastGroupUpdateArgs {
            private: Some(true),
            feed_count: Some(FeedCountUpdate {
                expected: 1,
                new: 0,
            }),
            ..Default::default()
        },
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::GroupListedByFeed));
    let group = get_account_data(&mut banks_client, groups[0])
        .await
        .unwrap()
        .get_multicastgroup()
        .unwrap();
    assert!(!group.private);
    assert_eq!(group.feed_count, 1);
}

/// An admin reads a group with a count of 0, and a feed adds the group before the admin's write
/// lands. The write carries the count the admin read, so it fails and the count stays 1.
#[tokio::test]
async fn test_a_feed_count_write_fails_when_the_count_changed_after_the_read() {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let globalstate_pubkey =
        init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;
    create_catalog_feed(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        "raced",
        &groups,
    )
    .await;

    let result = update_group(
        &mut banks_client,
        program_id,
        globalstate_pubkey,
        &payer,
        groups[0],
        MulticastGroupUpdateArgs {
            feed_count: Some(FeedCountUpdate {
                expected: 0,
                new: 0,
            }),
            ..Default::default()
        },
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedCountChanged));
    assert_eq!(feed_count(&mut banks_client, groups[0]).await, 1);
}

/// The Index account is optional only for the clients from before feeds claimed their names, and
/// none of them takes the builder's path. A builder that leaves the account off a create or a
/// rename is refused, so it cannot take a name with no claim.
#[tokio::test]
async fn test_a_builder_must_pass_the_name_accounts() {
    let builder = test_payer();
    let (mut banks_client, program_id, foundation, globalstate_pubkey, bond_ref) =
        init_bonded_for(builder.pubkey(), BondTier::UpTo5Gbps).await;

    let exchange = create_exchange(&mut banks_client, program_id, &foundation).await;
    let (feed_pubkey, _) = get_feed_pda(&program_id, "named", &exchange);
    let (mirror_pubkey, _) = get_bond_mirror_pda(&program_id, &bond_ref);

    let mut args = bonded_args("named", exchange);
    args.builder = builder.pubkey();
    args.bond_ref = bond_ref;
    args.committed_rate_bits_per_sec = 5_000_000_000;
    let group = AccountMeta::new(builder_group(&program_id), false);
    let mirror = AccountMeta::new(mirror_pubkey, false);

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &[group.clone(), mirror.clone()],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNameClaimMissing));

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::CreateFeed(args.clone()),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &[
            group,
            mirror,
            feed_name_meta(&program_id, &args.name),
            AccountMeta::new_readonly(exchange, false),
        ],
    )
    .await;
    assert_eq!(result, Ok(()));

    let rename = DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
        name: Some("Renamed".to_string()),
        ..Default::default()
    });
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        rename.clone(),
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNameClaimMissing));
    assert_eq!(
        get_feed(&mut banks_client, feed_pubkey).await.name,
        args.name
    );

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        rename,
        feed_accounts(feed_pubkey, globalstate_pubkey),
        &builder,
        &[
            feed_name_meta(&program_id, &args.name),
            feed_name_meta(&program_id, "Renamed"),
        ],
    )
    .await;
    assert_eq!(result, Ok(()));
    assert_eq!(
        get_feed(&mut banks_client, feed_pubkey).await.name,
        "Renamed"
    );
}
