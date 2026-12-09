use bytemuck::{Pod, Zeroable};
use solana_sdk::{pubkey::Pubkey, signature::Signature};
use svm_hash::sha2::{Hash, hashv};

/// Canonical authorization message for `ConfigureFeedPublisherRewards`, byte for byte the
/// program's. The validator identity signs `to_hex_encoded()` with `solana sign-offchain-message`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct ConfigureFeedPublisherRewardsAuthMessage {
    pub program_id: Pubkey,
    pub genesis_hash: Pubkey,
    pub node_id: Pubkey,
    pub rewards_token_owner_key: Pubkey,
    pub rewards_token_mint_key: Pubkey,
    /// The sha256 of the Protocol Terms text the validator accepts: the program's `terms_sha256`,
    /// or all zero while the program has none.
    pub terms_sha256: [u8; 32],
    pub deadline_slot: u64,
}

impl ConfigureFeedPublisherRewardsAuthMessage {
    pub const DOMAIN_TAG: &'static [u8] = b"dz::configure_feed_publisher_rewards::v3";

    pub const OFFCHAIN_MESSAGE_LENGTH: u16 = 64;

    /// The furthest ahead of the current slot the program accepts a deadline.
    pub const MAX_DEADLINE_SLOTS_AHEAD: u64 = 216_000;

    pub fn hash(&self) -> Hash {
        hashv(&[Self::DOMAIN_TAG, bytemuck::bytes_of(self)])
    }

    /// Lower-case hex of `hash()`, the exact string passed to `solana sign-offchain-message`.
    pub fn to_hex_encoded(&self) -> [u8; Self::OFFCHAIN_MESSAGE_LENGTH as usize] {
        let mut buf = [0; Self::OFFCHAIN_MESSAGE_LENGTH as usize];
        hex::encode_to_slice(self.hash().to_bytes(), &mut buf)
            .expect("hash is 32 bytes, buffer is 64 bytes");
        buf
    }

    /// Whether `signature` is the `node_id` signature over `to_hex_encoded()` that
    /// `solana sign-offchain-message` makes, as the program checks it. Any field that differs from
    /// the signed one, such as a terms hash that changed since signing, fails the check.
    pub fn has_valid_signature(&self, signature: &Signature) -> bool {
        let mut envelope = b"\xffsolana offchain".to_vec();
        // Header version 0, then format 0: restricted ASCII.
        envelope.extend_from_slice(&[0, 0]);
        envelope.extend_from_slice(&Self::OFFCHAIN_MESSAGE_LENGTH.to_le_bytes());
        envelope.extend_from_slice(&self.to_hex_encoded());
        signature.verify(self.node_id.as_ref(), &envelope)
    }
}

#[cfg(test)]
mod tests {
    use solana_offchain_message::OffchainMessage;
    use solana_sdk::signature::{Keypair, Signer};

    use super::*;

    #[test]
    fn test_hex_matches_the_program_for_fixed_terms() {
        let message = ConfigureFeedPublisherRewardsAuthMessage {
            program_id: Pubkey::new_from_array([1; 32]),
            genesis_hash: Pubkey::new_from_array([5; 32]),
            node_id: Pubkey::new_from_array([2; 32]),
            rewards_token_owner_key: Pubkey::new_from_array([3; 32]),
            rewards_token_mint_key: Pubkey::new_from_array([4; 32]),
            terms_sha256: [6; 32],
            deadline_slot: 0xdead_beef,
        };

        // What the feed program's own `to_hex_encoded` returns for these terms.
        assert_eq!(
            &message.to_hex_encoded(),
            b"966a4cb31b6d05bf02ac0cc1f5933eebbead0a30fc6f04b463041928f7bfd769"
        );
    }

    // `OffchainMessage` is what `solana sign-offchain-message` signs with. The envelope below is
    // the one the program rebuilds from its own constants before it verifies.
    #[test]
    fn test_offchain_signature_verifies_over_the_program_envelope() {
        let keypair = Keypair::new();
        let message = ConfigureFeedPublisherRewardsAuthMessage {
            program_id: *crate::feed_subscription::ID,
            genesis_hash: Pubkey::new_unique(),
            node_id: keypair.pubkey(),
            rewards_token_owner_key: Pubkey::new_unique(),
            rewards_token_mint_key: Pubkey::new_unique(),
            terms_sha256: [6; 32],
            deadline_slot: 12_345,
        };
        let hex = message.to_hex_encoded();
        let signature = OffchainMessage::new(0, &hex)
            .unwrap()
            .sign(&keypair)
            .unwrap();

        let mut envelope = b"\xffsolana offchain".to_vec();
        // Header version.
        envelope.push(0);
        // Format: restricted ASCII.
        envelope.push(0);
        envelope.extend_from_slice(
            &ConfigureFeedPublisherRewardsAuthMessage::OFFCHAIN_MESSAGE_LENGTH.to_le_bytes(),
        );
        envelope.extend_from_slice(&hex);
        assert!(signature.verify(keypair.pubkey().as_ref(), &envelope));
        assert!(message.has_valid_signature(&signature));

        // A signature over other terms does not configure these.
        let other_terms = ConfigureFeedPublisherRewardsAuthMessage {
            terms_sha256: [7; 32],
            ..message
        };
        assert!(!other_terms.has_valid_signature(&signature));
    }
}
