//! Halt and resume, and every transition they refuse (RFC-29 D1).
//!
//! The status field and the gate that reads it landed in A5. What was missing was any way to move
//! the status, so a bonded feed sat in `Pending` for life and no feed could stop publishing.

use doublezero_serviceability::{
    entrypoint::process_instruction,
    error::DoubleZeroError,
    instructions::DoubleZeroInstruction,
    pda::{get_bond_mirror_pda, get_feed_name_index_pda, get_feed_pda, get_globalstate_pda},
    processors::{
        feed::{
            activate::FeedActivateArgs,
            create::FeedCreateArgs,
            delete::FeedDeleteArgs,
            finalize_retirement::FeedFinalizeRetirementArgs,
            halt::FeedHaltArgs,
            resume::FeedResumeArgs,
            retire::{FeedRetireArgs, RETIREMENT_NOTICE_SECONDS},
        },
        globalstate::setfeatureflags::SetFeatureFlagsArgs,
    },
    state::{
        accounttype::AccountType,
        bond_mirror::{BondMirror, BondTier},
        feature_flags::FeatureFlag,
        feed::{Feed, FeedChain, FeedStatus},
        globalstate::GlobalState,
        index::Index,
    },
};
use solana_program_test::*;
use solana_sdk::{
    account::Account,
    instruction::AccountMeta,
    pubkey::Pubkey,
    signature::{Keypair, Signer},
};

mod test_helpers;
use test_helpers::*;

const ONE_GBPS: u64 = 1_000_000_000;

/// The accounts every lifecycle instruction takes. The harness appends payer and system program.
fn feed_accounts(feed: Pubkey, globalstate: Pubkey) -> Vec<AccountMeta> {
    vec![
        AccountMeta::new(feed, false),
        AccountMeta::new(globalstate, false),
    ]
}

async fn feed_status(banks_client: &mut BanksClient, feed: Pubkey) -> FeedStatus {
    get_account_data(banks_client, feed)
        .await
        .expect("the feed should exist")
        .get_feed()
        .expect("it should be a feed")
        .status
}

async fn feed_groups(banks_client: &mut BanksClient, feed: Pubkey) -> Vec<Pubkey> {
    get_account_data(banks_client, feed)
        .await
        .expect("the feed should exist")
        .get_feed()
        .expect("it should be a feed")
        .groups
}

/// A catalog feed: no builder, so it is `Active` the moment it is created.
async fn catalog_feed(code: &str) -> (BanksClient, Pubkey, Keypair, Pubkey, Pubkey) {
    let program_id = Pubkey::new_unique();
    let (mut banks_client, payer, recent_blockhash) =
        init_test_with_accounts(program_id, &[]).await;
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let (globalstate, _) = get_globalstate_pda(&program_id);
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let exchange = Pubkey::new_unique();
    let (feed, _) = get_feed_pda(&program_id, code, &exchange);
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: code.to_string(),
            name: "Catalog".to_string(),
            exchange,
            group_count: 1,
            ..Default::default()
        }),
        feed_accounts(feed, globalstate),
        &payer,
        &[
            group_metas(&groups),
            vec![feed_name_meta(&program_id, "Catalog")],
        ]
        .concat(),
    )
    .await;

    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Active,
        "a catalog feed is sellable on creation"
    );

    (banks_client, program_id, payer, globalstate, feed)
}

/// A bonded feed, whose builder is a key the test can sign with. It is created `Active`: the bond
/// that admits the create is the admission.
async fn bonded_feed_owned_by(
    builder: &Keypair,
    code: &str,
) -> (BanksClient, Pubkey, Keypair, Pubkey, Pubkey, Pubkey) {
    let program_id = Pubkey::new_unique();
    let bond_ref = Pubkey::new_unique();
    let (mirror, bump) = get_bond_mirror_pda(&program_id, &bond_ref);

    let mirror_data = borsh::to_vec(&BondMirror {
        account_type: AccountType::BondMirror,
        owner: Pubkey::new_unique(),
        bump_seed: bump,
        bond_ref,
        builder: builder.pubkey(),
        tier: BondTier::UpTo1Gbps,
        committed_rate_bits_per_sec: ONE_GBPS,
        source_slot: 1,
        relayer: Pubkey::new_unique(),
        feed_key: Pubkey::default(),
        groups_created: 0,
        feeds_created: 0,
        stream_code_hash: [0; 32],
    })
    .unwrap();

    let (mut banks_client, payer, recent_blockhash) =
        init_test_with_accounts(program_id, &[(mirror, mirror_data)]).await;
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let (globalstate, _) = get_globalstate_pda(&program_id);
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetFeatureFlags(SetFeatureFlagsArgs {
            feature_flags: FeatureFlag::AllowBondedFeeds.to_mask(),
        }),
        vec![AccountMeta::new(get_globalstate_pda(&program_id).0, false)],
        &payer,
    )
    .await;

    let exchange = create_exchange(&mut banks_client, program_id, &payer).await;
    let (feed, _) = get_feed_pda(&program_id, code, &exchange);
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: code.to_string(),
            name: "Bonded".to_string(),
            exchange,
            group_count: 1,
            builder: builder.pubkey(),
            bond_ref,
            spec_id: "top-of-book@v1.0.0".to_string(),
            sla_hash: [9u8; 32],
            committed_rate_bits_per_sec: ONE_GBPS,
            ..Default::default()
        }),
        feed_accounts(feed, globalstate),
        &payer,
        &[
            AccountMeta::new(groups[0], false),
            AccountMeta::new(mirror, false),
            feed_name_meta(&program_id, "Bonded"),
            AccountMeta::new_readonly(exchange, false),
        ],
    )
    .await;

    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Active,
        "a bonded feed is admitted by its bond"
    );

    (banks_client, program_id, payer, globalstate, feed, mirror)
}

/// Halt stops publication and resume starts it again, both reversible and neither terminal.
#[tokio::test]
async fn test_a_feed_halts_and_resumes() {
    let (mut banks_client, program_id, payer, globalstate, feed) = catalog_feed("cycle").await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::HaltFeed(FeedHaltArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
    )
    .await;
    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Halted
    );

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::ResumeFeed(FeedResumeArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
    )
    .await;
    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Active,
        "halt is reversible, which is what makes it not retirement"
    );

    // Everything else about the feed is untouched. Halt is a status change, not an edit.
    let feed_account: Feed = get_account_data(&mut banks_client, feed)
        .await
        .unwrap()
        .get_feed()
        .unwrap();
    assert_eq!(feed_account.name, "Catalog");
    assert_eq!(feed_account.groups.len(), 1);
}

