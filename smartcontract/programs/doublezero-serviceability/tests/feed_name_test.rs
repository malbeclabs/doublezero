//! Feed names are unique. `CreateFeed` claims a feed's name with an Index account at an address
//! derived from the name, `UpdateFeed` moves the claim to a new name, and `DeleteFeed` gives it
//! back. The Index accounts are optional, so a client from before this change still works and
//! claims or gives back nothing.

use doublezero_serviceability::{
    error::DoubleZeroError,
    instructions::DoubleZeroInstruction,
    pda::{get_feed_name_index_pda, get_feed_pda, get_globalstate_pda},
    processors::{
        feed::{create::FeedCreateArgs, delete::FeedDeleteArgs, update::FeedUpdateArgs},
        index::delete::IndexDeleteArgs,
    },
    state::{accounttype::AccountType, index::Index},
};
use solana_program::program_error::ProgramError;
use solana_program_test::*;
use solana_sdk::{
    instruction::{AccountMeta, InstructionError},
    pubkey::Pubkey,
    signature::Keypair,
    transaction::TransactionError,
};

mod test_helpers;
use test_helpers::*;

struct Fixture {
    banks_client: BanksClient,
    program_id: Pubkey,
    payer: Keypair,
    globalstate: Pubkey,
    group: Pubkey,
}

async fn setup() -> Fixture {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;
    let groups = create_multicast_groups(&mut banks_client, program_id, &payer, 1).await;
    Fixture {
        banks_client,
        program_id,
        payer,
        globalstate: get_globalstate_pda(&program_id).0,
        group: groups[0],
    }
}

fn feed_accounts(feed: Pubkey, globalstate: Pubkey) -> Vec<AccountMeta> {
    vec![
        AccountMeta::new(feed, false),
        AccountMeta::new(globalstate, false),
    ]
}

/// Create a catalog feed with `code` in a new metro, named `name`, and return its key.
async fn try_create_feed(
    f: &mut Fixture,
    code: &str,
    name: &str,
) -> (Pubkey, Result<(), TransactionError>) {
    let exchange = Pubkey::new_unique();
    let (feed, _) = get_feed_pda(&f.program_id, code, &exchange);
    let result = try_execute_and_get_error(
        &mut f.banks_client,
        f.program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: code.to_string(),
            name: name.to_string(),
            exchange,
            group_count: 1,
            ..Default::default()
        }),
        feed_accounts(feed, f.globalstate),
        &f.payer,
        &[
            AccountMeta::new(f.group, false),
            feed_name_meta(&f.program_id, name),
        ],
    )
    .await;
    (feed, result)
}

async fn create_feed(f: &mut Fixture, code: &str, name: &str) -> Pubkey {
    let (feed, result) = try_create_feed(f, code, name).await;
    assert_eq!(result, Ok(()));
    feed
}

/// Rename `feed` from `current` to `name`, passing the Index accounts of both names, or the one
/// account when the names differ only in ASCII case.
async fn try_rename_feed(
    f: &mut Fixture,
    feed: Pubkey,
    current: &str,
    name: &str,
) -> Result<(), TransactionError> {
    let accounts = if current.eq_ignore_ascii_case(name) {
        vec![feed_name_meta(&f.program_id, name)]
    } else {
        vec![
            feed_name_meta(&f.program_id, current),
            feed_name_meta(&f.program_id, name),
        ]
    };
    try_rename_feed_with(f, feed, name, None, &accounts).await
}

/// Rename `feed` to `name` with the given trailing accounts and expected name.
async fn try_rename_feed_with(
    f: &mut Fixture,
    feed: Pubkey,
    name: &str,
    expected_name: Option<&str>,
    accounts: &[AccountMeta],
) -> Result<(), TransactionError> {
    try_execute_and_get_error(
        &mut f.banks_client,
        f.program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            name: Some(name.to_string()),
            expected_name: expected_name.map(str::to_string),
            ..Default::default()
        }),
        feed_accounts(feed, f.globalstate),
        &f.payer,
        accounts,
    )
    .await
}

