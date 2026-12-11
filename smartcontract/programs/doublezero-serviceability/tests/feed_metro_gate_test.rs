//! Integration tests for the EdgeSeat feed metro gate (#1700).
//!
//! Scenarios:
//! - wrong-metro device rejected (MetroMismatch)
//! - right-metro joins the metro's group set
//! - multi-feed seat (matching feed admits)
//! - group not in the feed's set rejected (GroupNotInFeed)

use doublezero_serviceability::{
    entrypoint::process_instruction,
    error::DoubleZeroError,
    instructions::DoubleZeroInstruction,
    pda::{
        get_accesspass_pda, get_bond_mirror_pda, get_contributor_pda, get_device_pda,
        get_exchange_pda, get_feed_pda, get_globalconfig_pda, get_globalstate_pda,
        get_location_pda, get_multicastgroup_pda, get_resource_extension_pda, get_user_pda,
    },
    processors::{
        accesspass::{
            set::SetAccessPassArgs,
            set_feeds::{FeedSeatConfig, SetAccessPassFeedsArgs},
        },
        contributor::create::ContributorCreateArgs,
        device::{create::DeviceCreateArgs, update::DeviceUpdateArgs},
        exchange::create::ExchangeCreateArgs,
        feed::{create::FeedCreateArgs, halt::FeedHaltArgs, retire::FeedRetireArgs},
        globalstate::setfeatureflags::SetFeatureFlagsArgs,
        location::create::LocationCreateArgs,
        multicastgroup::{
            allowlist::subscriber::add::AddMulticastGroupSubAllowlistArgs,
            create::MulticastGroupCreateArgs, update::MulticastGroupUpdateArgs,
        },
        user::create_subscribe::UserCreateSubscribeArgs,
    },
    resource::ResourceType,
    state::{
        accesspass::{AccessPassType, FeedSeat},
        accounttype::AccountType,
        bond_mirror::{BondMirror, BondTier},
        device::DeviceType,
        feature_flags::FeatureFlag,
        feed::FeedStatus,
        user::{UserCYOA, UserStatus, UserType},
    },
};
use solana_program_test::*;
use solana_sdk::{
    instruction::{AccountMeta, InstructionError},
    pubkey::Pubkey,
    signature::Signer,
    transaction::TransactionError,
};
use std::net::Ipv4Addr;

mod test_helpers;
use test_helpers::*;

// Far-future billing-window bounds (year ~2096 / ~2099) so the processor's "window_end must be in
// the future" check stays satisfied for the lifetime of these tests.
const TEST_WINDOW_END: i64 = 4_000_000_000;
const TEST_TERMINATES_AT: i64 = 4_100_000_000;

struct FeedFixture {
    banks_client: BanksClient,
    payer: solana_sdk::signature::Keypair,
    program_id: Pubkey,
    globalstate_pubkey: Pubkey,
    exchange_pubkey: Pubkey,
    device_pubkey: Pubkey,
    accesspass_pubkey: Pubkey,
    mgroup_pubkey: Pubkey,
    user_ip: Ipv4Addr,
    /// A bond the fixture pre-mirrors, so a test can create a bonded feed.
    bond_ref: Pubkey,
    builder: Pubkey,
    user_tunnel_block: Pubkey,
    multicast_publisher_block: Pubkey,
    tunnel_ids: Pubkey,
    dz_prefix_block: Pubkey,
}

