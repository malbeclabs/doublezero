mod common;

//

use doublezero_revenue_distribution::{
    instruction::{ProgramConfiguration, ProgramFeatureConfiguration, ProgramFlagConfiguration},
    state::{
        self, find_withdraw_sol_authority_address, CommunityBurnRateParameters, ProgramConfig,
    },
    types::{BurnRate, DoubleZeroEpoch, ValidatorFee},
};
use solana_keypair::Keypair;
use solana_program_test::tokio;
use solana_pubkey::Pubkey;
use solana_signer::Signer;

//
// Setup.
//

struct ConfigureProgramSetup {
    test_setup: common::ProgramTestWithOwner,
    admin_signer: Keypair,
}

async fn setup_for_configure_program() -> ConfigureProgramSetup {
    let mut test_setup = common::start_test().await;

    let admin_signer = Keypair::new();

    test_setup
        .initialize_program()
        .await
        .unwrap()
        .set_admin(&admin_signer.pubkey())
        .await
        .unwrap();

    ConfigureProgramSetup {
        test_setup,
        admin_signer,
    }
}

//
// Configure program — happy path.
//

#[tokio::test]
async fn test_configure_program() {
    let ConfigureProgramSetup {
        mut test_setup,
        admin_signer,
    } = setup_for_configure_program().await;

    // Test inputs.

    // Flags.
    let should_pause = false;

    // Other settings.
    let debt_accountant_key = Pubkey::new_unique();
    let rewards_accountant_key = Pubkey::new_unique();
    let contributor_manager_key = Pubkey::new_unique();
    let sol_2z_swap_program_id = Pubkey::new_unique();
    let monthly_contributor_rewards_program_id = Pubkey::new_unique();

    // Distribution settings.
    let calculation_grace_period_minutes = 6 * 60;
    let minimum_epoch_duration_to_finalize_rewards = 10;

    // -- Solana validator fee parameters.
    let base_block_rewards_pct = 500; // 5%
    let priority_block_rewards_pct = 69; // 0.69%
    let inflation_rewards_pct = 420; // 4.2%
    let jito_tips_pct = 20; // 0.2%
    let fixed_sol_amount = u32::checked_pow(10, 9).unwrap(); // 1 SOL

    // -- Community burn rate.
    let initial_cbr = 100_000_000; // 10%.
    let cbr_limit = 500_000_000; // 50%.
    let dz_epochs_to_increasing_cbr = 10;
    let dz_epochs_to_cbr_limit = 20;

    // Relay settings.
    let distribute_rewards_relay_lamports = 10_000;

    // Feature activation.
    let debt_write_off_feature_activation_epoch = DoubleZeroEpoch::new(1);

    test_setup
        .configure_program(
            &admin_signer,
            [
                ProgramConfiguration::Flag(ProgramFlagConfiguration::IsPaused(should_pause)),
                ProgramConfiguration::DebtAccountant(debt_accountant_key),
                ProgramConfiguration::RewardsAccountant(rewards_accountant_key),
                ProgramConfiguration::ContributorManager(contributor_manager_key),
                ProgramConfiguration::CalculationGracePeriodMinutes(
                    calculation_grace_period_minutes,
                ),
                ProgramConfiguration::Sol2zSwapProgram(sol_2z_swap_program_id),
                ProgramConfiguration::SolanaValidatorFeeParameters {
                    base_block_rewards_pct,
                    priority_block_rewards_pct,
                    inflation_rewards_pct,
                    jito_tips_pct,
                    fixed_sol_amount,
                    _unused: Default::default(),
                },
                ProgramConfiguration::CommunityBurnRateParameters {
                    limit: cbr_limit,
                    dz_epochs_to_increasing: dz_epochs_to_increasing_cbr,
                    dz_epochs_to_limit: dz_epochs_to_cbr_limit,
                    initial_rate: Some(initial_cbr),
                },
                ProgramConfiguration::DistributeRewardsRelayLamports(
                    distribute_rewards_relay_lamports,
                ),
                ProgramConfiguration::MinimumEpochDurationToFinalizeRewards(
                    minimum_epoch_duration_to_finalize_rewards,
                ),
                ProgramConfiguration::FeatureActivation {
                    feature: ProgramFeatureConfiguration::SolanaValidatorDebtWriteOff,
                    activation_epoch: debt_write_off_feature_activation_epoch,
                },
                ProgramConfiguration::MonthlyContributorRewardsProgram(
                    monthly_contributor_rewards_program_id,
                ),
            ],
        )
        .await
        .unwrap();

    let (_, withdraw_sol_authority_bump) =
        find_withdraw_sol_authority_address(&sol_2z_swap_program_id);

    let (program_config_key, program_config, _) = test_setup.fetch_program_config().await;

    let mut expected_program_config = ProgramConfig::default();
    expected_program_config.bump_seed = ProgramConfig::find_address().1;
    expected_program_config.reserve_2z_bump_seed =
        state::find_2z_token_pda_address(&program_config_key).1;
    expected_program_config.withdraw_sol_authority_bump_seed = withdraw_sol_authority_bump;
    expected_program_config.admin_key = admin_signer.pubkey();
    expected_program_config.contributor_manager_key = contributor_manager_key;
    expected_program_config.set_is_paused(should_pause);
    expected_program_config.debt_accountant_key = debt_accountant_key;
    expected_program_config.rewards_accountant_key = rewards_accountant_key;
    expected_program_config.sol_2z_swap_program_id = sol_2z_swap_program_id;
    expected_program_config.debt_write_off_feature_activation_epoch =
        debt_write_off_feature_activation_epoch;
    expected_program_config.monthly_contributor_rewards_program_id =
        monthly_contributor_rewards_program_id;

    let expected_distribution_params = &mut expected_program_config.distribution_parameters;
    expected_distribution_params.calculation_grace_period_minutes =
        calculation_grace_period_minutes;
    expected_distribution_params.minimum_epoch_duration_to_finalize_rewards =
        minimum_epoch_duration_to_finalize_rewards;

    let expected_solana_validator_fee_params =
        &mut expected_distribution_params.solana_validator_fee_parameters;
    expected_solana_validator_fee_params.base_block_rewards_pct =
        ValidatorFee::new(base_block_rewards_pct).unwrap();
    expected_solana_validator_fee_params.priority_block_rewards_pct =
        ValidatorFee::new(priority_block_rewards_pct).unwrap();
    expected_solana_validator_fee_params.inflation_rewards_pct =
        ValidatorFee::new(inflation_rewards_pct).unwrap();
    expected_solana_validator_fee_params.jito_tips_pct = ValidatorFee::new(jito_tips_pct).unwrap();
    expected_solana_validator_fee_params.fixed_sol_amount = fixed_sol_amount;

    expected_distribution_params.community_burn_rate_parameters = CommunityBurnRateParameters::new(
        BurnRate::new(initial_cbr).unwrap(),
        BurnRate::new(cbr_limit).unwrap(),
        dz_epochs_to_increasing_cbr,
        dz_epochs_to_cbr_limit,
    )
    .unwrap();

    let expected_relay_params = &mut expected_program_config.relay_parameters;
    expected_relay_params.distribute_rewards_lamports = distribute_rewards_relay_lamports;
    assert_eq!(program_config, expected_program_config);
}
