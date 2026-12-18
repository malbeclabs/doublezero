pub mod account;

//

use std::io;

use borsh::{BorshDeserialize, BorshSerialize};
use doublezero_program_tools::{Discriminator, DISCRIMINATOR_LEN};
use solana_pubkey::Pubkey;
use svm_hash::{merkle::MerkleProof, sha2::Hash};

use crate::types::{DoubleZeroEpoch, EpochDuration, RewardShare, SolanaValidatorDebt};

#[derive(Debug, BorshDeserialize, BorshSerialize, Clone, PartialEq, Eq)]
pub enum ProgramConfiguration {
    Flag(ProgramFlagConfiguration),
    DebtAccountant(Pubkey),
    RewardsAccountant(Pubkey),
    ContributorManager(Pubkey),
    PlaceholderKey(Pubkey),
    Sol2zSwapProgram(Pubkey),
    SolanaValidatorFeeParameters {
        base_block_rewards_pct: u16,
        priority_block_rewards_pct: u16,
        inflation_rewards_pct: u16,
        jito_tips_pct: u16,
        fixed_sol_amount: u32,
        _unused: [u8; 28],
    },
    CalculationGracePeriodMinutes(u16),
    CommunityBurnRateParameters {
        limit: u32,
        dz_epochs_to_increasing: EpochDuration,
        dz_epochs_to_limit: EpochDuration,
        initial_rate: Option<u32>,
    },
    PlaceholderRelayLamports(u32),
    DistributeRewardsRelayLamports(u32),
    MinimumEpochDurationToFinalizeRewards(u8),
    DistributionInitializationGracePeriodMinutes(u16),
    FeatureActivation {
        feature: ProgramFeatureConfiguration,
        activation_epoch: DoubleZeroEpoch,
    },
    MonthlyContributorRewardsProgram(Pubkey),
}

#[derive(Debug, BorshDeserialize, BorshSerialize, Clone, PartialEq, Eq)]
pub enum ProgramFlagConfiguration {
    IsPaused(bool),
}

#[derive(Debug, BorshDeserialize, BorshSerialize, Clone, Copy, PartialEq, Eq)]
pub enum ProgramFeatureConfiguration {
    SolanaValidatorDebtWriteOff,
}

#[derive(Debug, BorshDeserialize, BorshSerialize, Clone, PartialEq, Eq)]
pub enum ContributorRewardsConfiguration {
    Recipients(Vec<(Pubkey, u16)>),
    IsSetRewardsManagerBlocked(bool),
}