fn invalid_argument() -> Result<(), TransactionError> {
    Err(TransactionError::InstructionError(
        0,
        InstructionError::from(u64::from(ProgramError::from(
            DoubleZeroError::InvalidArgument,
        ))),
    ))
}

async fn feed_name(f: &mut Fixture, feed: Pubkey) -> String {
    get_account_data(&mut f.banks_client, feed)
        .await
        .expect("Unable to get Feed")
        .get_feed()
        .unwrap()
        .name
}

/// The Index account that claims `name`, or `None` when no feed claims it.
async fn name_claim(f: &mut Fixture, name: &str) -> Option<Index> {
    let (index, _) = get_feed_name_index_pda(&f.program_id, name);
    get_account_data(&mut f.banks_client, index)
        .await
        .map(|data| data.get_index().unwrap())
}

fn already_taken() -> Result<(), TransactionError> {
    Err(TransactionError::InstructionError(
        0,
        InstructionError::AccountAlreadyInitialized,
    ))
}

#[tokio::test]
async fn test_feed_create_claims_its_name() {
    let mut f = setup().await;
    let feed = create_feed(&mut f, "shreds", "Solana Shreds Full AMS").await;

    let (index, bump_seed) = get_feed_name_index_pda(&f.program_id, "Solana Shreds Full AMS");
    assert_eq!(
        name_claim(&mut f, "Solana Shreds Full AMS").await,
        Some(Index {
            account_type: AccountType::Index,
            pk: feed,
            entity_account_type: AccountType::Feed,
            key: "solana shreds full ams".to_string(),
            bump_seed,
        })
    );
    // The name is compared without ASCII case, so both spellings derive one account.
    assert_eq!(
        get_feed_name_index_pda(&f.program_id, "solana shreds full ams").0,
        index
    );
}

/// A feed in another metro, or with another code, cannot take a name that a feed already holds,
/// in any ASCII case.
#[tokio::test]
async fn test_feed_create_refuses_a_name_another_feed_uses() {
    let mut f = setup().await;
    let first = create_feed(&mut f, "shreds-full", "solana-shreds-full-ams").await;

    for (code, name) in [
        ("shreds-full", "solana-shreds-full-ams"),
        ("shreds-hot", "solana-shreds-full-ams"),
        ("shreds-hot", "Solana-Shreds-Full-AMS"),
    ] {
        let (feed, result) = try_create_feed(&mut f, code, name).await;
        assert_eq!(result, already_taken(), "{code} named {name}");
        assert!(account_is_closed(&mut f.banks_client, feed).await);
    }
    assert_eq!(
        name_claim(&mut f, "solana-shreds-full-ams")
            .await
            .map(|index| index.pk),
        Some(first)
    );
}

/// A client from before feeds claimed their names sends no Index account. The create still
/// succeeds, as before, and claims nothing.
#[tokio::test]
async fn test_feed_create_from_an_older_client_claims_nothing() {
    let mut f = setup().await;
    let exchange = Pubkey::new_unique();
    let (feed, _) = get_feed_pda(&f.program_id, "shreds", &exchange);
    let result = try_execute_and_get_error(
        &mut f.banks_client,
        f.program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: "shreds".to_string(),
            name: "Shreds".to_string(),
            exchange,
            group_count: 1,
            ..Default::default()
        }),
        feed_accounts(feed, f.globalstate),
        &f.payer,
        &[AccountMeta::new(f.group, false)],
    )
    .await;
    assert_eq!(result, Ok(()));
    assert_eq!(feed_name(&mut f, feed).await, "Shreds");
    assert_eq!(name_claim(&mut f, "Shreds").await, None);
}