/// Halting twice is refused rather than quietly accepted, so a caller cannot mistake a no-op for
/// having stopped something.
#[tokio::test]
async fn test_halting_a_halted_feed_is_refused() {
    let (mut banks_client, program_id, payer, globalstate, feed) = catalog_feed("twice").await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::HaltFeed(FeedHaltArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
    )
    .await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::HaltFeed(FeedHaltArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNotHaltable));
}

/// Resuming a feed that never halted is refused for the same reason.
#[tokio::test]
async fn test_resuming_an_active_feed_is_refused() {
    let (mut banks_client, program_id, payer, globalstate, feed) = catalog_feed("running").await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::ResumeFeed(FeedResumeArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNotResumable));
}

/// A `Pending` feed is not publishing, so there is nothing to halt and nothing to resume.
#[tokio::test]
async fn test_a_pending_feed_neither_halts_nor_resumes() {
    let builder = test_payer();
    let (mut banks_client, program_id, payer, globalstate, feed, _mirror) =
        pending_feed_owned_by(&builder, "waiting").await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::HaltFeed(FeedHaltArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNotHaltable));

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::ResumeFeed(FeedResumeArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNotResumable));
}

/// The builder is authorized on its own feed, and a stranger is not.
///
/// The stranger goes first, so its refusal is about who signed and not about the feed's status.
#[tokio::test]
async fn test_the_builder_is_authorized_on_its_own_feed() {
    let builder = test_payer();
    let (mut banks_client, program_id, _payer, globalstate, feed, _mirror) =
        bonded_feed_owned_by(&builder, "mine").await;

    let stranger = Keypair::new();
    transfer(&mut banks_client, &builder, &stranger.pubkey(), 10_000_000).await;
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::HaltFeed(FeedHaltArgs {}),
        feed_accounts(feed, globalstate),
        &stranger,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::HaltFeed(FeedHaltArgs {}),
        feed_accounts(feed, globalstate),
        &builder,
    )
    .await;
    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Halted
    );
}

/// A bonded feed in `status`, seeded at genesis, with the mirror that covers it.
///
/// Written rather than driven, so a test names the one transition it exercises. `Pending` has no
/// other way in: `CreateFeed` starts every feed `Active`, so only a feed created before that
/// change is `Pending`, and `ActivateFeed` and the instant retirement exist for those.
fn seeded_feed(
    program_id: Pubkey,
    code: &str,
    exchange: Pubkey,
    builder: Pubkey,
    status: FeedStatus,
    halted_by: Pubkey,
    bond_ref: Pubkey,
) -> (Pubkey, Vec<u8>, Pubkey, Vec<u8>) {
    let (feed_key, bump) = get_feed_pda(&program_id, code, &exchange);
    let feed = Feed {
        account_type: AccountType::Feed,
        owner: Pubkey::new_unique(),
        bump_seed: bump,
        code: code.to_string(),
        name: "Seeded".to_string(),
        exchange,
        groups: vec![Pubkey::new_unique()],
        builder,
        bond_ref,
        spec_id: "top-of-book@v1.0.0".to_string(),
        sla_hash: [9u8; 32],
        committed_rate_bits_per_sec: ONE_GBPS,
        status,
        halted_by,
        retires_at: 0,
        feed_chain: FeedChain::Unspecified,
    };

    let (mirror_key, mirror_bump) = get_bond_mirror_pda(&program_id, &bond_ref);
    let mirror = BondMirror {
        account_type: AccountType::BondMirror,
        owner: Pubkey::new_unique(),
        bump_seed: mirror_bump,
        bond_ref,
        builder,
        tier: BondTier::UpTo1Gbps,
        committed_rate_bits_per_sec: ONE_GBPS,
        source_slot: 1,
        relayer: Pubkey::new_unique(),
        // The feed already holds the claim; this is not a creation.
        feed_key,
        groups_created: 0,
        feeds_created: 0,
        stream_code_hash: [0; 32],
    };

    (
        feed_key,
        borsh::to_vec(&feed).unwrap(),
        mirror_key,
        borsh::to_vec(&mirror).unwrap(),
    )
}

/// Who sends the `HaltFeed` that `cluster_with_halted_feed` drives.
#[derive(Clone, Copy)]
enum Halter {
    Builder,
    // The cluster's payer, which holds the foundation role.
    Operator,
}

/// Bring up a cluster holding one bonded feed, created and then halted through real instructions,
/// with the mirror that covers it. The program writes `halted_by`, so the resume rules are tested
/// against what `HaltFeed` records rather than a value the test chose.
async fn cluster_with_halted_feed(
    code: &str,
    builder: &Keypair,
    halter: Halter,
) -> (BanksClient, Pubkey, Keypair, Pubkey, Pubkey, Pubkey) {
    let (mut banks_client, program_id, payer, globalstate, feed, mirror) =
        bonded_feed_owned_by(builder, code).await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::HaltFeed(FeedHaltArgs {}),
        feed_accounts(feed, globalstate),
        match halter {
            Halter::Builder => builder,
            Halter::Operator => &payer,
        },
    )
    .await;
    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Halted
    );

    (banks_client, program_id, payer, globalstate, feed, mirror)
}

/// A bonded feed left in `Pending`, with its mirror and bonded feeds turned on, shaped like
/// `bonded_feed_owned_by`'s answer so a test can swap one for the other.
async fn pending_feed_owned_by(
    builder: &Keypair,
    code: &str,
) -> (BanksClient, Pubkey, Keypair, Pubkey, Pubkey, Pubkey) {
    let program_id = Pubkey::new_unique();
    let (feed_key, feed_data, mirror_key, mirror_data) = seeded_feed(
        program_id,
        code,
        Pubkey::new_unique(),
        builder.pubkey(),
        FeedStatus::Pending,
        Pubkey::default(),
        Pubkey::new_unique(),
    );

    let (mut banks_client, payer, recent_blockhash) = init_test_with_accounts(
        program_id,
        &[(feed_key, feed_data), (mirror_key, mirror_data)],
    )
    .await;
    init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let (globalstate, _) = get_globalstate_pda(&program_id);

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetFeatureFlags(SetFeatureFlagsArgs {
            feature_flags: FeatureFlag::AllowBondedFeeds.to_mask(),
        }),
        vec![AccountMeta::new(globalstate, false)],
        &payer,
    )
    .await;

    (
        banks_client,
        program_id,
        payer,
        globalstate,
        feed_key,
        mirror_key,
    )
}

/// An operator's halt is not the builder's to lift.
///
/// Without this, an operator's halt buys nothing: the builder resumes the moment it lands.
/// `Retired` is unreachable until D2 and `DeleteFeed` refuses a bonded feed, so the halt is the
/// only lever an operator has, and a builder that can undo it leaves no lever at all.
#[tokio::test]
async fn test_a_builder_cannot_lift_an_operator_halt() {
    let builder = test_payer();
    let (mut banks_client, program_id, _payer, globalstate, feed, mirror) =
        cluster_with_halted_feed("seized", &builder, Halter::Operator).await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::ResumeFeed(FeedResumeArgs {}),
        feed_accounts(feed, globalstate),
        &builder,
        &[AccountMeta::new_readonly(mirror, false)],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));

    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Halted,
        "the halt stands"
    );
}