/// Build GlobalState/Config, Location, Exchange, Contributor, an Activated Device, an Activated
/// MulticastGroup, and an EdgeSeat access pass (no feeds yet — provisioned per test).
async fn setup_feed_fixture(client_ip: [u8; 4]) -> FeedFixture {
    let program_id = Pubkey::new_unique();
    let mut program_test = ProgramTest::new(
        "doublezero_serviceability",
        program_id,
        processor!(process_instruction),
    );
    program_test.set_compute_max_units(1_000_000);

    // Pre-mirror one bond so a test can create a bonded feed, which lands Active. Written here
    // rather than through `WriteBondMirror`, so the fixture needs no `BOND_ORACLE` key.
    let builder = Pubkey::new_unique();
    let bond_ref = Pubkey::new_unique();
    let (mirror_pubkey, mirror_bump) = get_bond_mirror_pda(&program_id, &bond_ref);
    let mirror = borsh::to_vec(&BondMirror {
        account_type: AccountType::BondMirror,
        owner: Pubkey::new_unique(),
        bump_seed: mirror_bump,
        bond_ref,
        builder,
        tier: BondTier::Unmetered,
        committed_rate_bits_per_sec: 1_000_000_000,
        source_slot: 1,
        relayer: Pubkey::new_unique(),
        feed_key: Pubkey::default(),
        groups_created: 0,
        feeds_created: 0,
        stream_code_hash: [0; 32],
    })
    .unwrap();
    program_test.add_account(
        mirror_pubkey,
        solana_sdk::account::Account {
            lamports: 1_000_000_000,
            data: mirror,
            owner: program_id,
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

    // EdgeSeat access pass with no feeds yet.
    let user_ip: Ipv4Addr = client_ip.into();
    let (accesspass_pubkey, _) = get_accesspass_pda(&program_id, &user_ip, &payer.pubkey());
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
            accesspass_type: AccessPassType::EdgeSeat(vec![]),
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

    FeedFixture {
        banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        exchange_pubkey,
        device_pubkey,
        accesspass_pubkey,
        mgroup_pubkey,
        user_ip,
        bond_ref,
        builder,
        user_tunnel_block,
        multicast_publisher_block,
        tunnel_ids,
        dz_prefix_block,
    }
}

/// Create a feed (catalog admin = foundation payer) with the given metro map.
async fn create_feed(
    fixture: &mut FeedFixture,
    code: &str,
    exchange: Pubkey,
    groups: Vec<Pubkey>,
) -> Pubkey {
    let (feed_pubkey, _) = get_feed_pda(&fixture.program_id, code, &exchange);
    let recent_blockhash = fixture.banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction_with_extra_accounts(
        &mut fixture.banks_client,
        recent_blockhash,
        fixture.program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: code.to_string(),
            name: code.to_string(),
            exchange,
            group_count: u8::try_from(groups.len()).unwrap(),
            ..Default::default()
        }),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(fixture.globalstate_pubkey, false),
        ],
        &fixture.payer,
        &[
            group_metas(&groups),
            vec![feed_name_meta(&fixture.program_id, code)],
        ]
        .concat(),
    )
    .await;
    feed_pubkey
}

/// Create a bonded RFC-29 feed against the fixture's pre-mirrored bond. It lands `Active`.
async fn create_bonded_feed(
    fixture: &mut FeedFixture,
    code: &str,
    exchange: Pubkey,
    groups: Vec<Pubkey>,
) -> Pubkey {
    let recent_blockhash = fixture.banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut fixture.banks_client,
        recent_blockhash,
        fixture.program_id,
        DoubleZeroInstruction::SetFeatureFlags(SetFeatureFlagsArgs {
            feature_flags: FeatureFlag::AllowBondedFeeds.to_mask(),
        }),
        vec![AccountMeta::new(fixture.globalstate_pubkey, false)],
        &fixture.payer,
    )
    .await;

    let (feed_pubkey, _) = get_feed_pda(&fixture.program_id, code, &exchange);
    let (mirror_pubkey, _) = get_bond_mirror_pda(&fixture.program_id, &fixture.bond_ref);
    let recent_blockhash = fixture.banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction_with_extra_accounts(
        &mut fixture.banks_client,
        recent_blockhash,
        fixture.program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: code.to_string(),
            name: code.to_string(),
            exchange,
            group_count: u8::try_from(groups.len()).unwrap(),
            builder: fixture.builder,
            bond_ref: fixture.bond_ref,
            spec_id: "top-of-book@v1.0.0".to_string(),
            sla_hash: [9u8; 32],
            committed_rate_bits_per_sec: 1_000_000_000,
            ..Default::default()
        }),
        vec![
            AccountMeta::new(feed_pubkey, false),
            AccountMeta::new(fixture.globalstate_pubkey, false),
        ],
        &fixture.payer,
        &[
            group_metas(&groups),
            vec![AccountMeta::new(mirror_pubkey, false)],
            vec![feed_name_meta(&fixture.program_id, code)],
            vec![AccountMeta::new_readonly(exchange, false)],
        ]
        .concat(),
    )
    .await;
    feed_pubkey
}

