mod common;

//

use doublezero_program_tools::{instruction::try_build_instruction, zero_copy};
use doublezero_revenue_distribution::{
    instruction::{
        account::{
            ConfigureMonthlyContributorTopUpRewardsAccounts,
            InitializeMonthlyContributorTopUpAccounts,
        },
        ProgramConfiguration, RevenueDistributionInstructionData,
    },
    integration::find_integration_bucket_address,
    state::{self, MonthlyContributorTopUp},
    DOUBLEZERO_MINT_KEY, ID,
};
use mock_rewards_integration::state::MockMonthlyRewardsBucket;
use solana_instruction_error::InstructionError;
use solana_keypair::Keypair;
use solana_program_test::tokio;
use solana_pubkey::Pubkey;
use solana_rent::Rent;
use solana_signer::Signer;
use solana_transaction_error::TransactionError;
use svm_hash::sha2::Hash;

//
// Setup.
//

const YEAR: u16 = 2026;
const MONTH: u8 = 9;
/// 2026-10-05T00:00:00Z, 4 days after September ends, when its payment window closes.
const PAYMENT_WINDOW_END_TIMESTAMP: i64 = 1_790_812_800 + 4 * 86_400;
const ONE_2Z: u64 = u64::pow(10, 8);

struct TopUpSetup {
    test_setup: common::ProgramTestWithOwner,
    rewards_accountant_signer: Keypair,
}

/// Points rev-distr at the mock and ends the month, leaving the month's
/// monthly distribution and bucket to the caller.
async fn setup_for_top_up() -> TopUpSetup {
    let mut test_setup = common::start_test().await;
    let configured = test_setup.setup_configured_program().await.unwrap();

    test_setup
        .configure_program(
            &configured.admin_signer,
            [ProgramConfiguration::MonthlyContributorRewardsProgram(
                mock_rewards_integration::ID,
            )],
        )
        .await
        .unwrap()
        .set_unix_timestamp(PAYMENT_WINDOW_END_TIMESTAMP)
        .await
        .unwrap();

    TopUpSetup {
        test_setup,
        rewards_accountant_signer: configured.rewards_accountant_signer,
    }
}

fn bucket_keys() -> (Pubkey, Pubkey) {
    let bucket_key = MockMonthlyRewardsBucket::find_address(YEAR, MONTH).0;
    let bucket_2z_key =
        find_integration_bucket_address(&mock_rewards_integration::ID, &bucket_key).0;

    (bucket_key, bucket_2z_key)
}

fn top_up_2z_key() -> Pubkey {
    state::find_2z_token_pda_address(&MonthlyContributorTopUp::find_address(YEAR, MONTH).0).0
}

async fn initialize_top_up(test_setup: &mut common::ProgramTestWithOwner) {
    let (bucket_key, _) = bucket_keys();

    test_setup
        .initialize_monthly_contributor_top_up(
            YEAR,
            MONTH,
            &mock_rewards_integration::ID,
            &bucket_key,
        )
        .await
        .unwrap();
}

async fn simulate_initialize(
    test_setup: &mut common::ProgramTestWithOwner,
    integration_program_id: &Pubkey,
) -> (TransactionError, Vec<String>) {
    let (bucket_key, _) = bucket_keys();

    let initialize_ix = try_build_instruction(
        &ID,
        InitializeMonthlyContributorTopUpAccounts::new(
            &test_setup.payer_signer().pubkey(),
            YEAR,
            MONTH,
            &DOUBLEZERO_MINT_KEY,
            integration_program_id,
            &bucket_key,
        ),
        &RevenueDistributionInstructionData::InitializeMonthlyContributorTopUp {
            year: YEAR,
            month: MONTH,
        },
    )
    .unwrap();

    test_setup
        .unwrap_simulation_error(&[initialize_ix], &[])
        .await
        .unwrap()
}