#[derive(Debug, BorshDeserialize, BorshSerialize, Clone, PartialEq, Eq)]
pub enum DistributionMerkleRootKind {
    SolanaValidatorDebt(SolanaValidatorDebt),
    RewardShare(RewardShare),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevenueDistributionInstructionData {
    InitializeProgram,
    MigrateProgramAccounts,
    SetAdmin(Pubkey),
    ConfigureProgram(ProgramConfiguration),
    InitializeJournal,
    InitializeDistribution,
    ConfigureDistributionDebt {
        total_validators: u32,
        total_debt: u64,
        merkle_root: Hash,
    },
    FinalizeDistributionDebt,
    ConfigureDistributionRewards {
        total_contributors: u32,
        merkle_root: Hash,
    },
    FinalizeDistributionRewards,
    DistributeRewards {
        unit_share: u32,
        economic_burn_rate: u32,
        proof: MerkleProof,
    },
    InitializeContributorRewards(Pubkey),
    SetRewardsManager(Pubkey),
    ConfigureContributorRewards(ContributorRewardsConfiguration),
    VerifyDistributionMerkleRoot {
        kind: DistributionMerkleRootKind,
        proof: MerkleProof,
    },
    InitializeSolanaValidatorDeposit(Pubkey),
    PaySolanaValidatorDebt {
        amount: u64,
        proof: MerkleProof,
    },
    EnableSolanaValidatorDebtWriteOff,
    WriteOffSolanaValidatorDebt {
        amount: u64,
        proof: MerkleProof,
    },
    InitializeSwapDestination,
    SweepDistributionTokens,
    WithdrawSol(u64),
    SetDistributionEconomicBurnRate(u32),
    WithdrawSolanaValidatorDeposit,

    /// Only the admin can register a program as a rewards integration. The
    /// integration program account must be passed in and must be executable.
    /// This creates a `RewardsIntegration` PDA that stores the integration's
    /// program ID. Registration is a prerequisite for that program to drive
    /// `DistributeIntegrationRewards`.
    InitializeRewardsIntegration,

    /// CPIs into a whitelisted integration's `WithdrawIntegrationRewards`
    /// handler and credits the transferred 2Z into the current epoch's
    /// `Distribution`. The target integration is identified by the passed
    /// `RewardsIntegration` PDA; rev-distr signs the `Distribution` PDA so
    /// the integration can verify the caller.
    CollectIntegrationRewards,

    InitializeMonthlyContributorDistribution {
        year: u16,
        month: u8,
    },
    ConfigureMonthlyContributorDistributionRewards {
        total_contributors: u32,
        merkle_root: Hash,
    },
    FinalizeMonthlyContributorDistributionRewards,

    /// CPIs into the `WithdrawMonthlyContributorRewards` handler of the program
    /// set by `ProgramConfiguration::MonthlyContributorRewardsProgram`, which is
    /// the feed-subscription program, and credits the transferred 2Z into the
    /// month's `MonthlyContributorDistribution`, which it then marks collected.
    /// Rev-distr signs the `MonthlyContributorDistribution` PDA so the program
    /// can verify the caller.
    /// Rev-distr also forwards the program's config account unread, so the
    /// program can refuse the withdraw while it is paused.
    CollectMonthlyContributorRewards,

    /// Pays one leaf of a collected, finalized `MonthlyContributorDistribution`.
    /// The leaf is `RewardShare::new(service_key, unit_share, false, 0)` in an
    /// indexed tree with `RewardShare::LEAF_PREFIX`.
    DistributeMonthlyContributorRewards {
        unit_share: u32,
        proof: MerkleProof,
    },

    /// Creates the `MonthlyContributorTopUp` of a month. When the month's
    /// `MonthlyContributorDistribution` has a finalized root, the top-up copies
    /// that root. Otherwise rev-distr CPIs into the monthly contributor rewards
    /// program's `VerifyNoMonthlyContributorRewards`, and the top-up waits for
    /// `ConfigureMonthlyContributorTopUpRewards`.
    InitializeMonthlyContributorTopUp {
        year: u16,
        month: u8,
    },

    /// Adds the 2Z that arrived in the top-up's 2Z token account since the
    /// last collect.
    CollectMonthlyContributorTopUp,

    ConfigureMonthlyContributorTopUpRewards {
        total_contributors: u32,
        merkle_root: Hash,
    },
}

impl RevenueDistributionInstructionData {
    pub const INITIALIZE_PROGRAM: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::initialize_program");
    pub const MIGRATE_PROGRAM_ACCOUNTS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::migrate_program_accounts");
    pub const SET_ADMIN: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::set_admin");
    pub const CONFIGURE_PROGRAM: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::configure_program");
    pub const INITIALIZE_JOURNAL: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::initialize_journal");
    pub const INITIALIZE_DISTRIBUTION: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::initialize_distribution");
    pub const CONFIGURE_DISTRIBUTION_DEBT: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::configure_distribution_debt");
    pub const FINALIZE_DISTRIBUTION_DEBT: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::finalize_distribution_debt");
    pub const CONFIGURE_DISTRIBUTION_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::configure_distribution_rewards");
    pub const FINALIZE_DISTRIBUTION_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::finalize_distribution_rewards");
    pub const DISTRIBUTE_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::distribute_rewards");
    pub const INITIALIZE_CONTRIBUTOR_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::initialize_contributor_rewards");
    pub const SET_REWARDS_MANAGER: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::set_rewards_manager");
    pub const CONFIGURE_CONTRIBUTOR_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::configure_contributor_rewards");
    pub const VERIFY_DISTRIBUTION_MERKLE_ROOT: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::verify_distribution_merkle_root");
    pub const INITIALIZE_SOLANA_VALIDATOR_DEPOSIT: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::initialize_solana_validator_deposit");
    pub const PAY_SOLANA_VALIDATOR_DEBT: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::pay_solana_validator_debt");
    pub const ENABLE_SOLANA_VALIDATOR_DEBT_WRITE_OFF: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::enable_solana_validator_debt_write_off");
    pub const WRITE_OFF_SOLANA_VALIDATOR_DEBT: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::write_off_solana_validator_debt");
    pub const INITIALIZE_SWAP_DESTINATION: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::initialize_swap_destination");
    pub const WITHDRAW_SOL: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::withdraw_sol");
    pub const SET_DISTRIBUTION_ECONOMIC_BURN_RATE: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::set_distribution_economic_burn_rate");
    pub const WITHDRAW_SOLANA_VALIDATOR_DEPOSIT: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::withdraw_solana_validator_deposit");
    pub const INITIALIZE_REWARDS_INTEGRATION: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::initialize_rewards_integration");
    pub const COLLECT_INTEGRATION_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::collect_integration_rewards");
    pub const INITIALIZE_MONTHLY_CONTRIBUTOR_DISTRIBUTION: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::initialize_monthly_contributor_distribution");
    pub const CONFIGURE_MONTHLY_CONTRIBUTOR_DISTRIBUTION_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::configure_monthly_contributor_distribution_rewards");
    pub const FINALIZE_MONTHLY_CONTRIBUTOR_DISTRIBUTION_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::finalize_monthly_contributor_distribution_rewards");
    pub const COLLECT_MONTHLY_CONTRIBUTOR_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::collect_monthly_contributor_rewards");
    pub const DISTRIBUTE_MONTHLY_CONTRIBUTOR_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::distribute_monthly_contributor_rewards");
    pub const INITIALIZE_MONTHLY_CONTRIBUTOR_TOP_UP: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::initialize_monthly_contributor_top_up");
    pub const COLLECT_MONTHLY_CONTRIBUTOR_TOP_UP: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::collect_monthly_contributor_top_up");
    pub const CONFIGURE_MONTHLY_CONTRIBUTOR_TOP_UP_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::configure_monthly_contributor_top_up_rewards");