/// Provision the given feed seats onto the access pass via SetAccessPassFeeds.
async fn set_accesspass_feeds(fixture: &mut FeedFixture, seats: Vec<FeedSeat>) {
    let recent_blockhash = fixture.banks_client.get_latest_blockhash().await.unwrap();
    // Account layout: [accesspass, globalstate, feed_0..feed_N, payer, system]. The feed accounts
    // (writable for the reference_count bump) are part of the base list, before the trailing
    // payer/system appended by create_transaction.
    let mut accounts = vec![
        AccountMeta::new(fixture.accesspass_pubkey, false),
        AccountMeta::new(fixture.globalstate_pubkey, false),
    ];
    for s in &seats {
        accounts.push(AccountMeta::new(s.feed_key, false));
    }
    let mut tx = create_transaction(
        fixture.program_id,
        &DoubleZeroInstruction::SetAccessPassFeeds(SetAccessPassFeedsArgs {
            client_ip: fixture.user_ip,
            user_payer: fixture.payer.pubkey(),
            feeds: seats
                .iter()
                .map(|s| FeedSeatConfig {
                    max_users: s.max_users,
                    max_future_users: s.max_future_users,
                    anniversary_day: s.anniversary_day,
                    window_end: s.window_end,
                    terminates_at: s.terminates_at,
                })
                .collect(),
        }),
        &accounts,
        &fixture.payer,
    );
    tx.try_sign(&[&fixture.payer], recent_blockhash).unwrap();
    fixture.banks_client.process_transaction(tx).await.unwrap();
}

/// Attempt CreateSubscribeUser as a subscriber, passing `feed` as the trailing metro-gate account.
async fn try_subscribe_with_feed(
    fixture: &mut FeedFixture,
    feed: Pubkey,
) -> Result<(), BanksClientError> {
    let recent_blockhash = wait_for_new_blockhash(&mut fixture.banks_client).await;
    let (user_pubkey, _) = get_user_pda(&fixture.program_id, &fixture.user_ip, UserType::Multicast);
    // The Feed (EdgeSeat metro gate) is part of the instruction's own account list, ahead of the
    // [payer, system] trailer the client appends — mirroring the SDK's create_subscribe command,
    // which pushes the feed into `accounts` before execute_transaction appends payer/system. The
    // processor peels the optional trailing Permission PDA off the end by PDA match
    // (split_trailing_permission), so the feed sits in the leading list rather than after
    // payer/system.
    let accounts = vec![
        AccountMeta::new(user_pubkey, false),
        AccountMeta::new(fixture.device_pubkey, false),
        AccountMeta::new(fixture.mgroup_pubkey, false),
        AccountMeta::new(fixture.accesspass_pubkey, false),
        AccountMeta::new(fixture.globalstate_pubkey, false),
        AccountMeta::new(fixture.user_tunnel_block, false),
        AccountMeta::new(fixture.multicast_publisher_block, false),
        AccountMeta::new(fixture.tunnel_ids, false),
        AccountMeta::new(fixture.dz_prefix_block, false),
        AccountMeta::new_readonly(feed, false),
    ];
    let mut tx = create_transaction_with_extra_accounts(
        fixture.program_id,
        &DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: fixture.user_ip,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        }),
        &accounts,
        &fixture.payer,
        &[],
    );
    tx.try_sign(&[&fixture.payer], recent_blockhash).unwrap();
    fixture.banks_client.process_transaction(tx).await
}

/// Match the error structurally rather than on its debug text, so a test cannot pass because some
/// other instruction in the transaction failed or because the formatting changed.
fn assert_custom_error(err: &BanksClientError, code: u32) {
    match err {
        BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::Custom(actual),
        )) if *actual == code => {}
        other => panic!("expected Custom({code}), got {other:?}"),
    }
}

#[tokio::test]
async fn test_right_metro_joins_group_set() {
    let mut fixture = setup_feed_fixture([100, 0, 0, 20]).await;
    let (exchange, mgroup) = (fixture.exchange_pubkey, fixture.mgroup_pubkey);
    // Feed serves the device's exchange with [mgroup].
    let feed = create_feed(&mut fixture, "shreds", exchange, vec![mgroup]).await;
    set_accesspass_feeds(
        &mut fixture,
        vec![FeedSeat {
            feed_key: feed,
            max_users: 2,
            max_future_users: 2,
            current_users: 0,
            anniversary_day: 15,
            window_end: TEST_WINDOW_END,
            terminates_at: TEST_TERMINATES_AT,
        }],
    )
    .await;

    try_subscribe_with_feed(&mut fixture, feed)
        .await
        .expect("right-metro subscribe should succeed");

    let (user_pubkey, _) = get_user_pda(&fixture.program_id, &fixture.user_ip, UserType::Multicast);
    let user = get_account_data(&mut fixture.banks_client, user_pubkey)
        .await
        .expect("user exists")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.subscribers, vec![fixture.mgroup_pubkey]);
    assert!(user.holds_pass_seat);

    // The feed seat was ticked, and the user records which feed it consumed.
    let pass = get_account_data(&mut fixture.banks_client, fixture.accesspass_pubkey)
        .await
        .unwrap()
        .get_accesspass()
        .unwrap();
    assert_eq!(pass.feed_seats()[0].current_users, 1);
    // The user records which feed it consumed, so delete releases exactly that seat
    // (`release_feed_seats` iterates `feed_pks`); the decrement itself is covered by the User and
    // AccessPass unit tests.
    assert_eq!(
        user.feed_pks,
        vec![feed],
        "connect records the consumed feed on the user"
    );
}