/// A builder's own halt is the builder's to lift, which is the source rotation RFC-29 asks for.
#[tokio::test]
async fn test_a_builder_lifts_its_own_halt() {
    let builder = test_payer();
    let (mut banks_client, program_id, _payer, globalstate, feed, mirror) =
        cluster_with_halted_feed("rotate", &builder, Halter::Builder).await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::ResumeFeed(FeedResumeArgs {}),
        feed_accounts(feed, globalstate),
        &builder,
        &[AccountMeta::new_readonly(mirror, false)],
    )
    .await;

    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Active
    );
}

/// Resume re-proves the cover. A bond corrected downward while the feed sat halted must not let
/// it publish again at a rate the bond no longer backs.
#[tokio::test]
async fn test_a_feed_cannot_resume_beyond_its_bond() {
    let builder = test_payer();
    let program_id = Pubkey::new_unique();
    let bond_ref = Pubkey::new_unique();
    let (feed_key, feed_data, mirror_key, _) = seeded_feed(
        program_id,
        "shrunk",
        Pubkey::new_unique(),
        builder.pubkey(),
        FeedStatus::Halted,
        builder.pubkey(),
        bond_ref,
    );

    // The same mirror, corrected down to a tier that no longer covers the feed's rate.
    let (_, mirror_bump) = get_bond_mirror_pda(&program_id, &bond_ref);
    let shrunk = borsh::to_vec(&BondMirror {
        account_type: AccountType::BondMirror,
        owner: Pubkey::new_unique(),
        bump_seed: mirror_bump,
        bond_ref,
        builder: builder.pubkey(),
        tier: BondTier::None,
        committed_rate_bits_per_sec: 0,
        source_slot: 2,
        relayer: Pubkey::new_unique(),
        feed_key,
        groups_created: 0,
        feeds_created: 0,
        stream_code_hash: [0; 32],
    })
    .unwrap();

    let (mut banks_client, payer, recent_blockhash) =
        init_test_with_accounts(program_id, &[(feed_key, feed_data), (mirror_key, shrunk)]).await;
    init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let (globalstate, _) = get_globalstate_pda(&program_id);

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::ResumeFeed(FeedResumeArgs {}),
        feed_accounts(feed_key, globalstate),
        &builder,
        &[AccountMeta::new_readonly(mirror_key, false)],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::BondDoesNotCoverRate));
}

/// One bond backs one stream in two metros. The second metro's feed halts and resumes on that
/// bond, though the mirror's `feed_key` names the first feed.
#[tokio::test]
async fn test_the_second_metro_feed_halts_and_resumes() {
    let builder = test_payer();
    let (mut banks_client, program_id, payer, globalstate, first, mirror) =
        bonded_feed_owned_by(&builder, "perps").await;
    let group = feed_groups(&mut banks_client, first).await[0];
    let bond_ref = feed_of(&mut banks_client, first).await.bond_ref;

    let exchange = create_exchange(&mut banks_client, program_id, &payer).await;
    let (second, _) = get_feed_pda(&program_id, "perps", &exchange);
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: "perps".to_string(),
            name: "Bonded".to_string(),
            exchange,
            group_count: 1,
            builder: builder.pubkey(),
            bond_ref,
            spec_id: "top-of-book@v1.0.0".to_string(),
            sla_hash: [9u8; 32],
            committed_rate_bits_per_sec: ONE_GBPS,
            ..Default::default()
        }),
        feed_accounts(second, globalstate),
        &payer,
        &[
            AccountMeta::new(group, false),
            AccountMeta::new(mirror, false),
            AccountMeta::new_readonly(exchange, false),
        ],
    )
    .await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::HaltFeed(FeedHaltArgs {}),
        feed_accounts(second, globalstate),
        &builder,
    )
    .await;
    assert_eq!(
        feed_status(&mut banks_client, second).await,
        FeedStatus::Halted
    );

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::ResumeFeed(FeedResumeArgs {}),
        feed_accounts(second, globalstate),
        &builder,
        &[AccountMeta::new_readonly(mirror, false)],
    )
    .await;
    assert_eq!(
        feed_status(&mut banks_client, second).await,
        FeedStatus::Active
    );
}

/// A mirror written before the stream fields existed names its one feed and holds no stream. That
/// feed still resumes.
#[tokio::test]
async fn test_an_old_mirror_still_resumes_its_feed() {
    let builder = test_payer();
    let program_id = Pubkey::new_unique();
    let bond_ref = Pubkey::new_unique();
    let (feed_key, feed_data, mirror_key, mirror_data) = seeded_feed(
        program_id,
        "old",
        Pubkey::new_unique(),
        builder.pubkey(),
        FeedStatus::Halted,
        builder.pubkey(),
        bond_ref,
    );
    let (mut banks_client, payer, recent_blockhash) = init_test_with_accounts(
        program_id,
        &[(feed_key, feed_data), (mirror_key, mirror_data)],
    )
    .await;
    init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let (globalstate, _) = get_globalstate_pda(&program_id);

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::ResumeFeed(FeedResumeArgs {}),
        feed_accounts(feed_key, globalstate),
        &builder,
        &[AccountMeta::new_readonly(mirror_key, false)],
    )
    .await;
    assert_eq!(
        feed_status(&mut banks_client, feed_key).await,
        FeedStatus::Active
    );
}