/// `UpdateFeed` cannot rename a feed to a name that another feed holds, and the refused rename
/// leaves both feeds and both claims as they were.
#[tokio::test]
async fn test_feed_update_refuses_a_name_another_feed_uses() {
    let mut f = setup().await;
    let alpha = create_feed(&mut f, "alpha", "Alpha").await;
    let beta = create_feed(&mut f, "beta", "Beta").await;

    assert_eq!(
        try_rename_feed(&mut f, beta, "Beta", "ALPHA").await,
        already_taken()
    );

    assert_eq!(feed_name(&mut f, beta).await, "Beta");
    assert_eq!(
        name_claim(&mut f, "Alpha").await.map(|index| index.pk),
        Some(alpha)
    );
    assert_eq!(
        name_claim(&mut f, "Beta").await.map(|index| index.pk),
        Some(beta)
    );
}

/// A rename moves the claim: the old name is free for a new feed, and the new name is not.
#[tokio::test]
async fn test_feed_rename_frees_the_old_name() {
    let mut f = setup().await;
    let alpha = create_feed(&mut f, "alpha", "Alpha").await;

    assert_eq!(
        try_rename_feed(&mut f, alpha, "Alpha", "Gamma").await,
        Ok(())
    );
    assert_eq!(feed_name(&mut f, alpha).await, "Gamma");
    assert_eq!(name_claim(&mut f, "Alpha").await, None);
    assert_eq!(
        name_claim(&mut f, "Gamma").await.map(|index| index.pk),
        Some(alpha)
    );

    let reused = create_feed(&mut f, "alpha2", "Alpha").await;
    assert_eq!(
        name_claim(&mut f, "Alpha").await.map(|index| index.pk),
        Some(reused)
    );
    let (_, result) = try_create_feed(&mut f, "gamma", "Gamma").await;
    assert_eq!(result, already_taken());
}

/// A rename that only changes the ASCII case keeps the one claim, and a rename to the same name
/// is accepted.
#[tokio::test]
async fn test_feed_rename_to_another_case_keeps_the_claim() {
    let mut f = setup().await;
    let alpha = create_feed(&mut f, "alpha", "alpha").await;

    assert_eq!(
        try_rename_feed(&mut f, alpha, "alpha", "ALPHA").await,
        Ok(())
    );
    assert_eq!(feed_name(&mut f, alpha).await, "ALPHA");
    assert_eq!(
        try_rename_feed(&mut f, alpha, "ALPHA", "ALPHA").await,
        Ok(())
    );
    assert_eq!(
        name_claim(&mut f, "alpha").await.map(|index| index.pk),
        Some(alpha)
    );
}

/// A rename from an older client sends no Index account. The rename still succeeds, and the
/// claims stay as they were: the feed keeps the claim on its old name.
#[tokio::test]
async fn test_feed_rename_from_an_older_client_leaves_the_claims() {
    let mut f = setup().await;
    let alpha = create_feed(&mut f, "alpha", "Alpha").await;

    let result = try_execute_and_get_error(
        &mut f.banks_client,
        f.program_id,
        DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
            name: Some("Gamma".to_string()),
            ..Default::default()
        }),
        feed_accounts(alpha, f.globalstate),
        &f.payer,
        &[],
    )
    .await;
    assert_eq!(result, Ok(()));
    assert_eq!(feed_name(&mut f, alpha).await, "Gamma");
    assert_eq!(
        name_claim(&mut f, "Alpha").await.map(|index| index.pk),
        Some(alpha)
    );
    assert_eq!(name_claim(&mut f, "Gamma").await, None);
}

/// A rename to another name takes the Index accounts of both names or neither. One account alone
/// would claim the new name and keep the old claim, or give back the old name and claim nothing.
#[tokio::test]
async fn test_feed_rename_refuses_one_of_the_two_name_accounts() {
    let mut f = setup().await;
    let alpha = create_feed(&mut f, "alpha", "Alpha").await;

    for only in ["Gamma", "Alpha"] {
        let meta = feed_name_meta(&f.program_id, only);
        assert_eq!(
            try_rename_feed_with(&mut f, alpha, "Gamma", None, &[meta]).await,
            invalid_argument(),
            "only the account of {only}"
        );
    }
    assert_eq!(feed_name(&mut f, alpha).await, "Alpha");
    assert_eq!(
        name_claim(&mut f, "Alpha").await.map(|index| index.pk),
        Some(alpha)
    );
    assert_eq!(name_claim(&mut f, "Gamma").await, None);
}