#[tokio::test]
async fn test_wrong_metro_device_rejected() {
    let mut fixture = setup_feed_fixture([100, 0, 0, 21]).await;
    let mgroup = fixture.mgroup_pubkey;
    // Feed serves a DIFFERENT exchange, so the device's metro is not covered.
    let other_exchange = Pubkey::new_unique();
    let feed = create_feed(&mut fixture, "shreds", other_exchange, vec![mgroup]).await;
    set_accesspass_feeds(
        &mut fixture,
        vec![FeedSeat {
            feed_key: feed,
            max_users: 2,
            max_future_users: 2,
            current_users: 0,
            anniversary_day: 15,
            window_end: TEST_WINDOW_END,
            terminates_at: TEST_TERMINATES_AT,
        }],
    )
    .await;

    let err = try_subscribe_with_feed(&mut fixture, feed)
        .await
        .expect_err("wrong-metro subscribe should be rejected");
    assert_custom_error(&err, 91); // MetroMismatch
}

#[tokio::test]
async fn test_multi_feed_seat_matching_admits() {
    let mut fixture = setup_feed_fixture([100, 0, 0, 22]).await;
    let (exchange, mgroup) = (fixture.exchange_pubkey, fixture.mgroup_pubkey);
    // Two feeds: one serving a bogus metro, one serving the device's metro.
    let feed_other = create_feed(&mut fixture, "tokyo", Pubkey::new_unique(), vec![mgroup]).await;
    let feed_match = create_feed(&mut fixture, "fra", exchange, vec![mgroup]).await;
    set_accesspass_feeds(
        &mut fixture,
        vec![
            FeedSeat {
                feed_key: feed_other,
                max_users: 1,
                max_future_users: 1,
                current_users: 0,
                anniversary_day: 15,
                window_end: TEST_WINDOW_END,
                terminates_at: TEST_TERMINATES_AT,
            },
            FeedSeat {
                feed_key: feed_match,
                max_users: 1,
                max_future_users: 1,
                current_users: 0,
                anniversary_day: 15,
                window_end: TEST_WINDOW_END,
                terminates_at: TEST_TERMINATES_AT,
            },
        ],
    )
    .await;

    // Subscribing with the matching feed succeeds.
    try_subscribe_with_feed(&mut fixture, feed_match)
        .await
        .expect("subscribe via the matching feed should succeed");

    let pass = get_account_data(&mut fixture.banks_client, fixture.accesspass_pubkey)
        .await
        .unwrap()
        .get_accesspass()
        .unwrap();
    let matched = pass
        .feed_seats()
        .iter()
        .find(|s| s.feed_key == feed_match)
        .unwrap();
    assert_eq!(matched.current_users, 1);
}

#[tokio::test]
async fn test_group_not_in_feed_rejected() {
    let mut fixture = setup_feed_fixture([100, 0, 0, 23]).await;
    let exchange = fixture.exchange_pubkey;
    // Feed serves the device's metro but with a different group set, so the target mgroup is not
    // joinable.
    let other_group = create_second_group(&mut fixture).await;
    let feed = create_feed(&mut fixture, "shreds", exchange, vec![other_group]).await;
    set_accesspass_feeds(
        &mut fixture,
        vec![FeedSeat {
            feed_key: feed,
            max_users: 2,
            max_future_users: 2,
            current_users: 0,
            anniversary_day: 15,
            window_end: TEST_WINDOW_END,
            terminates_at: TEST_TERMINATES_AT,
        }],
    )
    .await;

    let err = try_subscribe_with_feed(&mut fixture, feed)
        .await
        .expect_err("group outside the feed should be rejected");
    assert_custom_error(&err, 94); // GroupNotInFeed
}

// ============================================================================
// Batch (extra_group_count) tests
// ============================================================================