/// An old mirror names feed "a" and holds no stream. Feed "b" in another metro sets the stream
/// from its own code. Feed "a" still halts and resumes. A third code is refused.
#[tokio::test]
async fn test_an_old_mirrors_first_feed_resumes_after_another_code_joins() {
    let builder = test_payer();
    let program_id = Pubkey::new_unique();
    let bond_ref = Pubkey::new_unique();
    let (first, feed_data, mirror, mirror_data) = seeded_feed(
        program_id,
        "a",
        Pubkey::new_unique(),
        builder.pubkey(),
        FeedStatus::Active,
        Pubkey::default(),
        bond_ref,
    );
    let (mut banks_client, payer, recent_blockhash) =
        init_test_with_accounts(program_id, &[(first, feed_data), (mirror, mirror_data)]).await;
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let (globalstate, _) = get_globalstate_pda(&program_id);
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetFeatureFlags(SetFeatureFlagsArgs {
            feature_flags: FeatureFlag::AllowBondedFeeds.to_mask(),
        }),
        vec![AccountMeta::new(globalstate, false)],
        &payer,
    )
    .await;

    let create_args = |code: &str, exchange: Pubkey| {
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: code.to_string(),
            name: "Bonded".to_string(),
            exchange,
            group_count: 1,
            builder: builder.pubkey(),
            bond_ref,
            spec_id: "top-of-book@v1.0.0".to_string(),
            sla_hash: [9u8; 32],
            committed_rate_bits_per_sec: ONE_GBPS,
            ..Default::default()
        })
    };
    let extra = [
        AccountMeta::new(groups[0], false),
        AccountMeta::new(mirror, false),
    ];

    let exchange_b = create_exchange(&mut banks_client, program_id, &payer).await;
    let (second, _) = get_feed_pda(&program_id, "b", &exchange_b);
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        create_args("b", exchange_b),
        feed_accounts(second, globalstate),
        &payer,
        &[&extra[..], &[AccountMeta::new_readonly(exchange_b, false)]].concat(),
    )
    .await;

    let exchange_c = create_exchange(&mut banks_client, program_id, &payer).await;
    let (third, _) = get_feed_pda(&program_id, "c", &exchange_c);
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        create_args("c", exchange_c),
        feed_accounts(third, globalstate),
        &payer,
        &[&extra[..], &[AccountMeta::new_readonly(exchange_c, false)]].concat(),
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNotOnBondStream));

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::HaltFeed(FeedHaltArgs {}),
        feed_accounts(first, globalstate),
        &builder,
    )
    .await;
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::ResumeFeed(FeedResumeArgs {}),
        feed_accounts(first, globalstate),
        &builder,
        &[AccountMeta::new_readonly(mirror, false)],
    )
    .await;
    assert_eq!(
        feed_status(&mut banks_client, first).await,
        FeedStatus::Active
    );
}

/// A bonded feed cannot resume without its mirror. Omitting the account must not read as "no
/// bond to check".
#[tokio::test]
async fn test_a_bonded_feed_cannot_resume_without_its_mirror() {
    let builder = test_payer();
    let (mut banks_client, program_id, _payer, globalstate, feed, _mirror) =
        cluster_with_halted_feed("nomirror", &builder, Halter::Builder).await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::ResumeFeed(FeedResumeArgs {}),
        feed_accounts(feed, globalstate),
        &builder,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::BondMirrorMissing));
}

/// A feed in `Retiring`, seeded with the notice ending at `retires_at`.
///
/// Seeded rather than driven so the notice can be placed in the past or the future without moving
/// the validator's clock. The comparison against `Clock` is what these tests are about; how the
/// timestamp got there is `retire`'s business and has its own tests above.
fn retiring_feed(
    program_id: Pubkey,
    code: &str,
    exchange: Pubkey,
    builder: Pubkey,
    retires_at: i64,
) -> (Pubkey, Vec<u8>) {
    let (feed_key, bump) = get_feed_pda(&program_id, code, &exchange);
    let feed = Feed {
        account_type: AccountType::Feed,
        owner: Pubkey::new_unique(),
        bump_seed: bump,
        code: code.to_string(),
        name: "Retiring".to_string(),
        exchange,
        groups: vec![Pubkey::new_unique()],
        builder,
        bond_ref: Pubkey::new_unique(),
        spec_id: "top-of-book@v1.0.0".to_string(),
        sla_hash: [9u8; 32],
        committed_rate_bits_per_sec: ONE_GBPS,
        status: FeedStatus::Retiring,
        halted_by: Pubkey::default(),
        retires_at,
        feed_chain: FeedChain::Unspecified,
    };
    (feed_key, borsh::to_vec(&feed).unwrap())
}

async fn feed_of(banks_client: &mut BanksClient, feed: Pubkey) -> Feed {
    get_account_data(banks_client, feed)
        .await
        .expect("the feed should exist")
        .get_feed()
        .expect("it should be a feed")
}

/// Retiring an active feed starts the notice its seat holders are owed.
#[tokio::test]
async fn test_retiring_an_active_feed_starts_the_notice() {
    let (mut banks_client, program_id, payer, globalstate, feed) = catalog_feed("leaving").await;

    let before = banks_client
        .get_sysvar::<solana_sdk::clock::Clock>()
        .await
        .expect("a clock")
        .unix_timestamp;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::RetireFeed(FeedRetireArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
    )
    .await;

    let after = banks_client
        .get_sysvar::<solana_sdk::clock::Clock>()
        .await
        .expect("a clock")
        .unix_timestamp;

    let f = feed_of(&mut banks_client, feed).await;
    assert_eq!(f.status, FeedStatus::Retiring);

    // Pinned, not bounded. A one-sided `>=` is satisfied by any notice longer than thirty days,
    // so it cannot tell the intended value from `RETIREMENT_NOTICE_SECONDS * 1000`. The clock is
    // read either side of the call, so the computed value has to land in that window and nowhere
    // else.
    assert!(
        (before + RETIREMENT_NOTICE_SECONDS..=after + RETIREMENT_NOTICE_SECONDS)
            .contains(&f.retires_at),
        "retires_at {} is not now plus the notice, which was between {} and {}",
        f.retires_at,
        before + RETIREMENT_NOTICE_SECONDS,
        after + RETIREMENT_NOTICE_SECONDS
    );

    // The rest of the feed is untouched, and `halted_by` in particular is neither set nor cleared
    // by retiring.
    assert_eq!(f.halted_by, Pubkey::default());
    assert_eq!(f.name, "Catalog");
}

/// A feed that never published owes nobody notice, so its wait is zero.
///
/// It still has to be retirable: `DeleteFeed` refuses a bonded feed, so refusing here as well
/// would leave a feed that never went live with no way out at all.
#[tokio::test]
async fn test_a_pending_feed_retires_without_waiting() {
    let builder = test_payer();
    let (mut banks_client, program_id, payer, globalstate, feed, _mirror) =
        pending_feed_owned_by(&builder, "stillborn").await;

    let before = banks_client
        .get_sysvar::<solana_sdk::clock::Clock>()
        .await
        .expect("a clock")
        .unix_timestamp;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::RetireFeed(FeedRetireArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
    )
    .await;

    let f = feed_of(&mut banks_client, feed).await;
    assert_eq!(f.status, FeedStatus::Retiring);

    let now = banks_client
        .get_sysvar::<solana_sdk::clock::Clock>()
        .await
        .expect("a clock")
        .unix_timestamp;

    // Pinned rather than bounded: `<= now` is satisfied by the `i64` default, so it cannot tell a
    // zero wait from no notice written at all. A pending feed's notice is *now*, so it is positive
    // and within the window the clock allows.
    assert!(
        f.retires_at > 0 && (before..=now).contains(&f.retires_at),
        "retires_at {} is not the current time, which was between {before} and {now}",
        f.retires_at
    );
}