    //
    // Versioned instruction selectors.
    //

    pub const SWEEP_DISTRIBUTION_TOKENS_V1: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::sweep_distribution_tokens::v1");
}

impl BorshDeserialize for RevenueDistributionInstructionData {
    fn deserialize_reader<R: io::Read>(reader: &mut R) -> std::io::Result<Self> {
        match Discriminator::deserialize_reader(reader)? {
            Self::INITIALIZE_PROGRAM => Ok(Self::InitializeProgram),
            Self::MIGRATE_PROGRAM_ACCOUNTS => Ok(Self::MigrateProgramAccounts),
            Self::SET_ADMIN => BorshDeserialize::deserialize_reader(reader).map(Self::SetAdmin),
            Self::CONFIGURE_PROGRAM => {
                BorshDeserialize::deserialize_reader(reader).map(Self::ConfigureProgram)
            }
            Self::INITIALIZE_JOURNAL => Ok(Self::InitializeJournal),
            Self::INITIALIZE_DISTRIBUTION => Ok(Self::InitializeDistribution),
            Self::CONFIGURE_DISTRIBUTION_DEBT => {
                let total_validators = BorshDeserialize::deserialize_reader(reader)?;
                let total_debt = BorshDeserialize::deserialize_reader(reader)?;
                let merkle_root = BorshDeserialize::deserialize_reader(reader)?;

                Ok(Self::ConfigureDistributionDebt {
                    total_validators,
                    total_debt,
                    merkle_root,
                })
            }
            Self::FINALIZE_DISTRIBUTION_DEBT => Ok(Self::FinalizeDistributionDebt),
            Self::CONFIGURE_DISTRIBUTION_REWARDS => {
                let total_contributors = BorshDeserialize::deserialize_reader(reader)?;
                let merkle_root = BorshDeserialize::deserialize_reader(reader)?;

                Ok(Self::ConfigureDistributionRewards {
                    total_contributors,
                    merkle_root,
                })
            }
            Self::FINALIZE_DISTRIBUTION_REWARDS => Ok(Self::FinalizeDistributionRewards),
            Self::DISTRIBUTE_REWARDS => {
                let unit_share = BorshDeserialize::deserialize_reader(reader)?;
                let economic_burn_rate = BorshDeserialize::deserialize_reader(reader)?;
                let proof = BorshDeserialize::deserialize_reader(reader)?;

                Ok(Self::DistributeRewards {
                    unit_share,
                    economic_burn_rate,
                    proof,
                })
            }
            Self::INITIALIZE_CONTRIBUTOR_REWARDS => {
                BorshDeserialize::deserialize_reader(reader).map(Self::InitializeContributorRewards)
            }
            Self::SET_REWARDS_MANAGER => {
                BorshDeserialize::deserialize_reader(reader).map(Self::SetRewardsManager)
            }
            Self::CONFIGURE_CONTRIBUTOR_REWARDS => {
                ContributorRewardsConfiguration::deserialize_reader(reader)
                    .map(Self::ConfigureContributorRewards)
            }
            Self::VERIFY_DISTRIBUTION_MERKLE_ROOT => {
                let kind = BorshDeserialize::deserialize_reader(reader)?;
                let proof = BorshDeserialize::deserialize_reader(reader)?;

                Ok(Self::VerifyDistributionMerkleRoot { kind, proof })
            }
            Self::INITIALIZE_SOLANA_VALIDATOR_DEPOSIT => {
                BorshDeserialize::deserialize_reader(reader)
                    .map(Self::InitializeSolanaValidatorDeposit)
            }
            Self::PAY_SOLANA_VALIDATOR_DEBT => {
                let amount = BorshDeserialize::deserialize_reader(reader)?;
                let proof = BorshDeserialize::deserialize_reader(reader)?;

                Ok(Self::PaySolanaValidatorDebt { amount, proof })
            }
            Self::ENABLE_SOLANA_VALIDATOR_DEBT_WRITE_OFF => {
                Ok(Self::EnableSolanaValidatorDebtWriteOff)
            }
            Self::WRITE_OFF_SOLANA_VALIDATOR_DEBT => {
                let amount = BorshDeserialize::deserialize_reader(reader)?;
                let proof = BorshDeserialize::deserialize_reader(reader)?;

                Ok(Self::WriteOffSolanaValidatorDebt { amount, proof })
            }
            Self::INITIALIZE_SWAP_DESTINATION => Ok(Self::InitializeSwapDestination),
            Self::SWEEP_DISTRIBUTION_TOKENS_V1 => Ok(Self::SweepDistributionTokens),
            Self::WITHDRAW_SOL => {
                BorshDeserialize::deserialize_reader(reader).map(Self::WithdrawSol)
            }
            Self::SET_DISTRIBUTION_ECONOMIC_BURN_RATE => {
                BorshDeserialize::deserialize_reader(reader)
                    .map(Self::SetDistributionEconomicBurnRate)
            }
            Self::WITHDRAW_SOLANA_VALIDATOR_DEPOSIT => Ok(Self::WithdrawSolanaValidatorDeposit),
            Self::INITIALIZE_REWARDS_INTEGRATION => Ok(Self::InitializeRewardsIntegration),
            Self::COLLECT_INTEGRATION_REWARDS => Ok(Self::CollectIntegrationRewards),
            Self::INITIALIZE_MONTHLY_CONTRIBUTOR_DISTRIBUTION => {
                let year = BorshDeserialize::deserialize_reader(reader)?;
                let month = BorshDeserialize::deserialize_reader(reader)?;

                Ok(Self::InitializeMonthlyContributorDistribution { year, month })
            }
            Self::CONFIGURE_MONTHLY_CONTRIBUTOR_DISTRIBUTION_REWARDS => {
                let total_contributors = BorshDeserialize::deserialize_reader(reader)?;
                let merkle_root = BorshDeserialize::deserialize_reader(reader)?;

                Ok(Self::ConfigureMonthlyContributorDistributionRewards {
                    total_contributors,
                    merkle_root,
                })
            }
            Self::FINALIZE_MONTHLY_CONTRIBUTOR_DISTRIBUTION_REWARDS => {
                Ok(Self::FinalizeMonthlyContributorDistributionRewards)
            }
            Self::COLLECT_MONTHLY_CONTRIBUTOR_REWARDS => Ok(Self::CollectMonthlyContributorRewards),
            Self::DISTRIBUTE_MONTHLY_CONTRIBUTOR_REWARDS => {
                let unit_share = BorshDeserialize::deserialize_reader(reader)?;
                let proof = BorshDeserialize::deserialize_reader(reader)?;

                Ok(Self::DistributeMonthlyContributorRewards { unit_share, proof })
            }
            Self::INITIALIZE_MONTHLY_CONTRIBUTOR_TOP_UP => {
                let year = BorshDeserialize::deserialize_reader(reader)?;
                let month = BorshDeserialize::deserialize_reader(reader)?;

                Ok(Self::InitializeMonthlyContributorTopUp { year, month })
            }
            Self::COLLECT_MONTHLY_CONTRIBUTOR_TOP_UP => Ok(Self::CollectMonthlyContributorTopUp),
            Self::CONFIGURE_MONTHLY_CONTRIBUTOR_TOP_UP_REWARDS => {
                let total_contributors = BorshDeserialize::deserialize_reader(reader)?;
                let merkle_root = BorshDeserialize::deserialize_reader(reader)?;

                Ok(Self::ConfigureMonthlyContributorTopUpRewards {
                    total_contributors,
                    merkle_root,
                })
            }
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid discriminator",
            )),
        }
    }
}

