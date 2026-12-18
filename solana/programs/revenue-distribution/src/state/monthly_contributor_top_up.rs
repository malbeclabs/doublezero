use bytemuck::{Pod, Zeroable};
use doublezero_program_tools::{types::StorageGap, Discriminator, PrecomputedDiscriminator};
use solana_pubkey::Pubkey;
use svm_hash::sha2::Hash;

/// Account that pays the 2Z of late reseller batches for one calendar month to
/// the contributors of that month. Its 2Z token PDA holds that 2Z.
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
#[repr(C, align(8))]
pub struct MonthlyContributorTopUp {
    pub year: u16,
    pub month: u8,

    pub bump_seed: u8,
    pub token_2z_pda_bump_seed: u8,
    _padding_0: [u8; 3],

    // A null root means the month has no root yet.
    pub rewards_merkle_root: Hash,

    pub total_contributors: u32,
    _padding_1: [u8; 4],

    pub collected_2z_amount: u64,
    pub distributed_2z_amount: u64,

    _storage_gap: StorageGap<4>,
}

impl PrecomputedDiscriminator for MonthlyContributorTopUp {
    const DISCRIMINATOR: Discriminator<8> =
        Discriminator::new_sha2(b"dz::account::monthly_contributor_top_up");
}

impl MonthlyContributorTopUp {
    pub const SEED_PREFIX: &'static [u8] = b"monthly_contributor_top_up";

    // A buyer can pay for a month until 4 days after the month ends. This is the same window as
    // the feed program's `FINALIZE_FEED_DISTRIBUTION_GRACE_SECONDS`.
    pub const PAYMENT_WINDOW_SECONDS: i64 = 4 * 86_400;

    // The remaining data holds one u64 per contributor: the 2Z paid to that
    // contributor so far, at the contributor's leaf index.
    pub const PAID_AMOUNT_LEN: usize = size_of::<u64>();

    pub fn find_address(year: u16, month: u8) -> (Pubkey, u8) {
        Pubkey::find_program_address(
            &[Self::SEED_PREFIX, &year.to_le_bytes(), &[month]],
            &crate::ID,
        )
    }

    #[inline]
    pub fn has_rewards_merkle_root(&self) -> bool {
        self.rewards_merkle_root != Hash::default()
    }

    #[inline]
    pub fn paid_amounts_len(total_contributors: u32) -> usize {
        (total_contributors as usize).saturating_mul(Self::PAID_AMOUNT_LEN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_has_rewards_merkle_root() {
        let mut top_up = MonthlyContributorTopUp::default();
        assert!(!top_up.has_rewards_merkle_root());

        top_up.rewards_merkle_root = Hash::new_from_array([1; 32]);
        assert!(top_up.has_rewards_merkle_root());
    }

    #[test]
    fn test_paid_amounts_len() {
        assert_eq!(MonthlyContributorTopUp::paid_amounts_len(0), 0);
        assert_eq!(MonthlyContributorTopUp::paid_amounts_len(3), 24);
    }
}