/// Retirement is terminal from the moment it starts. Neither lifecycle verb reopens it.
#[tokio::test]
async fn test_a_retiring_feed_neither_halts_nor_resumes() {
    let program_id = Pubkey::new_unique();
    let (feed, data) = retiring_feed(
        program_id,
        "closing",
        Pubkey::new_unique(),
        Pubkey::default(),
        i64::MAX,
    );
    let (mut banks_client, payer, recent_blockhash) =
        init_test_with_accounts(program_id, &[(feed, data)]).await;
    init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let (globalstate, _) = get_globalstate_pda(&program_id);

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::HaltFeed(FeedHaltArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNotHaltable));

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::ResumeFeed(FeedResumeArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNotResumable));

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::RetireFeed(FeedRetireArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNotRetirable));
}

/// The notice is a promise, so finalizing before it elapses is refused.
#[tokio::test]
async fn test_finalizing_before_the_notice_elapses_is_refused() {
    let program_id = Pubkey::new_unique();
    let (feed, data) = retiring_feed(
        program_id,
        "waiting",
        Pubkey::new_unique(),
        Pubkey::default(),
        i64::MAX,
    );
    let (mut banks_client, payer, recent_blockhash) =
        init_test_with_accounts(program_id, &[(feed, data)]).await;
    init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::FinalizeFeedRetirement(FeedFinalizeRetirementArgs {}),
        vec![AccountMeta::new(feed, false)],
        &payer,
        &[],
    )
    .await;
    assert_custom_at_ix0(
        &result,
        custom_code(DoubleZeroError::RetirementNoticeNotElapsed),
    );
    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Retiring
    );
}

/// Once the notice has elapsed anyone may finish the retirement.
///
/// Permissionless on purpose. The clock already decided, so this instruction can only agree with
/// it, and requiring an authority would let a feed sit in `Retiring` forever because whoever held
/// the key stopped caring. The signer here holds nothing.
#[tokio::test]
async fn test_anyone_finalizes_once_the_notice_has_elapsed() {
    let program_id = Pubkey::new_unique();
    let (feed, data) = retiring_feed(
        program_id,
        "done",
        Pubkey::new_unique(),
        Pubkey::default(),
        0,
    );
    let (mut banks_client, payer, recent_blockhash) =
        init_test_with_accounts(program_id, &[(feed, data)]).await;
    init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;

    let stranger = test_payer();
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::FinalizeFeedRetirement(FeedFinalizeRetirementArgs {}),
        vec![AccountMeta::new(feed, false)],
        &stranger,
    )
    .await;

    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Retired
    );
}

/// A feed that is not retiring has no retirement to finish.
#[tokio::test]
async fn test_finalizing_a_feed_that_is_not_retiring_is_refused() {
    let (mut banks_client, program_id, payer, _globalstate, feed) = catalog_feed("running2").await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::FinalizeFeedRetirement(FeedFinalizeRetirementArgs {}),
        vec![AccountMeta::new(feed, false)],
        &payer,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNotRetiring));
}

/// Retire then finalize, so the timestamp `retire` computes is the one `finalize` compares.
///
/// The pending path makes this free: its notice is zero, so no clock warp is needed and the two
/// instructions meet for real rather than through a seeded timestamp.
#[tokio::test]
async fn test_a_pending_feed_retires_and_finalizes_end_to_end() {
    let builder = test_payer();
    let (mut banks_client, program_id, payer, globalstate, feed, _mirror) =
        pending_feed_owned_by(&builder, "endtoend").await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::RetireFeed(FeedRetireArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
    )
    .await;
    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Retiring
    );

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::FinalizeFeedRetirement(FeedFinalizeRetirementArgs {}),
        vec![AccountMeta::new(feed, false)],
        &payer,
    )
    .await;

    let f = feed_of(&mut banks_client, feed).await;
    assert_eq!(f.status, FeedStatus::Retired);
    // Finalizing changes the status and nothing else. `retires_at` is the record of the notice
    // that was given, so it stays.
    assert!(f.retires_at > 0, "the notice it was given is not erased");
    assert_eq!(f.halted_by, Pubkey::default());
}

/// A feed retired from a real thirty-day notice cannot be finalized early.
///
/// The not-yet case against a notice `retire` computed, rather than a seeded `i64::MAX`.
#[tokio::test]
async fn test_a_real_notice_cannot_be_finalized_early() {
    let (mut banks_client, program_id, payer, globalstate, feed) = catalog_feed("earlybird").await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::RetireFeed(FeedRetireArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
    )
    .await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::FinalizeFeedRetirement(FeedFinalizeRetirementArgs {}),
        vec![AccountMeta::new(feed, false)],
        &payer,
        &[],
    )
    .await;
    assert_custom_at_ix0(
        &result,
        custom_code(DoubleZeroError::RetirementNoticeNotElapsed),
    );
}

/// Halted to Retiring, the one supported transition that nothing else covers, and it must keep
/// the record of who halted.
#[tokio::test]
async fn test_a_halted_feed_retires_and_keeps_its_halter() {
    let builder = test_payer();
    let (mut banks_client, program_id, payer, globalstate, feed, _mirror) =
        cluster_with_halted_feed("halted2retiring", &builder, Halter::Operator).await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::RetireFeed(FeedRetireArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
    )
    .await;

    let f = feed_of(&mut banks_client, feed).await;
    assert_eq!(f.status, FeedStatus::Retiring);
    assert!(
        f.retires_at > 0,
        "a halted feed had seat holders, so it owes notice"
    );
    assert_eq!(
        f.halted_by,
        payer.pubkey(),
        "retiring does not erase who halted; that record outlives the halt"
    );
}

/// Retirement is the most irreversible transition here, so it has to be gated at all.
#[tokio::test]
async fn test_a_stranger_cannot_retire_a_feed() {
    let builder = test_payer();
    let (mut banks_client, program_id, _payer, globalstate, feed, _mirror) =
        bonded_feed_owned_by(&builder, "notyours").await;

    let stranger = Keypair::new();
    transfer(&mut banks_client, &builder, &stranger.pubkey(), 10_000_000).await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::RetireFeed(FeedRetireArgs {}),
        feed_accounts(feed, globalstate),
        &stranger,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));
    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Active
    );

    // The feed's own builder is authorized, which is what makes the refusal above about the
    // signer rather than about the instruction being wired wrong.
    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::RetireFeed(FeedRetireArgs {}),
        feed_accounts(feed, globalstate),
        &builder,
    )
    .await;
    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Retiring
    );
}