/// An Index account that appears twice is refused rather than dropped.
#[tokio::test]
async fn test_feed_instructions_refuse_a_repeated_name_account() {
    let mut f = setup().await;
    let alpha = create_feed(&mut f, "alpha", "Alpha").await;

    let alpha_meta = feed_name_meta(&f.program_id, "Alpha");
    assert_eq!(
        try_rename_feed_with(
            &mut f,
            alpha,
            "ALPHA",
            None,
            &[alpha_meta.clone(), alpha_meta.clone()]
        )
        .await,
        invalid_argument()
    );
    let gamma_meta = feed_name_meta(&f.program_id, "Gamma");
    assert_eq!(
        try_rename_feed_with(
            &mut f,
            alpha,
            "Gamma",
            None,
            &[alpha_meta.clone(), gamma_meta.clone(), gamma_meta]
        )
        .await,
        invalid_argument()
    );

    let exchange = Pubkey::new_unique();
    let (beta, _) = get_feed_pda(&f.program_id, "beta", &exchange);
    let beta_meta = feed_name_meta(&f.program_id, "Beta");
    let result = try_execute_and_get_error(
        &mut f.banks_client,
        f.program_id,
        DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
            code: "beta".to_string(),
            name: "Beta".to_string(),
            exchange,
            group_count: 1,
            ..Default::default()
        }),
        feed_accounts(beta, f.globalstate),
        &f.payer,
        &[
            AccountMeta::new(f.group, false),
            beta_meta.clone(),
            beta_meta,
        ],
    )
    .await;
    assert_eq!(result, invalid_argument());
}

/// A rename that names the feed's name as the caller read it fails when another rename landed
/// first, so a stale caller cannot undo the newer rename.
#[tokio::test]
async fn test_feed_rename_refuses_a_stale_expected_name() {
    let mut f = setup().await;
    let alpha = create_feed(&mut f, "alpha", "Alpha").await;
    assert_eq!(
        try_rename_feed(&mut f, alpha, "Alpha", "Gamma").await,
        Ok(())
    );

    let accounts = [feed_name_meta(&f.program_id, "Alpha")];
    assert_eq!(
        try_rename_feed_with(&mut f, alpha, "Alpha", Some("Alpha"), &accounts).await,
        invalid_argument()
    );
    assert_eq!(feed_name(&mut f, alpha).await, "Gamma");

    let accounts = [feed_name_meta(&f.program_id, "Gamma")];
    assert_eq!(
        try_rename_feed_with(&mut f, alpha, "Gamma", Some("Gamma"), &accounts).await,
        Ok(())
    );
    assert_eq!(
        name_claim(&mut f, "Gamma").await.map(|index| index.pk),
        Some(alpha)
    );
}

/// A delete from an older client sends no Index account. The delete still succeeds, and the claim
/// stays until the feed name migration reports it and an admin removes it.
#[tokio::test]
async fn test_feed_delete_from_an_older_client_leaves_the_claim() {
    let mut f = setup().await;
    let alpha = create_feed(&mut f, "alpha", "Alpha").await;

    let result = try_execute_and_get_error(
        &mut f.banks_client,
        f.program_id,
        DoubleZeroInstruction::DeleteFeed(FeedDeleteArgs {}),
        feed_accounts(alpha, f.globalstate),
        &f.payer,
        &[AccountMeta::new(f.group, false)],
    )
    .await;
    assert_eq!(result, Ok(()));
    assert!(account_is_closed(&mut f.banks_client, alpha).await);
    assert_eq!(
        name_claim(&mut f, "Alpha").await.map(|index| index.pk),
        Some(alpha)
    );
}

