use std::io;

use borsh::{BorshDeserialize, BorshSerialize};
use doublezero_program_tools::{
    account_info::{
        try_next_enumerated_account, EnumeratedAccountInfoIter, NextAccountOptions, TryNextAccounts,
    },
    zero_copy::ZeroCopyAccount,
    Discriminator, DISCRIMINATOR_LEN,
};
use solana_account_info::AccountInfo;
use solana_instruction::AccountMeta;
use solana_msg::msg;
use solana_program_error::ProgramError;
use solana_program_pack::Pack;
use solana_pubkey::Pubkey;

use crate::state::{Distribution, MonthlyContributorDistribution};

/// Seed prefix every integration program must use for its per-epoch
/// "integration distribution" PDA (seeded as `[PREFIX, dz_epoch.as_seed()]`).
pub const INTEGRATION_DISTRIBUTION_SEED_PREFIX: &[u8] = b"integration_distribution";

/// Derivation of an integration's per-epoch distribution PDA.
pub fn find_integration_distribution_address(
    integration_program_id: &Pubkey,
    dz_epoch: crate::types::DoubleZeroEpoch,
) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[INTEGRATION_DISTRIBUTION_SEED_PREFIX, &dz_epoch.as_seed()],
        integration_program_id,
    )
}

/// Derivation of an integration's 2Z bucket PDA.
pub fn find_integration_bucket_address(
    integration_program_id: &Pubkey,
    integration_distribution_key: &Pubkey,
) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[
            crate::state::TOKEN_2Z_PDA_SEED_PREFIX,
            integration_distribution_key.as_ref(),
        ],
        integration_program_id,
    )
}

/// Instructions rev-distr CPIs integration programs with. Integration
/// programs deserialize this before their own instruction enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntegrationInstructionData {
    /// Transfer the epoch's contributor-share 2Z from the integration's
    /// bucket to the destination. See [`WithdrawIntegrationRewardsAccounts`]
    /// for the account list.
    ///
    /// Admins must register the integration (via
    /// `InitializeRewardsIntegration`) **before** the target `Distribution`
    /// is initialized. Each `Distribution` snapshots the registry count at
    /// creation, so late-registered integrations are skipped for that epoch
    /// and any revenue they've already accumulated for it stays with the
    /// integration.
    WithdrawIntegrationRewards,

    /// Transfer one calendar month's contributor 2Z from the integration's
    /// monthly bucket to that month's `MonthlyContributorDistribution`. The
    /// feed-subscription program implements this for its
    /// `ContributorRewardsBucket`. See
    /// [`WithdrawMonthlyContributorRewardsAccounts`] for the account list.
    WithdrawMonthlyContributorRewards,

    /// Refuse unless no feed and no private group can still pay for the month,
    /// so the month never gets a finalized root. The feed-subscription program
    /// implements this for its `ContributorRewardsBucket`. See
    /// [`VerifyNoMonthlyContributorRewardsAccounts`] for the account list.
    VerifyNoMonthlyContributorRewards { year: u16, month: u8 },
}

impl IntegrationInstructionData {
    pub const WITHDRAW_INTEGRATION_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::integration_ix::withdraw_integration_rewards");
    pub const WITHDRAW_MONTHLY_CONTRIBUTOR_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::integration_ix::withdraw_monthly_contributor_rewards");
    pub const VERIFY_NO_MONTHLY_CONTRIBUTOR_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::integration_ix::verify_no_monthly_contributor_rewards");
}

impl BorshDeserialize for IntegrationInstructionData {
    fn deserialize_reader<R: io::Read>(reader: &mut R) -> io::Result<Self> {
        match Discriminator::deserialize_reader(reader)? {
            Self::WITHDRAW_INTEGRATION_REWARDS => Ok(Self::WithdrawIntegrationRewards),
            Self::WITHDRAW_MONTHLY_CONTRIBUTOR_REWARDS => {
                Ok(Self::WithdrawMonthlyContributorRewards)
            }
            Self::VERIFY_NO_MONTHLY_CONTRIBUTOR_REWARDS => {
                let year = BorshDeserialize::deserialize_reader(reader)?;
                let month = BorshDeserialize::deserialize_reader(reader)?;

                Ok(Self::VerifyNoMonthlyContributorRewards { year, month })
            }
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid discriminator",
            )),
        }
    }
}