/// Retired is terminal: nothing moves a feed out of it, and nothing retires it again.
#[tokio::test]
async fn test_retired_is_terminal() {
    let builder = test_payer();
    let (mut banks_client, program_id, payer, globalstate, feed, _mirror) =
        pending_feed_owned_by(&builder, "finished").await;

    for ix in [
        DoubleZeroInstruction::RetireFeed(FeedRetireArgs {}),
        DoubleZeroInstruction::FinalizeFeedRetirement(FeedFinalizeRetirementArgs {}),
    ] {
        let accounts = match ix {
            DoubleZeroInstruction::FinalizeFeedRetirement(_) => vec![AccountMeta::new(feed, false)],
            _ => feed_accounts(feed, globalstate),
        };
        let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
        execute_transaction(
            &mut banks_client,
            recent_blockhash,
            program_id,
            ix,
            accounts,
            &payer,
        )
        .await;
    }
    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Retired
    );

    // Every verb, refused, each by its own error rather than one shared failure.
    for (ix, expected) in [
        (
            DoubleZeroInstruction::RetireFeed(FeedRetireArgs {}),
            DoubleZeroError::FeedNotRetirable,
        ),
        (
            DoubleZeroInstruction::HaltFeed(FeedHaltArgs {}),
            DoubleZeroError::FeedNotHaltable,
        ),
        (
            DoubleZeroInstruction::ResumeFeed(FeedResumeArgs {}),
            DoubleZeroError::FeedNotResumable,
        ),
    ] {
        let result = try_execute_and_get_error(
            &mut banks_client,
            program_id,
            ix,
            feed_accounts(feed, globalstate),
            &payer,
            &[],
        )
        .await;
        assert_custom_at_ix0(&result, custom_code(expected));
    }

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::FinalizeFeedRetirement(FeedFinalizeRetirementArgs {}),
        vec![AccountMeta::new(feed, false)],
        &payer,
        &[],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNotRetiring));
}

/// Deleting a feed cannot shortcut its notice.
///
/// `DeleteFeed` already refuses a bonded feed, so this is about the catalog ones. Without the
/// guard an authority retires a feed, tells its holders they have thirty days, and closes the
/// account the same minute. The notice is the only thing `Retiring` means, so an instruction that
/// ends it early empties the state.
#[tokio::test]
async fn test_a_retiring_feed_cannot_be_deleted_before_its_notice_ends() {
    let (mut banks_client, program_id, payer, globalstate, feed) = catalog_feed("nodelete").await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::RetireFeed(FeedRetireArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
    )
    .await;

    let groups = feed_groups(&mut banks_client, feed).await;
    let name_meta = current_feed_name_meta(&mut banks_client, program_id, feed).await;
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::DeleteFeed(FeedDeleteArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
        &[group_metas(&groups), vec![name_meta]].concat(),
    )
    .await;
    assert_custom_at_ix0(
        &result,
        custom_code(DoubleZeroError::RetiringFeedCannotBeDeleted),
    );
    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Retiring,
        "the refused delete leaves the feed as it was"
    );
}

/// A retired feed deletes like any other catalog entry. The guard above holds during the notice,
/// not after it, or a finished retirement would leave an account nobody can clean up.
#[tokio::test]
async fn test_a_retired_feed_deletes() {
    let program_id = Pubkey::new_unique();
    // Seeded past the notice rather than waiting thirty days for a catalog feed's. What `retire`
    // writes is tested above; this is about what `delete` does once the state is `Retired`.
    let (feed, data) = retiring_feed(
        program_id,
        "cleanup",
        Pubkey::new_unique(),
        Pubkey::default(),
        0,
    );
    let (mut banks_client, payer, recent_blockhash) =
        init_test_with_accounts(program_id, &[(feed, data)]).await;
    init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let (globalstate, _) = get_globalstate_pda(&program_id);

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::FinalizeFeedRetirement(FeedFinalizeRetirementArgs {}),
        vec![AccountMeta::new(feed, false)],
        &payer,
    )
    .await;
    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Retired
    );

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    let groups = feed_groups(&mut banks_client, feed).await;
    let name_meta = current_feed_name_meta(&mut banks_client, program_id, feed).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::DeleteFeed(FeedDeleteArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
        &[group_metas(&groups), vec![name_meta]].concat(),
    )
    .await;
    assert_eq!(get_account_data(&mut banks_client, feed).await, None);
}

/// The step the demo turns on: a feed waiting on a verdict is admitted and starts selling seats.
/// Before this instruction existed nothing left `Pending`, so a bonded feed reached no subscriber.
#[tokio::test]
async fn test_a_pending_feed_is_activated() {
    let builder = test_payer();
    let (mut banks_client, program_id, payer, globalstate, feed, mirror) =
        pending_feed_owned_by(&builder, "admitted").await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::ActivateFeed(FeedActivateArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
        &[AccountMeta::new_readonly(mirror, false)],
    )
    .await;

    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Active
    );
}

/// The builder halts and resumes its own feed, but it does not admit it. A builder that could
/// would be attesting to its own conformance, which is the whole of what `Pending` is for.
#[tokio::test]
async fn test_a_builder_cannot_activate_its_own_feed() {
    let builder = test_payer();
    let (mut banks_client, program_id, _payer, globalstate, feed, mirror) =
        pending_feed_owned_by(&builder, "selfadmit").await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::ActivateFeed(FeedActivateArgs {}),
        feed_accounts(feed, globalstate),
        &builder,
        &[AccountMeta::new_readonly(mirror, false)],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));
    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Pending
    );
}