/// A delete gives the name back, so a new feed can take it.
#[tokio::test]
async fn test_feed_delete_frees_the_name() {
    let mut f = setup().await;
    let alpha = create_feed(&mut f, "alpha", "Alpha").await;

    let result = try_execute_and_get_error(
        &mut f.banks_client,
        f.program_id,
        DoubleZeroInstruction::DeleteFeed(FeedDeleteArgs {}),
        feed_accounts(alpha, f.globalstate),
        &f.payer,
        &[
            AccountMeta::new(f.group, false),
            feed_name_meta(&f.program_id, "Alpha"),
        ],
    )
    .await;
    assert_eq!(result, Ok(()));
    assert!(account_is_closed(&mut f.banks_client, alpha).await);
    assert_eq!(name_claim(&mut f, "Alpha").await, None);

    let reused = create_feed(&mut f, "alpha", "Alpha").await;
    assert_eq!(
        name_claim(&mut f, "Alpha").await.map(|index| index.pk),
        Some(reused)
    );
}

/// A feed created before feeds claimed their names has no Index account. A rename to its own name
/// claims it, and a delete or a rename without a claim gives nothing back. The test removes the
/// claim with `DeleteIndex` to make such a feed.
#[tokio::test]
async fn test_a_feed_without_a_claim_claims_its_name_with_a_rename_to_the_same_name() {
    let mut f = setup().await;
    let alpha = create_feed(&mut f, "alpha", "Alpha").await;
    let (index, _) = get_feed_name_index_pda(&f.program_id, "Alpha");
    let recent_blockhash = wait_for_new_blockhash(&mut f.banks_client).await;
    execute_transaction(
        &mut f.banks_client,
        recent_blockhash,
        f.program_id,
        DoubleZeroInstruction::DeleteIndex(IndexDeleteArgs {}),
        vec![
            AccountMeta::new(index, false),
            AccountMeta::new_readonly(f.globalstate, false),
        ],
        &f.payer,
    )
    .await;
    assert_eq!(name_claim(&mut f, "Alpha").await, None);

    assert_eq!(
        try_rename_feed(&mut f, alpha, "Alpha", "Alpha").await,
        Ok(())
    );
    assert_eq!(
        name_claim(&mut f, "Alpha").await.map(|index| index.pk),
        Some(alpha)
    );
    let (_, result) = try_create_feed(&mut f, "alpha2", "Alpha").await;
    assert_eq!(result, already_taken());
}

/// When two feeds share a name from before feeds claimed their names, one holds the claim. The
/// other can neither claim the name nor release the claim when it is renamed or deleted.
#[tokio::test]
async fn test_a_feed_does_not_release_a_claim_that_another_feed_holds() {
    let mut f = setup().await;
    let first = create_feed(&mut f, "first", "Shared").await;
    let (index, _) = get_feed_name_index_pda(&f.program_id, "Shared");
    let recent_blockhash = wait_for_new_blockhash(&mut f.banks_client).await;
    execute_transaction(
        &mut f.banks_client,
        recent_blockhash,
        f.program_id,
        DoubleZeroInstruction::DeleteIndex(IndexDeleteArgs {}),
        vec![
            AccountMeta::new(index, false),
            AccountMeta::new_readonly(f.globalstate, false),
        ],
        &f.payer,
    )
    .await;
    // The second feed takes the free name, so two feeds share it and the second holds the claim.
    let second = create_feed(&mut f, "second", "Shared").await;

    assert_eq!(
        try_rename_feed(&mut f, first, "Shared", "Shared").await,
        already_taken()
    );
    assert_eq!(
        try_rename_feed(&mut f, first, "Shared", "First").await,
        Ok(())
    );
    assert_eq!(
        name_claim(&mut f, "Shared").await.map(|index| index.pk),
        Some(second)
    );
}