/// Create a second activated multicast group in the fixture's environment.
async fn create_second_group(fixture: &mut FeedFixture) -> Pubkey {
    let gs = get_globalstate(&mut fixture.banks_client, fixture.globalstate_pubkey).await;
    let (mgroup2_pubkey, _) = get_multicastgroup_pda(&fixture.program_id, gs.account_index + 1);
    let recent_blockhash = fixture.banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut fixture.banks_client,
        recent_blockhash,
        fixture.program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "group2".to_string(),
            max_bandwidth: 1000,
            owner: fixture.payer.pubkey(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(mgroup2_pubkey, false),
            AccountMeta::new(fixture.globalstate_pubkey, false),
            AccountMeta::new(
                get_resource_extension_pda(&fixture.program_id, ResourceType::MulticastGroupBlock)
                    .0,
                false,
            ),
        ],
        &fixture.payer,
    )
    .await;
    mgroup2_pubkey
}

/// Attempt a batch CreateSubscribeUser (subscriber) with one extra group; the extra
/// group account sits between the dz_prefix block and the feed.
async fn try_subscribe_batch_with_feed(
    fixture: &mut FeedFixture,
    feed: Pubkey,
    extra_group: Pubkey,
) -> Result<(), BanksClientError> {
    let recent_blockhash = wait_for_new_blockhash(&mut fixture.banks_client).await;
    let (user_pubkey, _) = get_user_pda(&fixture.program_id, &fixture.user_ip, UserType::Multicast);
    let accounts = vec![
        AccountMeta::new(user_pubkey, false),
        AccountMeta::new(fixture.device_pubkey, false),
        AccountMeta::new(fixture.mgroup_pubkey, false),
        AccountMeta::new(fixture.accesspass_pubkey, false),
        AccountMeta::new(fixture.globalstate_pubkey, false),
        AccountMeta::new(fixture.user_tunnel_block, false),
        AccountMeta::new(fixture.multicast_publisher_block, false),
        AccountMeta::new(fixture.tunnel_ids, false),
        AccountMeta::new(fixture.dz_prefix_block, false),
        AccountMeta::new(extra_group, false),
        AccountMeta::new_readonly(feed, false),
    ];
    let mut tx = create_transaction_with_extra_accounts(
        fixture.program_id,
        &DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: fixture.user_ip,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 1,
        }),
        &accounts,
        &fixture.payer,
        &[],
    );
    tx.try_sign(&[&fixture.payer], recent_blockhash).unwrap();
    fixture.banks_client.process_transaction(tx).await
}

/// A batch EdgeSeat create where every group is in the feed's set succeeds, with the
/// seat ticked exactly once (per-user-per-feed, not per-group).
#[tokio::test]
async fn test_batch_within_feed_group_set_ticks_seat_once() {
    let mut fixture = setup_feed_fixture([100, 0, 0, 24]).await;
    let mgroup2 = create_second_group(&mut fixture).await;
    let (exchange, mgroup) = (fixture.exchange_pubkey, fixture.mgroup_pubkey);
    // Feed serves the device's exchange with BOTH groups.
    let feed = create_feed(&mut fixture, "shreds", exchange, vec![mgroup, mgroup2]).await;
    set_accesspass_feeds(
        &mut fixture,
        vec![FeedSeat {
            feed_key: feed,
            max_users: 2,
            max_future_users: 2,
            current_users: 0,
            anniversary_day: 15,
            window_end: TEST_WINDOW_END,
            terminates_at: TEST_TERMINATES_AT,
        }],
    )
    .await;

    try_subscribe_batch_with_feed(&mut fixture, feed, mgroup2)
        .await
        .expect("batch subscribe within the feed's group set should succeed");

    let (user_pubkey, _) = get_user_pda(&fixture.program_id, &fixture.user_ip, UserType::Multicast);
    let user = get_account_data(&mut fixture.banks_client, user_pubkey)
        .await
        .expect("user exists")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.subscribers, vec![fixture.mgroup_pubkey, mgroup2]);

    // One seat tick for the whole batch: the seat is per-user-per-feed.
    let pass = get_account_data(&mut fixture.banks_client, fixture.accesspass_pubkey)
        .await
        .unwrap()
        .get_accesspass()
        .unwrap();
    assert_eq!(pass.feed_seats()[0].current_users, 1);
}