/// Activation re-reads the mirror, which is the only thing that catches a bond corrected after
/// creation accepted it. Without this the cover is checked once, at creation, and never again.
///
/// Both accounts are seeded rather than driven, and that is a deliberate choice rather than a
/// shortcut. The scenario is a sequence — create, correct the mirror downward, activate — so
/// driving it would be more faithful than seeding its end state. What it costs is a
/// `BOND_ORACLE` setup for `WriteBondMirror` and a failure that says the sequence broke rather
/// than which step did, on a test whose subject is one transition.
///
/// The risk seeding carries, that the fixture asserts against a shape `CreateFeed` no longer
/// writes, is covered once by `test_a_seeded_feed_matches_what_create_feed_writes` rather than
/// here. Driving the real sequence is still worth doing if this check ever grows past the tier,
/// or if the relayer's write starts doing something creation does not.
#[tokio::test]
async fn test_a_feed_cannot_activate_beyond_its_bond() {
    let builder = test_payer();
    let program_id = Pubkey::new_unique();
    let bond_ref = Pubkey::new_unique();
    let exchange = Pubkey::new_unique();
    let (feed_key, _) = get_feed_pda(&program_id, "shrunk2", &exchange);
    let (mirror_key, mirror_bump) = get_bond_mirror_pda(&program_id, &bond_ref);

    let feed_data = borsh::to_vec(&Feed {
        account_type: AccountType::Feed,
        owner: builder.pubkey(),
        bump_seed: get_feed_pda(&program_id, "shrunk2", &exchange).1,
        code: "shrunk2".to_string(),
        name: "Shrunk".to_string(),
        exchange,
        groups: vec![Pubkey::new_unique()],
        builder: builder.pubkey(),
        bond_ref,
        spec_id: "top-of-book@v1.0.0".to_string(),
        sla_hash: [9u8; 32],
        committed_rate_bits_per_sec: ONE_GBPS,
        status: FeedStatus::Pending,
        halted_by: Pubkey::default(),
        retires_at: 0,
        feed_chain: FeedChain::Unspecified,
    })
    .unwrap();

    // The mirror the relayer wrote after creation, corrected to a tier that covers nothing.
    let shrunk = borsh::to_vec(&BondMirror {
        account_type: AccountType::BondMirror,
        owner: Pubkey::new_unique(),
        bump_seed: mirror_bump,
        bond_ref,
        builder: builder.pubkey(),
        tier: BondTier::None,
        committed_rate_bits_per_sec: 0,
        source_slot: 2,
        relayer: Pubkey::new_unique(),
        feed_key,
        groups_created: 0,
        feeds_created: 0,
        stream_code_hash: [0; 32],
    })
    .unwrap();

    let (mut banks_client, payer, recent_blockhash) =
        init_test_with_accounts(program_id, &[(feed_key, feed_data), (mirror_key, shrunk)]).await;
    init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let (globalstate, _) = get_globalstate_pda(&program_id);

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::ActivateFeed(FeedActivateArgs {}),
        feed_accounts(feed_key, globalstate),
        &payer,
        &[AccountMeta::new_readonly(mirror_key, false)],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::BondDoesNotCoverRate));
    assert_eq!(
        feed_status(&mut banks_client, feed_key).await,
        FeedStatus::Pending
    );
}

/// Only a feed with a verdict outstanding is activated. Halted has `ResumeFeed`, and nothing
/// leaves Retired.
#[tokio::test]
async fn test_only_a_pending_feed_activates() {
    let builder = test_payer();
    let (mut banks_client, program_id, payer, globalstate, feed, mirror) =
        pending_feed_owned_by(&builder, "twice").await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::ActivateFeed(FeedActivateArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
        &[AccountMeta::new_readonly(mirror, false)],
    )
    .await;

    // Now Active, so there is no verdict outstanding to admit.
    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::ActivateFeed(FeedActivateArgs {}),
        feed_accounts(feed, globalstate),
        &payer,
        &[AccountMeta::new_readonly(mirror, false)],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::FeedNotActivatable));
}

/// A builder that also holds a catalog role still cannot admit its own feed.
///
/// `authorize` answers on roles alone, so a builder sitting in the foundation allowlist would pass
/// it. That is the one way a feed gets admitted by the party it exists to be checked against, so
/// the builder is refused by name before the roles are read.
#[tokio::test]
async fn test_a_builder_in_the_foundation_allowlist_still_cannot_activate() {
    let builder = test_payer();
    let program_id = Pubkey::new_unique();
    let bond_ref = Pubkey::new_unique();
    let exchange = Pubkey::new_unique();
    let (feed_key, feed_bump) = get_feed_pda(&program_id, "bothhats", &exchange);
    let (mirror_key, mirror_bump) = get_bond_mirror_pda(&program_id, &bond_ref);

    let mut program_test = ProgramTest::new(
        "doublezero_serviceability",
        program_id,
        processor!(process_instruction),
    );

    // The builder is the foundation here, which is the whole point of the test.
    let (globalstate_pubkey, globalstate_bump) = get_globalstate_pda(&program_id);
    let globalstate = GlobalState {
        bump_seed: globalstate_bump,
        foundation_allowlist: vec![builder.pubkey()],
        ..GlobalState::default()
    };
    program_test.add_account(
        globalstate_pubkey,
        serialized_account(program_id, borsh::to_vec(&globalstate).unwrap()),
    );

    let feed = Feed {
        account_type: AccountType::Feed,
        owner: builder.pubkey(),
        bump_seed: feed_bump,
        code: "bothhats".to_string(),
        name: "Both hats".to_string(),
        exchange,
        groups: vec![Pubkey::new_unique()],
        builder: builder.pubkey(),
        bond_ref,
        spec_id: "top-of-book@v1.0.0".to_string(),
        sla_hash: [9u8; 32],
        committed_rate_bits_per_sec: ONE_GBPS,
        status: FeedStatus::Pending,
        halted_by: Pubkey::default(),
        retires_at: 0,
        feed_chain: FeedChain::Unspecified,
    };
    program_test.add_account(
        feed_key,
        serialized_account(program_id, borsh::to_vec(&feed).unwrap()),
    );

    let mirror = BondMirror {
        account_type: AccountType::BondMirror,
        owner: Pubkey::new_unique(),
        bump_seed: mirror_bump,
        bond_ref,
        builder: builder.pubkey(),
        tier: BondTier::UpTo1Gbps,
        committed_rate_bits_per_sec: ONE_GBPS,
        source_slot: 1,
        relayer: Pubkey::new_unique(),
        feed_key,
        groups_created: 0,
        feeds_created: 0,
        stream_code_hash: [0; 32],
    };
    program_test.add_account(
        mirror_key,
        serialized_account(program_id, borsh::to_vec(&mirror).unwrap()),
    );

    let (mut banks_client, payer, _recent_blockhash) = program_test.start().await;
    transfer(&mut banks_client, &payer, &builder.pubkey(), 100_000_000).await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::ActivateFeed(FeedActivateArgs {}),
        feed_accounts(feed_key, globalstate_pubkey),
        &builder,
        &[AccountMeta::new_readonly(mirror_key, false)],
    )
    .await;

    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::NotAllowed));
    assert_eq!(
        feed_status(&mut banks_client, feed_key).await,
        FeedStatus::Pending
    );
}

/// A program-owned account holding `data`, rented to size.
fn serialized_account(program_id: Pubkey, data: Vec<u8>) -> Account {
    Account {
        lamports: solana_sdk::rent::Rent::default()
            .minimum_balance(data.len())
            .max(1),
        data,
        owner: program_id,
        executable: false,
        rent_epoch: 0,
    }
}