async fn simulate_configure(
    test_setup: &mut common::ProgramTestWithOwner,
    rewards_accountant_signer: &Keypair,
    total_contributors: u32,
    merkle_root: Hash,
) -> (TransactionError, Vec<String>) {
    let configure_ix = try_build_instruction(
        &ID,
        ConfigureMonthlyContributorTopUpRewardsAccounts::new(
            &rewards_accountant_signer.pubkey(),
            YEAR,
            MONTH,
            &test_setup.payer_signer().pubkey(),
        ),
        &RevenueDistributionInstructionData::ConfigureMonthlyContributorTopUpRewards {
            total_contributors,
            merkle_root,
        },
    )
    .unwrap();

    test_setup
        .unwrap_simulation_error(&[configure_ix], &[rewards_accountant_signer])
        .await
        .unwrap()
}

//
// Initialize.
//

#[tokio::test]
async fn test_initialize_monthly_contributor_top_up_copies_finalized_root() {
    let TopUpSetup {
        mut test_setup,
        rewards_accountant_signer,
    } = setup_for_top_up().await;

    let (bucket_key, bucket_2z_key) = bucket_keys();
    let merkle_root = Hash::new_unique();

    // A finalized month whose bucket still expects a payment shows that the
    // copy does not ask the mock.
    test_setup
        .initialize_monthly_contributor_distribution(YEAR, MONTH)
        .await
        .unwrap()
        .configure_monthly_contributor_distribution_rewards(
            YEAR,
            MONTH,
            &rewards_accountant_signer,
            3,
            merkle_root,
        )
        .await
        .unwrap()
        .mock_initialize_monthly_rewards_bucket(YEAR, MONTH)
        .await
        .unwrap()
        .transfer_2z(&bucket_2z_key, ONE_2Z)
        .await
        .unwrap()
        .collect_monthly_contributor_rewards(
            YEAR,
            MONTH,
            &mock_rewards_integration::ID,
            &bucket_key,
            &bucket_2z_key,
        )
        .await
        .unwrap()
        .finalize_monthly_contributor_distribution_rewards(YEAR, MONTH, &rewards_accountant_signer)
        .await
        .unwrap()
        .mock_set_monthly_payment_count(YEAR, MONTH, 1)
        .await
        .unwrap();

    initialize_top_up(&mut test_setup).await;

    let (top_up_key, top_up, remaining_data, top_up_lamports, top_up_2z) = test_setup
        .fetch_monthly_contributor_top_up(YEAR, MONTH)
        .await;
    assert_eq!(top_up.year, YEAR);
    assert_eq!(top_up.month, MONTH);
    assert_eq!(top_up.rewards_merkle_root, merkle_root);
    assert_eq!(top_up.total_contributors, 3);
    assert_eq!(top_up.collected_2z_amount, 0);
    assert_eq!(top_up.distributed_2z_amount, 0);

    // One zeroed u64 per contributor: 3 * 8 bytes.
    assert_eq!(remaining_data, vec![0; 24]);
    assert_eq!(
        top_up_lamports,
        Rent::default().minimum_balance(zero_copy::data_end::<MonthlyContributorTopUp>() + 24)
    );

    assert_eq!(top_up_2z.owner, top_up_key);
    assert_eq!(top_up_2z.amount, 0);
}

#[tokio::test]
async fn test_initialize_monthly_contributor_top_up_without_root() {
    let TopUpSetup { mut test_setup, .. } = setup_for_top_up().await;

    test_setup
        .mock_initialize_monthly_rewards_bucket(YEAR, MONTH)
        .await
        .unwrap();

    initialize_top_up(&mut test_setup).await;

    let (_, top_up, remaining_data, _, _) = test_setup
        .fetch_monthly_contributor_top_up(YEAR, MONTH)
        .await;
    assert!(!top_up.has_rewards_merkle_root());
    assert_eq!(top_up.total_contributors, 0);
    assert!(remaining_data.is_empty());
}

#[tokio::test]
async fn test_initialize_monthly_contributor_top_up_without_bucket() {
    let TopUpSetup { mut test_setup, .. } = setup_for_top_up().await;

    initialize_top_up(&mut test_setup).await;

    let (_, top_up, _, _, _) = test_setup
        .fetch_monthly_contributor_top_up(YEAR, MONTH)
        .await;
    assert!(!top_up.has_rewards_merkle_root());
}