/// A batch EdgeSeat create with an extra group outside the feed's set is rejected
/// with GroupNotInFeed and rolls back atomically — including the seat tick.
#[tokio::test]
async fn test_batch_extra_group_not_in_feed_rejected_and_seat_not_ticked() {
    let mut fixture = setup_feed_fixture([100, 0, 0, 25]).await;
    let mgroup2 = create_second_group(&mut fixture).await;
    let (exchange, mgroup) = (fixture.exchange_pubkey, fixture.mgroup_pubkey);
    // Feed serves the device's exchange with only the primary group.
    let feed = create_feed(&mut fixture, "shreds", exchange, vec![mgroup]).await;
    set_accesspass_feeds(
        &mut fixture,
        vec![FeedSeat {
            feed_key: feed,
            max_users: 2,
            max_future_users: 2,
            current_users: 0,
            anniversary_day: 15,
            window_end: TEST_WINDOW_END,
            terminates_at: TEST_TERMINATES_AT,
        }],
    )
    .await;

    let err = try_subscribe_batch_with_feed(&mut fixture, feed, mgroup2)
        .await
        .expect_err("extra group outside the feed's set should be rejected");
    assert_custom_error(&err, 94); // GroupNotInFeed

    // The whole transaction rolled back: no user, no seat consumed.
    let (user_pubkey, _) = get_user_pda(&fixture.program_id, &fixture.user_ip, UserType::Multicast);
    assert!(
        get_account_data(&mut fixture.banks_client, user_pubkey)
            .await
            .is_none(),
        "user account must not be created on a failed batch"
    );
    let pass = get_account_data(&mut fixture.banks_client, fixture.accesspass_pubkey)
        .await
        .unwrap()
        .get_accesspass()
        .unwrap();
    assert_eq!(
        pass.feed_seats()[0].current_users,
        0,
        "seat tick must roll back with the failed batch"
    );
}

/// A feed that is not publishing admits no new subscriber, even with a paid seat provisioned and
/// the right metro. This is what makes retire, halt, and slashing take effect on the subscriber
/// side without walking every access pass: the status is checked where the seat is spent.
#[tokio::test]
async fn test_non_active_feed_admits_no_subscriber() {
    let mut fixture = setup_feed_fixture([100, 0, 0, 26]).await;
    let (exchange, mgroup) = (fixture.exchange_pubkey, fixture.mgroup_pubkey);
    let feed = create_bonded_feed(&mut fixture, "halted", exchange, vec![mgroup]).await;
    let recent_blockhash = fixture.banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut fixture.banks_client,
        recent_blockhash,
        fixture.program_id,
        DoubleZeroInstruction::HaltFeed(FeedHaltArgs {}),
        vec![
            AccountMeta::new(feed, false),
            AccountMeta::new(fixture.globalstate_pubkey, false),
        ],
        &fixture.payer,
    )
    .await;

    // A seat provisioner sells a seat on the halted feed, which `SetAccessPassFeeds` allows: it
    // refuses only a retiring or retired feed. Holding the seat is legitimate; connecting while
    // the feed is halted is not.
    set_accesspass_feeds(
        &mut fixture,
        vec![FeedSeat {
            feed_key: feed,
            max_users: 2,
            max_future_users: 2,
            current_users: 0,
            anniversary_day: 15,
            window_end: TEST_WINDOW_END,
            terminates_at: TEST_TERMINATES_AT,
        }],
    )
    .await;

    let err = try_subscribe_with_feed(&mut fixture, feed)
        .await
        .expect_err("a halted feed should admit no subscriber");
    assert_custom_error(&err, 123); // FeedNotActive

    // The seat was not spent, so the subscriber keeps what they paid for.
    let pass = get_account_data(&mut fixture.banks_client, fixture.accesspass_pubkey)
        .await
        .unwrap()
        .get_accesspass()
        .unwrap();
    assert_eq!(pass.feed_seats()[0].current_users, 0);
}