/// Guards every hand-built `Feed` in this file against the account `CreateFeed` actually writes.
///
/// Several tests here seed a `Feed` directly, because what they exercise is one transition and
/// driving three instructions to reach it would make a failure say only that the sequence broke.
/// The cost of seeding is that the fixture asserts against a shape the test believes `CreateFeed`
/// produces. This is the one test that checks that belief, so a field added, defaulted differently,
/// or dropped fails here by name instead of leaving every seeded test quietly asserting against an
/// account that no longer exists.
#[tokio::test]
async fn test_a_seeded_feed_matches_what_create_feed_writes() {
    let builder = Pubkey::new_unique();
    let program_id = Pubkey::new_unique();
    let bond_ref = Pubkey::new_unique();
    let (mirror, mirror_bump) = get_bond_mirror_pda(&program_id, &bond_ref);

    let mirror_data = borsh::to_vec(&BondMirror {
        account_type: AccountType::BondMirror,
        owner: Pubkey::new_unique(),
        bump_seed: mirror_bump,
        bond_ref,
        builder,
        tier: BondTier::UpTo1Gbps,
        committed_rate_bits_per_sec: ONE_GBPS,
        source_slot: 1,
        relayer: Pubkey::new_unique(),
        feed_key: Pubkey::default(),
        groups_created: 0,
        feeds_created: 0,
        stream_code_hash: [0; 32],
    })
    .unwrap();

    let (mut banks_client, payer, recent_blockhash) =
        init_test_with_accounts(program_id, &[(mirror, mirror_data)]).await;
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let (globalstate, _) = get_globalstate_pda(&program_id);
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetFeatureFlags(SetFeatureFlagsArgs {
            feature_flags: FeatureFlag::AllowBondedFeeds.to_mask(),
        }),
        vec![AccountMeta::new(globalstate, false)],
        &payer,
    )
    .await;

    // Every input named here rather than generated, so the expected account below is written out
    // in full and a reader can see exactly what is being claimed.
    let exchange = create_exchange(&mut banks_client, program_id, &payer).await;
    let group = groups[0];
    let (feed_key, feed_bump) = get_feed_pda(&program_id, "shapechk", &exchange);

    let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
    execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: "shapechk".to_string(),
            name: "Shape check".to_string(),
            exchange,
            group_count: 1,
            builder,
            bond_ref,
            spec_id: "top-of-book@v1.0.0".to_string(),
            sla_hash: [9u8; 32],
            committed_rate_bits_per_sec: ONE_GBPS,
            ..Default::default()
        }),
        feed_accounts(feed_key, globalstate),
        &payer,
        &[
            AccountMeta::new(group, false),
            AccountMeta::new(mirror, false),
            feed_name_meta(&program_id, "Shape check"),
            AccountMeta::new_readonly(exchange, false),
        ],
    )
    .await;

    let written = get_account_data(&mut banks_client, feed_key)
        .await
        .expect("the feed should exist")
        .get_feed()
        .expect("it should be a feed");

    // The shape the seeded fixtures in this file build by hand. `Feed` derives `PartialEq`, so this
    // compares every field rather than the few a transition happens to read.
    let expected = Feed {
        account_type: AccountType::Feed,
        owner: payer.pubkey(),
        bump_seed: feed_bump,
        code: "shapechk".to_string(),
        name: "Shape check".to_string(),
        exchange,
        groups: vec![group],
        builder,
        bond_ref,
        spec_id: "top-of-book@v1.0.0".to_string(),
        sla_hash: [9u8; 32],
        committed_rate_bits_per_sec: ONE_GBPS,
        status: FeedStatus::Active,
        halted_by: Pubkey::default(),
        retires_at: 0,
        feed_chain: FeedChain::Unspecified,
    };

    assert_eq!(
        written, expected,
        "a seeded Feed no longer matches what CreateFeed writes, so the fixtures in this file are \
         stale"
    );
}

/// A retiring bonded feed whose name `Retiring` is claimed, seeded with the notice already over.
/// Returns the program, the feed, the claim and the builder.
async fn retiring_feed_with_claim() -> (BanksClient, Pubkey, Pubkey, Pubkey, Pubkey) {
    let program_id = Pubkey::new_unique();
    let builder = Pubkey::new_unique();
    let (feed, data) = retiring_feed(program_id, "named", Pubkey::new_unique(), builder, 0);
    let (index, bump_seed) = get_feed_name_index_pda(&program_id, "Retiring");
    let claim = borsh::to_vec(&Index {
        account_type: AccountType::Index,
        pk: feed,
        entity_account_type: AccountType::Feed,
        key: "retiring".to_string(),
        bump_seed,
    })
    .unwrap();
    let (mut banks_client, payer, recent_blockhash) =
        init_test_with_accounts(program_id, &[(feed, data), (index, claim)]).await;
    init_globalstate(&mut banks_client, program_id, &payer, recent_blockhash).await;
    (banks_client, program_id, feed, index, builder)
}

/// A bonded feed cannot be deleted, so finalizing its retirement gives its name back. The claim's
/// rent goes to the builder, who paid it at create, and not to whoever finalizes.
#[tokio::test]
async fn test_finalizing_a_retirement_gives_the_name_back() {
    let (mut banks_client, program_id, feed, index, builder) = retiring_feed_with_claim().await;
    let rent = banks_client
        .get_account(index)
        .await
        .unwrap()
        .expect("the claim should exist")
        .lamports;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::FinalizeFeedRetirement(FeedFinalizeRetirementArgs {}),
        vec![AccountMeta::new(feed, false)],
        &test_payer(),
        &[
            feed_name_meta(&program_id, "Retiring"),
            AccountMeta::new(builder, false),
        ],
    )
    .await;
    assert_eq!(result, Ok(()));

    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Retired
    );
    assert_eq!(banks_client.get_account(index).await.unwrap(), None);
    assert_eq!(
        banks_client
            .get_account(builder)
            .await
            .unwrap()
            .map(|account| account.lamports),
        Some(rent)
    );
}

/// The rent of the claim belongs to the builder, so a finalize that leaves the builder's account
/// off is refused rather than paying the caller.
#[tokio::test]
async fn test_finalizing_without_the_builder_account_is_refused() {
    let (mut banks_client, program_id, feed, index, _builder) = retiring_feed_with_claim().await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::FinalizeFeedRetirement(FeedFinalizeRetirementArgs {}),
        vec![AccountMeta::new(feed, false)],
        &test_payer(),
        &[feed_name_meta(&program_id, "Retiring")],
    )
    .await;
    assert_custom_at_ix0(&result, custom_code(DoubleZeroError::InvalidArgument));
    assert!(banks_client.get_account(index).await.unwrap().is_some());
}

/// A client from before feeds claimed their names sends no Index account. The feed still retires,
/// and the claim stays until the feed name migration reports it.
#[tokio::test]
async fn test_finalizing_from_an_older_client_leaves_the_claim() {
    let (mut banks_client, program_id, feed, index, _builder) = retiring_feed_with_claim().await;

    let result = try_execute_and_get_error(
        &mut banks_client,
        program_id,
        DoubleZeroInstruction::FinalizeFeedRetirement(FeedFinalizeRetirementArgs {}),
        vec![AccountMeta::new(feed, false)],
        &test_payer(),
        &[],
    )
    .await;
    assert_eq!(result, Ok(()));
    assert_eq!(
        feed_status(&mut banks_client, feed).await,
        FeedStatus::Retired
    );
    assert!(banks_client.get_account(index).await.unwrap().is_some());
}