impl BorshSerialize for IntegrationInstructionData {
    fn serialize<W: io::Write>(&self, writer: &mut W) -> io::Result<()> {
        match self {
            Self::WithdrawIntegrationRewards => {
                Self::WITHDRAW_INTEGRATION_REWARDS.serialize(writer)
            }
            Self::WithdrawMonthlyContributorRewards => {
                Self::WITHDRAW_MONTHLY_CONTRIBUTOR_REWARDS.serialize(writer)
            }
            Self::VerifyNoMonthlyContributorRewards { year, month } => {
                Self::VERIFY_NO_MONTHLY_CONTRIBUTOR_REWARDS.serialize(writer)?;
                year.serialize(writer)?;
                month.serialize(writer)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WithdrawIntegrationRewardsAccounts {
    pub integration_distribution_key: Pubkey,
    pub integration_2z_bucket_key: Pubkey,
    pub destination_token_account_key: Pubkey,
    pub parent_distribution_key: Pubkey,
}

impl From<WithdrawIntegrationRewardsAccounts> for Vec<AccountMeta> {
    fn from(accounts: WithdrawIntegrationRewardsAccounts) -> Self {
        let WithdrawIntegrationRewardsAccounts {
            integration_distribution_key,
            integration_2z_bucket_key,
            destination_token_account_key,
            parent_distribution_key,
        } = accounts;

        vec![
            AccountMeta::new(integration_distribution_key, false),
            AccountMeta::new(integration_2z_bucket_key, false),
            AccountMeta::new(destination_token_account_key, false),
            AccountMeta::new_readonly(parent_distribution_key, true),
            AccountMeta::new_readonly(spl_token_interface::ID, false),
        ]
    }
}

/// Handler-side view of [`WithdrawIntegrationRewardsAccounts`]. Integration
/// programs peel this out of their `accounts_iter` in one call, which
/// enforces the slot ordering, contract-level writable/signer flags, that
/// the parent `Distribution`'s `dz_epoch` matches the integration's local
/// epoch, and that the destination token account's authority is the parent
/// `Distribution` (so the bucket can only flow back to a token account the
/// parent controls).
pub struct WithdrawIntegrationRewardsHandlerAccounts<'a, 'b> {
    pub integration_distribution_info: (usize, &'a AccountInfo<'b>),
    pub integration_2z_bucket_info: (usize, &'a AccountInfo<'b>),
    pub destination_token_account_info: (usize, &'a AccountInfo<'b>),
    pub parent_distribution: ZeroCopyAccount<'a, 'b, Distribution>,
}

impl<'a, 'b> TryNextAccounts<'a, 'b, crate::types::DoubleZeroEpoch>
    for WithdrawIntegrationRewardsHandlerAccounts<'a, 'b>
{
    fn try_next_accounts(
        accounts_iter: &mut EnumeratedAccountInfoIter<'a, 'b>,
        integration_dz_epoch: crate::types::DoubleZeroEpoch,
    ) -> Result<Self, ProgramError> {
        let integration_distribution_info = try_next_enumerated_account(
            accounts_iter,
            NextAccountOptions {
                must_be_writable: true,
                ..Default::default()
            },
        )?;
        let integration_2z_bucket_info = try_next_enumerated_account(
            accounts_iter,
            NextAccountOptions {
                must_be_writable: true,
                ..Default::default()
            },
        )?;
        let destination_token_account_info = try_next_enumerated_account(
            accounts_iter,
            NextAccountOptions {
                must_be_writable: true,
                ..Default::default()
            },
        )?;
        let parent_distribution =
            ZeroCopyAccount::<Distribution>::try_next_accounts(accounts_iter, Some(&crate::ID))?;
        if !parent_distribution.info.is_signer {
            msg!("Account {} must be signer", parent_distribution.index);
            return Err(ProgramError::MissingRequiredSignature);
        }
        if parent_distribution.dz_epoch != integration_dz_epoch {
            msg!(
                "DZ epoch mismatch: integration={}, parent={}",
                integration_dz_epoch,
                parent_distribution.dz_epoch,
            );
            return Err(ProgramError::InvalidAccountData);
        }

        let destination_token_account = spl_token_interface::state::Account::unpack(
            &destination_token_account_info.1.data.borrow()[..],
        )?;
        if destination_token_account.owner != *parent_distribution.info.key {
            msg!(
                "Destination token account (account {}) authority must be parent distribution",
                destination_token_account_info.0,
            );
            return Err(ProgramError::InvalidAccountData);
        }

        Ok(Self {
            integration_distribution_info,
            integration_2z_bucket_info,
            destination_token_account_info,
            parent_distribution,
        })
    }
}

/// Accounts rev-distr passes to the feed-subscription program's `WithdrawMonthlyContributorRewards`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WithdrawMonthlyContributorRewardsAccounts {
    pub integration_rewards_bucket_key: Pubkey,
    pub integration_2z_token_account_key: Pubkey,
    pub destination_token_account_key: Pubkey,
    pub monthly_distribution_key: Pubkey,
    pub integration_program_config_key: Pubkey,
}

impl From<WithdrawMonthlyContributorRewardsAccounts> for Vec<AccountMeta> {
    fn from(accounts: WithdrawMonthlyContributorRewardsAccounts) -> Self {
        let WithdrawMonthlyContributorRewardsAccounts {
            integration_rewards_bucket_key,
            integration_2z_token_account_key,
            destination_token_account_key,
            monthly_distribution_key,
            integration_program_config_key,
        } = accounts;

        vec![
            AccountMeta::new(integration_rewards_bucket_key, false),
            AccountMeta::new(integration_2z_token_account_key, false),
            AccountMeta::new(destination_token_account_key, false),
            AccountMeta::new_readonly(monthly_distribution_key, true),
            AccountMeta::new_readonly(integration_program_config_key, false),
            AccountMeta::new_readonly(spl_token_interface::ID, false),
        ]
    }
}

/// Handler-side view of [`WithdrawMonthlyContributorRewardsAccounts`].
/// Integration programs peel this out of their `accounts_iter` in one call,
/// which enforces the slot ordering, the writable and signer flags, that the
/// `MonthlyContributorDistribution`'s year and month match the integration's
/// bucket, and that the destination token account's authority is that
/// `MonthlyContributorDistribution`.
pub struct WithdrawMonthlyContributorRewardsHandlerAccounts<'a, 'b> {
    pub integration_rewards_bucket_info: (usize, &'a AccountInfo<'b>),
    pub integration_2z_token_account_info: (usize, &'a AccountInfo<'b>),
    pub destination_token_account_info: (usize, &'a AccountInfo<'b>),
    pub monthly_distribution: ZeroCopyAccount<'a, 'b, MonthlyContributorDistribution>,
}

impl<'a, 'b> TryNextAccounts<'a, 'b, (u16, u8)>
    for WithdrawMonthlyContributorRewardsHandlerAccounts<'a, 'b>
{
    fn try_next_accounts(
        accounts_iter: &mut EnumeratedAccountInfoIter<'a, 'b>,
        (integration_year, integration_month): (u16, u8),
    ) -> Result<Self, ProgramError> {
        let integration_rewards_bucket_info = try_next_enumerated_account(
            accounts_iter,
            NextAccountOptions {
                must_be_writable: true,
                ..Default::default()
            },
        )?;
        let integration_2z_token_account_info = try_next_enumerated_account(
            accounts_iter,
            NextAccountOptions {
                must_be_writable: true,
                ..Default::default()
            },
        )?;
        let destination_token_account_info = try_next_enumerated_account(
            accounts_iter,
            NextAccountOptions {
                must_be_writable: true,
                ..Default::default()
            },
        )?;
        let monthly_distribution =
            ZeroCopyAccount::<MonthlyContributorDistribution>::try_next_accounts(
                accounts_iter,
                Some(&crate::ID),
            )?;
        if !monthly_distribution.info.is_signer {
            msg!("Account {} must be signer", monthly_distribution.index);
            return Err(ProgramError::MissingRequiredSignature);
        }
        if (monthly_distribution.year, monthly_distribution.month)
            != (integration_year, integration_month)
        {
            msg!(
                "Month mismatch: integration={}-{:02}, monthly distribution={}-{:02}",
                integration_year,
                integration_month,
                monthly_distribution.year,
                monthly_distribution.month,
            );
            return Err(ProgramError::InvalidAccountData);
        }

        let destination_token_account = spl_token_interface::state::Account::unpack(
            &destination_token_account_info.1.data.borrow()[..],
        )?;
        if destination_token_account.owner != *monthly_distribution.info.key {
            msg!(
                "Destination token account (account {}) authority must be monthly distribution",
                destination_token_account_info.0,
            );
            return Err(ProgramError::InvalidAccountData);
        }

        Ok(Self {
            integration_rewards_bucket_info,
            integration_2z_token_account_info,
            destination_token_account_info,
            monthly_distribution,
        })
    }
}

/// Accounts rev-distr passes to the feed-subscription program's
/// `VerifyNoMonthlyContributorRewards`. The bucket address may hold no account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyNoMonthlyContributorRewardsAccounts {
    pub integration_rewards_bucket_key: Pubkey,
}

impl From<VerifyNoMonthlyContributorRewardsAccounts> for Vec<AccountMeta> {
    fn from(accounts: VerifyNoMonthlyContributorRewardsAccounts) -> Self {
        let VerifyNoMonthlyContributorRewardsAccounts {
            integration_rewards_bucket_key,
        } = accounts;

        vec![AccountMeta::new_readonly(
            integration_rewards_bucket_key,
            false,
        )]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_no_monthly_contributor_rewards_borsh_roundtrip() {
        let ix = IntegrationInstructionData::VerifyNoMonthlyContributorRewards {
            year: 2027,
            month: 3,
        };

        let serialized = borsh::to_vec(&ix).unwrap();
        let mut expected =
            borsh::to_vec(&IntegrationInstructionData::VERIFY_NO_MONTHLY_CONTRIBUTOR_REWARDS)
                .unwrap();
        expected.extend_from_slice(&2027_u16.to_le_bytes());
        expected.push(3);
        assert_eq!(serialized, expected);
        assert_eq!(
            IntegrationInstructionData::try_from_slice(&serialized).unwrap(),
            ix
        );
    }

    #[test]
    fn withdraw_integration_rewards_borsh_roundtrip() {
        let ix = IntegrationInstructionData::WithdrawIntegrationRewards;

        let serialized = borsh::to_vec(&ix).unwrap();
        let deserialized = IntegrationInstructionData::try_from_slice(&serialized).unwrap();
        assert_eq!(deserialized, ix);
    }

    #[test]
    fn withdraw_integration_rewards_discriminator_is_stable() {
        let serialized =
            borsh::to_vec(&IntegrationInstructionData::WithdrawIntegrationRewards).unwrap();
        let expected =
            borsh::to_vec(&IntegrationInstructionData::WITHDRAW_INTEGRATION_REWARDS).unwrap();
        assert_eq!(serialized, expected);
        assert_eq!(serialized.len(), DISCRIMINATOR_LEN);
    }

    #[test]
    fn withdraw_integration_rewards_accounts_into_meta_preserves_order_and_flags() {
        let accounts = WithdrawIntegrationRewardsAccounts {
            integration_distribution_key: Pubkey::new_unique(),
            integration_2z_bucket_key: Pubkey::new_unique(),
            destination_token_account_key: Pubkey::new_unique(),
            parent_distribution_key: Pubkey::new_unique(),
        };
        let keys = [
            accounts.integration_distribution_key,
            accounts.integration_2z_bucket_key,
            accounts.destination_token_account_key,
            accounts.parent_distribution_key,
            spl_token_interface::ID,
        ];

        let metas: Vec<AccountMeta> = accounts.into();
        assert_eq!(metas.len(), 5);
        for (i, meta) in metas.iter().enumerate() {
            assert_eq!(meta.pubkey, keys[i]);
        }

        // Slots 0-2 are writable, not signers.
        for meta in &metas[..3] {
            assert!(meta.is_writable);
            assert!(!meta.is_signer);
        }

        // Slot 3 (rev-distr Distribution) is read-only signer.
        assert!(!metas[3].is_writable);
        assert!(metas[3].is_signer);

        // Slot 4 (SPL Token program) is read-only, not signer.
        assert!(!metas[4].is_writable);
        assert!(!metas[4].is_signer);
    }

    #[test]
    fn withdraw_monthly_contributor_rewards_borsh_roundtrip() {
        let ix = IntegrationInstructionData::WithdrawMonthlyContributorRewards;

        let serialized = borsh::to_vec(&ix).unwrap();
        assert_eq!(
            serialized,
            borsh::to_vec(&IntegrationInstructionData::WITHDRAW_MONTHLY_CONTRIBUTOR_REWARDS)
                .unwrap()
        );
        assert_eq!(
            IntegrationInstructionData::try_from_slice(&serialized).unwrap(),
            ix
        );
    }

    #[test]
    fn withdraw_monthly_contributor_rewards_accounts_into_meta_preserves_order_and_flags() {
        let accounts = WithdrawMonthlyContributorRewardsAccounts {
            integration_rewards_bucket_key: Pubkey::new_unique(),
            integration_2z_token_account_key: Pubkey::new_unique(),
            destination_token_account_key: Pubkey::new_unique(),
            monthly_distribution_key: Pubkey::new_unique(),
            integration_program_config_key: Pubkey::new_unique(),
        };
        let keys = [
            accounts.integration_rewards_bucket_key,
            accounts.integration_2z_token_account_key,
            accounts.destination_token_account_key,
            accounts.monthly_distribution_key,
            accounts.integration_program_config_key,
            spl_token_interface::ID,
        ];

        let metas = Vec::<AccountMeta>::from(accounts);
        assert_eq!(
            metas.iter().map(|meta| meta.pubkey).collect::<Vec<_>>(),
            keys
        );
        assert_eq!(
            metas
                .iter()
                .map(|meta| (meta.is_writable, meta.is_signer))
                .collect::<Vec<_>>(),
            [
                (true, false),
                (true, false),
                (true, false),
                (false, true),
                (false, false),
                (false, false),
            ]
        );
    }
}