/// A retiring feed still admits its subscribers, which is the whole point of the notice. RFC-29
/// gives seat holders thirty days before publication stops; refusing them here would end the
/// service on the day the notice starts and leave the notice protecting nobody who can reconnect.
///
/// The companion half, that no new seat is sold during the notice, lives in
/// `set_access_pass_feeds_test.rs`.
#[tokio::test]
async fn test_a_retiring_feed_still_admits_its_seat_holders() {
    let mut fixture = setup_feed_fixture([100, 0, 0, 27]).await;
    let (exchange, mgroup) = (fixture.exchange_pubkey, fixture.mgroup_pubkey);
    let feed = create_feed(&mut fixture, "closing", exchange, vec![mgroup]).await;
    set_accesspass_feeds(
        &mut fixture,
        vec![FeedSeat {
            feed_key: feed,
            max_users: 2,
            max_future_users: 2,
            current_users: 0,
            anniversary_day: 15,
            window_end: TEST_WINDOW_END,
            terminates_at: TEST_TERMINATES_AT,
        }],
    )
    .await;

    let recent_blockhash = wait_for_new_blockhash(&mut fixture.banks_client).await;
    execute_transaction(
        &mut fixture.banks_client,
        recent_blockhash,
        fixture.program_id,
        DoubleZeroInstruction::RetireFeed(FeedRetireArgs {}),
        vec![
            AccountMeta::new(feed, false),
            AccountMeta::new(fixture.globalstate_pubkey, false),
        ],
        &fixture.payer,
    )
    .await;
    let retiring = get_account_data(&mut fixture.banks_client, feed)
        .await
        .expect("feed exists")
        .get_feed()
        .unwrap();
    assert_eq!(retiring.status, FeedStatus::Retiring);

    try_subscribe_with_feed(&mut fixture, feed)
        .await
        .expect("a retiring feed should still admit its seat holders");

    let pass = get_account_data(&mut fixture.banks_client, fixture.accesspass_pubkey)
        .await
        .unwrap()
        .get_accesspass()
        .unwrap();
    assert_eq!(pass.feed_seats()[0].current_users, 1);
}

async fn make_group_private(fixture: &mut FeedFixture, mgroup: Pubkey) {
    let recent_blockhash = fixture.banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut fixture.banks_client,
        recent_blockhash,
        fixture.program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
            private: Some(true),
            max_publishers: Some(10),
            max_subscribers: Some(10),
            ..Default::default()
        }),
        vec![
            AccountMeta::new(mgroup, false),
            AccountMeta::new(fixture.globalstate_pubkey, false),
        ],
        &fixture.payer,
    )
    .await;
}

async fn add_group_to_subscriber_allowlist(fixture: &mut FeedFixture, mgroup: Pubkey) {
    let recent_blockhash = fixture.banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut fixture.banks_client,
        recent_blockhash,
        fixture.program_id,
        DoubleZeroInstruction::AddMulticastGroupSubAllowlist(AddMulticastGroupSubAllowlistArgs {
            client_ip: fixture.user_ip,
            user_payer: fixture.payer.pubkey(),
        }),
        vec![
            AccountMeta::new(mgroup, false),
            AccountMeta::new(fixture.accesspass_pubkey, false),
            AccountMeta::new(fixture.globalstate_pubkey, false),
            AccountMeta::new(fixture.payer.pubkey(), false),
        ],
        &fixture.payer,
    )
    .await;
}

async fn try_subscribe_without_feed(
    fixture: &mut FeedFixture,
    extra_groups: &[Pubkey],
) -> Result<(), BanksClientError> {
    let recent_blockhash = wait_for_new_blockhash(&mut fixture.banks_client).await;
    let (user_pubkey, _) = get_user_pda(&fixture.program_id, &fixture.user_ip, UserType::Multicast);
    let mut accounts = vec![
        AccountMeta::new(user_pubkey, false),
        AccountMeta::new(fixture.device_pubkey, false),
        AccountMeta::new(fixture.mgroup_pubkey, false),
        AccountMeta::new(fixture.accesspass_pubkey, false),
        AccountMeta::new(fixture.globalstate_pubkey, false),
        AccountMeta::new(fixture.user_tunnel_block, false),
        AccountMeta::new(fixture.multicast_publisher_block, false),
        AccountMeta::new(fixture.tunnel_ids, false),
        AccountMeta::new(fixture.dz_prefix_block, false),
    ];
    accounts.extend(
        extra_groups
            .iter()
            .map(|group| AccountMeta::new(*group, false)),
    );
    let mut tx = create_transaction_with_extra_accounts(
        fixture.program_id,
        &DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
            user_type: UserType::Multicast,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: fixture.user_ip,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: extra_groups.len() as u8,
        }),
        &accounts,
        &fixture.payer,
        &[],
    );
    tx.try_sign(&[&fixture.payer], recent_blockhash).unwrap();
    fixture.banks_client.process_transaction(tx).await
}