#[tokio::test]
async fn test_cannot_initialize_monthly_contributor_top_up_while_bucket_expects_payments() {
    let TopUpSetup { mut test_setup, .. } = setup_for_top_up().await;

    // The month's monthly distribution exists but is not finalized, so its
    // root is still to come.
    test_setup
        .initialize_monthly_contributor_distribution(YEAR, MONTH)
        .await
        .unwrap()
        .mock_initialize_monthly_rewards_bucket(YEAR, MONTH)
        .await
        .unwrap()
        .mock_set_monthly_payment_count(YEAR, MONTH, 1)
        .await
        .unwrap();

    let (tx_err, program_logs) =
        simulate_initialize(&mut test_setup, &mock_rewards_integration::ID).await;
    assert_eq!(
        tx_err,
        TransactionError::InstructionError(0, InstructionError::InvalidAccountData)
    );
    assert_eq!(
        program_logs.get(4).unwrap(),
        "Program log: Bucket for 2026-09 expects 1 payments"
    );
}

#[tokio::test]
async fn test_cannot_initialize_monthly_contributor_top_up_without_root_before_payment_window_closes(
) {
    let TopUpSetup { mut test_setup, .. } = setup_for_top_up().await;

    test_setup
        .mock_initialize_monthly_rewards_bucket(YEAR, MONTH)
        .await
        .unwrap()
        .set_unix_timestamp(PAYMENT_WINDOW_END_TIMESTAMP - 1)
        .await
        .unwrap();

    let (tx_err, program_logs) =
        simulate_initialize(&mut test_setup, &mock_rewards_integration::ID).await;
    assert_eq!(
        tx_err,
        TransactionError::InstructionError(0, InstructionError::InvalidAccountData)
    );
    assert_eq!(
        program_logs.get(2).unwrap(),
        "Program log: Payment window for 2026-09 has not closed"
    );

    test_setup
        .set_unix_timestamp(PAYMENT_WINDOW_END_TIMESTAMP)
        .await
        .unwrap();
    initialize_top_up(&mut test_setup).await;
}

#[tokio::test]
async fn test_cannot_initialize_monthly_contributor_top_up_with_other_program() {
    let TopUpSetup { mut test_setup, .. } = setup_for_top_up().await;

    let (tx_err, program_logs) = simulate_initialize(&mut test_setup, &Pubkey::new_unique()).await;
    assert_eq!(
        tx_err,
        TransactionError::InstructionError(0, InstructionError::IncorrectProgramId)
    );
    assert_eq!(
        program_logs.get(2).unwrap(),
        "Program log: Account 3 must be the monthly contributor rewards program"
    );
}

//
// Collect.
//

#[tokio::test]
async fn test_collect_monthly_contributor_top_up_adds_each_batch() {
    let TopUpSetup { mut test_setup, .. } = setup_for_top_up().await;

    initialize_top_up(&mut test_setup).await;

    // Batch 0 adds 22,500 2Z, and batch 1 adds 4,500 2Z.
    test_setup
        .transfer_2z(&top_up_2z_key(), 22_500 * ONE_2Z)
        .await
        .unwrap()
        .collect_monthly_contributor_top_up(YEAR, MONTH)
        .await
        .unwrap();

    let (_, top_up, _, _, _) = test_setup
        .fetch_monthly_contributor_top_up(YEAR, MONTH)
        .await;
    assert_eq!(top_up.collected_2z_amount, 22_500 * ONE_2Z);

    // A second caller finds no new 2Z, and the collect changes nothing.
    test_setup
        .collect_monthly_contributor_top_up(YEAR, MONTH)
        .await
        .unwrap();

    let (_, top_up, _, _, _) = test_setup
        .fetch_monthly_contributor_top_up(YEAR, MONTH)
        .await;
    assert_eq!(top_up.collected_2z_amount, 22_500 * ONE_2Z);

    test_setup
        .transfer_2z(&top_up_2z_key(), 4_500 * ONE_2Z)
        .await
        .unwrap()
        .collect_monthly_contributor_top_up(YEAR, MONTH)
        .await
        .unwrap();

    // 22,500 + 4,500 = 27,000 2Z.
    let (_, top_up, _, _, top_up_2z) = test_setup
        .fetch_monthly_contributor_top_up(YEAR, MONTH)
        .await;
    assert_eq!(top_up.collected_2z_amount, 27_000 * ONE_2Z);
    assert_eq!(top_up_2z.amount, 27_000 * ONE_2Z);
}