impl BorshSerialize for RevenueDistributionInstructionData {
    fn serialize<W: io::Write>(&self, writer: &mut W) -> io::Result<()> {
        match self {
            Self::InitializeProgram => Self::INITIALIZE_PROGRAM.serialize(writer),
            Self::MigrateProgramAccounts => Self::MIGRATE_PROGRAM_ACCOUNTS.serialize(writer),
            Self::SetAdmin(admin_key) => {
                Self::SET_ADMIN.serialize(writer)?;
                admin_key.serialize(writer)
            }
            Self::ConfigureProgram(setting) => {
                Self::CONFIGURE_PROGRAM.serialize(writer)?;
                setting.serialize(writer)
            }
            Self::InitializeJournal => Self::INITIALIZE_JOURNAL.serialize(writer),
            Self::InitializeDistribution => Self::INITIALIZE_DISTRIBUTION.serialize(writer),
            Self::ConfigureDistributionDebt {
                total_validators,
                total_debt,
                merkle_root,
            } => {
                Self::CONFIGURE_DISTRIBUTION_DEBT.serialize(writer)?;
                total_validators.serialize(writer)?;
                total_debt.serialize(writer)?;
                merkle_root.serialize(writer)
            }
            Self::FinalizeDistributionDebt => Self::FINALIZE_DISTRIBUTION_DEBT.serialize(writer),
            Self::ConfigureDistributionRewards {
                total_contributors,
                merkle_root,
            } => {
                Self::CONFIGURE_DISTRIBUTION_REWARDS.serialize(writer)?;
                total_contributors.serialize(writer)?;
                merkle_root.serialize(writer)
            }
            Self::FinalizeDistributionRewards => {
                Self::FINALIZE_DISTRIBUTION_REWARDS.serialize(writer)
            }
            Self::DistributeRewards {
                unit_share,
                economic_burn_rate,
                proof,
            } => {
                Self::DISTRIBUTE_REWARDS.serialize(writer)?;
                unit_share.serialize(writer)?;
                economic_burn_rate.serialize(writer)?;
                proof.serialize(writer)
            }
            Self::InitializeContributorRewards(service_key) => {
                Self::INITIALIZE_CONTRIBUTOR_REWARDS.serialize(writer)?;
                service_key.serialize(writer)
            }
            Self::SetRewardsManager(rewards_manager_key) => {
                Self::SET_REWARDS_MANAGER.serialize(writer)?;
                rewards_manager_key.serialize(writer)
            }
            Self::ConfigureContributorRewards(setting) => {
                Self::CONFIGURE_CONTRIBUTOR_REWARDS.serialize(writer)?;
                setting.serialize(writer)
            }
            Self::VerifyDistributionMerkleRoot { kind, proof } => {
                Self::VERIFY_DISTRIBUTION_MERKLE_ROOT.serialize(writer)?;
                kind.serialize(writer)?;
                proof.serialize(writer)
            }
            Self::InitializeSolanaValidatorDeposit(solana_validator_deposit_key) => {
                Self::INITIALIZE_SOLANA_VALIDATOR_DEPOSIT.serialize(writer)?;
                solana_validator_deposit_key.serialize(writer)
            }
            Self::PaySolanaValidatorDebt { amount, proof } => {
                Self::PAY_SOLANA_VALIDATOR_DEBT.serialize(writer)?;
                amount.serialize(writer)?;
                proof.serialize(writer)
            }
            Self::EnableSolanaValidatorDebtWriteOff => {
                Self::ENABLE_SOLANA_VALIDATOR_DEBT_WRITE_OFF.serialize(writer)
            }
            Self::WriteOffSolanaValidatorDebt { amount, proof } => {
                Self::WRITE_OFF_SOLANA_VALIDATOR_DEBT.serialize(writer)?;
                amount.serialize(writer)?;
                proof.serialize(writer)
            }
            Self::InitializeSwapDestination => Self::INITIALIZE_SWAP_DESTINATION.serialize(writer),
            Self::SweepDistributionTokens => Self::SWEEP_DISTRIBUTION_TOKENS_V1.serialize(writer),
            Self::WithdrawSol(amount) => {
                Self::WITHDRAW_SOL.serialize(writer)?;
                amount.serialize(writer)
            }
            Self::SetDistributionEconomicBurnRate(burn_rate_value) => {
                Self::SET_DISTRIBUTION_ECONOMIC_BURN_RATE.serialize(writer)?;
                burn_rate_value.serialize(writer)
            }
            Self::WithdrawSolanaValidatorDeposit => {
                Self::WITHDRAW_SOLANA_VALIDATOR_DEPOSIT.serialize(writer)
            }
            Self::InitializeRewardsIntegration => {
                Self::INITIALIZE_REWARDS_INTEGRATION.serialize(writer)
            }
            Self::CollectIntegrationRewards => Self::COLLECT_INTEGRATION_REWARDS.serialize(writer),
            Self::InitializeMonthlyContributorDistribution { year, month } => {
                Self::INITIALIZE_MONTHLY_CONTRIBUTOR_DISTRIBUTION.serialize(writer)?;
                year.serialize(writer)?;
                month.serialize(writer)
            }
            Self::ConfigureMonthlyContributorDistributionRewards {
                total_contributors,
                merkle_root,
            } => {
                Self::CONFIGURE_MONTHLY_CONTRIBUTOR_DISTRIBUTION_REWARDS.serialize(writer)?;
                total_contributors.serialize(writer)?;
                merkle_root.serialize(writer)
            }
            Self::FinalizeMonthlyContributorDistributionRewards => {
                Self::FINALIZE_MONTHLY_CONTRIBUTOR_DISTRIBUTION_REWARDS.serialize(writer)
            }
            Self::CollectMonthlyContributorRewards => {
                Self::COLLECT_MONTHLY_CONTRIBUTOR_REWARDS.serialize(writer)
            }
            Self::DistributeMonthlyContributorRewards { unit_share, proof } => {
                Self::DISTRIBUTE_MONTHLY_CONTRIBUTOR_REWARDS.serialize(writer)?;
                unit_share.serialize(writer)?;
                proof.serialize(writer)
            }
            Self::InitializeMonthlyContributorTopUp { year, month } => {
                Self::INITIALIZE_MONTHLY_CONTRIBUTOR_TOP_UP.serialize(writer)?;
                year.serialize(writer)?;
                month.serialize(writer)
            }
            Self::CollectMonthlyContributorTopUp => {
                Self::COLLECT_MONTHLY_CONTRIBUTOR_TOP_UP.serialize(writer)
            }
            Self::ConfigureMonthlyContributorTopUpRewards {
                total_contributors,
                merkle_root,
            } => {
                Self::CONFIGURE_MONTHLY_CONTRIBUTOR_TOP_UP_REWARDS.serialize(writer)?;
                total_contributors.serialize(writer)?;
                merkle_root.serialize(writer)
            }
        }
    }
}