#[tokio::test]
async fn test_private_group_joins_without_feed_or_pass_seat() {
    let mut fixture = setup_feed_fixture([100, 0, 0, 40]).await;
    let mgroup = fixture.mgroup_pubkey;
    make_group_private(&mut fixture, mgroup).await;
    add_group_to_subscriber_allowlist(&mut fixture, mgroup).await;

    try_subscribe_without_feed(&mut fixture, &[])
        .await
        .expect("a private group needs no feed");

    let (user_pubkey, _) = get_user_pda(&fixture.program_id, &fixture.user_ip, UserType::Multicast);
    let user = get_account_data(&mut fixture.banks_client, user_pubkey)
        .await
        .expect("user exists")
        .get_user()
        .unwrap();
    assert_eq!(user.status, UserStatus::Activated);
    assert_eq!(user.subscribers, vec![mgroup]);
    assert!(user.feed_pks.is_empty());
    assert!(!user.holds_pass_seat);

    let pass = get_account_data(&mut fixture.banks_client, fixture.accesspass_pubkey)
        .await
        .unwrap()
        .get_accesspass()
        .unwrap();
    assert_eq!(pass.public_multicast_user_count, 0);
    assert_eq!(pass.connection_count, 1);

    let group = get_account_data(&mut fixture.banks_client, mgroup)
        .await
        .unwrap()
        .get_multicastgroup()
        .unwrap();
    assert_eq!(group.subscriber_count, 1);
}

#[tokio::test]
async fn test_private_group_not_on_allowlist_rejected() {
    let mut fixture = setup_feed_fixture([100, 0, 0, 41]).await;
    let mgroup = fixture.mgroup_pubkey;
    make_group_private(&mut fixture, mgroup).await;

    let err = try_subscribe_without_feed(&mut fixture, &[])
        .await
        .unwrap_err();
    assert_custom_error(&err, custom_code(DoubleZeroError::NotAllowed));
}

#[tokio::test]
async fn test_group_that_is_not_private_still_needs_a_feed() {
    let mut fixture = setup_feed_fixture([100, 0, 0, 42]).await;
    let mgroup = fixture.mgroup_pubkey;
    add_group_to_subscriber_allowlist(&mut fixture, mgroup).await;

    let err = try_subscribe_without_feed(&mut fixture, &[])
        .await
        .unwrap_err();
    assert_custom_error(&err, custom_code(DoubleZeroError::FeedAccountRequired));
}

#[tokio::test]
async fn test_private_group_with_feed_group_needs_a_feed() {
    let mut fixture = setup_feed_fixture([100, 0, 0, 43]).await;
    let mgroup = fixture.mgroup_pubkey;
    make_group_private(&mut fixture, mgroup).await;
    add_group_to_subscriber_allowlist(&mut fixture, mgroup).await;
    let feed_group = create_second_group(&mut fixture).await;

    let err = try_subscribe_without_feed(&mut fixture, &[feed_group])
        .await
        .unwrap_err();
    assert_custom_error(&err, custom_code(DoubleZeroError::FeedAccountRequired));

    let (user_pubkey, _) = get_user_pda(&fixture.program_id, &fixture.user_ip, UserType::Multicast);
    assert!(get_account_data(&mut fixture.banks_client, user_pubkey)
        .await
        .is_none());
}

#[tokio::test]
async fn test_feed_group_with_private_extra_group_joins_both() {
    let mut fixture = setup_feed_fixture([100, 0, 0, 44]).await;
    let (exchange, mgroup) = (fixture.exchange_pubkey, fixture.mgroup_pubkey);
    let feed = create_feed(&mut fixture, "shreds", exchange, vec![mgroup]).await;
    set_accesspass_feeds(
        &mut fixture,
        vec![FeedSeat {
            feed_key: feed,
            max_users: 2,
            max_future_users: 2,
            current_users: 0,
            anniversary_day: 15,
            window_end: TEST_WINDOW_END,
            terminates_at: TEST_TERMINATES_AT,
        }],
    )
    .await;
    let private_group = create_second_group(&mut fixture).await;
    make_group_private(&mut fixture, private_group).await;
    add_group_to_subscriber_allowlist(&mut fixture, private_group).await;

    try_subscribe_batch_with_feed(&mut fixture, feed, private_group)
        .await
        .expect("a feed group and a private group join in one create");

    let (user_pubkey, _) = get_user_pda(&fixture.program_id, &fixture.user_ip, UserType::Multicast);
    let user = get_account_data(&mut fixture.banks_client, user_pubkey)
        .await
        .expect("user exists")
        .get_user()
        .unwrap();
    assert_eq!(user.subscribers, vec![mgroup, private_group]);
    assert_eq!(user.feed_pks, vec![feed]);

    let pass = get_account_data(&mut fixture.banks_client, fixture.accesspass_pubkey)
        .await
        .unwrap()
        .get_accesspass()
        .unwrap();
    assert_eq!(pass.feed_seats()[0].current_users, 1);
    assert_eq!(pass.public_multicast_user_count, 1);
}