//
// Configure.
//

#[tokio::test]
async fn test_configure_monthly_contributor_top_up_rewards() {
    let TopUpSetup {
        mut test_setup,
        rewards_accountant_signer,
    } = setup_for_top_up().await;

    let merkle_root = Hash::new_unique();

    initialize_top_up(&mut test_setup).await;

    test_setup
        .configure_monthly_contributor_top_up_rewards(
            YEAR,
            MONTH,
            &rewards_accountant_signer,
            3,
            merkle_root,
        )
        .await
        .unwrap();

    let (_, top_up, remaining_data, top_up_lamports, _) = test_setup
        .fetch_monthly_contributor_top_up(YEAR, MONTH)
        .await;
    assert_eq!(top_up.rewards_merkle_root, merkle_root);
    assert_eq!(top_up.total_contributors, 3);
    assert_eq!(remaining_data, vec![0; 24]);
    assert_eq!(
        top_up_lamports,
        Rent::default().minimum_balance(zero_copy::data_end::<MonthlyContributorTopUp>() + 24)
    );
}

#[tokio::test]
async fn test_cannot_configure_monthly_contributor_top_up_rewards_twice() {
    let TopUpSetup {
        mut test_setup,
        rewards_accountant_signer,
    } = setup_for_top_up().await;

    initialize_top_up(&mut test_setup).await;

    let merkle_root = Hash::new_unique();

    test_setup
        .configure_monthly_contributor_top_up_rewards(
            YEAR,
            MONTH,
            &rewards_accountant_signer,
            3,
            merkle_root,
        )
        .await
        .unwrap();

    let (tx_err, program_logs) = simulate_configure(
        &mut test_setup,
        &rewards_accountant_signer,
        2,
        Hash::new_unique(),
    )
    .await;
    assert_eq!(
        tx_err,
        TransactionError::InstructionError(0, InstructionError::InvalidAccountData)
    );
    assert_eq!(
        program_logs.get(3).unwrap(),
        "Program log: Top-up already has a rewards root"
    );

    let (_, top_up, _, _, _) = test_setup
        .fetch_monthly_contributor_top_up(YEAR, MONTH)
        .await;
    assert_eq!(top_up.rewards_merkle_root, merkle_root);
    assert_eq!(top_up.total_contributors, 3);
}

#[tokio::test]
async fn test_cannot_configure_monthly_contributor_top_up_rewards_with_null_root_or_no_contributors(
) {
    let TopUpSetup {
        mut test_setup,
        rewards_accountant_signer,
    } = setup_for_top_up().await;

    initialize_top_up(&mut test_setup).await;

    for (total_contributors, merkle_root) in [(3, Hash::default()), (0, Hash::new_unique())] {
        let (tx_err, program_logs) = simulate_configure(
            &mut test_setup,
            &rewards_accountant_signer,
            total_contributors,
            merkle_root,
        )
        .await;
        assert_eq!(
            tx_err,
            TransactionError::InstructionError(0, InstructionError::InvalidInstructionData)
        );
        assert_eq!(
            program_logs.get(3).unwrap(),
            "Program log: Rewards root cannot be null or empty"
        );
    }
}

#[tokio::test]
async fn test_cannot_configure_monthly_contributor_top_up_rewards_without_rewards_accountant() {
    let TopUpSetup { mut test_setup, .. } = setup_for_top_up().await;

    initialize_top_up(&mut test_setup).await;

    let (tx_err, program_logs) =
        simulate_configure(&mut test_setup, &Keypair::new(), 3, Hash::new_unique()).await;
    assert_eq!(
        tx_err,
        TransactionError::InstructionError(0, InstructionError::InvalidAccountData)
    );
    assert_eq!(
        program_logs.get(2).unwrap(),
        "Program log: Unauthorized rewards accountant (account 1)"
    );
}
