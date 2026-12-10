use bytemuck::{Pod, Zeroable};
use solana_sdk::{pubkey::Pubkey, signature::Signature};
use svm_hash::sha2::{Hash, hashv};

/// Canonical authorization message for `ConfigureFeedPublisherRewards`, byte for byte the
/// program's. The validator identity signs `to_signed_hex()` with `solana sign-offchain-message`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct ConfigureFeedPublisherRewardsAuthMessage {
    pub program_id: Pubkey,
    pub genesis_hash: Pubkey,
    pub node_id: Pubkey,
    pub rewards_token_owner_key: Pubkey,
    pub rewards_token_mint_key: Pubkey,
    /// The sha256 of the DoubleZero Terms of Use text the validator accepts: the program's `terms_sha256`,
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

    // Lower-case hex of `hash()`, the `v3` message. Private, because the program refuses it while
    // it has no terms. `to_signed_hex` picks the message the program reads.
    fn v3_hex_encoded(&self) -> [u8; Self::OFFCHAIN_MESSAGE_LENGTH as usize] {
        hex_encoded(self.hash())
    }

    /// The same message without the terms hash, under the `v2` tag.
    pub fn to_v2(&self) -> ConfigureFeedPublisherRewardsAuthMessageV2 {
        ConfigureFeedPublisherRewardsAuthMessageV2 {
            program_id: self.program_id,
            genesis_hash: self.genesis_hash,
            node_id: self.node_id,
            rewards_token_owner_key: self.rewards_token_owner_key,
            rewards_token_mint_key: self.rewards_token_mint_key,
            deadline_slot: self.deadline_slot,
        }
    }

    /// The exact string the validator passes to `solana sign-offchain-message`. While the program
    /// has no terms it reads the `v2` message, as it did before the terms hash existed. Once it
    /// has terms it reads only the `v3` message.
    pub fn to_signed_hex(&self) -> [u8; Self::OFFCHAIN_MESSAGE_LENGTH as usize] {
        if self.terms_sha256 == [0; 32] {
            self.to_v2().v2_hex_encoded()
        } else {
            self.v3_hex_encoded()
        }
    }

    /// Whether `signature` is the `node_id` signature over `to_signed_hex()` that
    /// `solana sign-offchain-message` makes, as the program checks it. Any field that differs from
    /// the signed one, such as a terms hash that changed since signing, fails the check.
    pub fn has_valid_signature(&self, signature: &Signature) -> bool {
        let mut envelope = b"\xffsolana offchain".to_vec();
        // Header version 0, then format 0: restricted ASCII.
        envelope.extend_from_slice(&[0, 0]);
        envelope.extend_from_slice(&Self::OFFCHAIN_MESSAGE_LENGTH.to_le_bytes());
        envelope.extend_from_slice(&self.to_signed_hex());
        signature.verify(self.node_id.as_ref(), &envelope)
    }
}

/// The message from before the terms hash. The program still reads it while it has no terms.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct ConfigureFeedPublisherRewardsAuthMessageV2 {
    pub program_id: Pubkey,
    pub genesis_hash: Pubkey,
    pub node_id: Pubkey,
    pub rewards_token_owner_key: Pubkey,
    pub rewards_token_mint_key: Pubkey,
    pub deadline_slot: u64,
}

impl ConfigureFeedPublisherRewardsAuthMessageV2 {
    pub const DOMAIN_TAG: &'static [u8] = b"dz::configure_feed_publisher_rewards::v2";

    pub fn hash(&self) -> Hash {
        hashv(&[Self::DOMAIN_TAG, bytemuck::bytes_of(self)])
    }

    // Lower-case hex of `hash()`. Callers sign through `to_signed_hex`.
    fn v2_hex_encoded(
        &self,
    ) -> [u8; ConfigureFeedPublisherRewardsAuthMessage::OFFCHAIN_MESSAGE_LENGTH as usize] {
        hex_encoded(self.hash())
    }
}

fn hex_encoded(
    hash: Hash,
) -> [u8; ConfigureFeedPublisherRewardsAuthMessage::OFFCHAIN_MESSAGE_LENGTH as usize] {
    let mut buf = [0; ConfigureFeedPublisherRewardsAuthMessage::OFFCHAIN_MESSAGE_LENGTH as usize];
    hex::encode_to_slice(hash.to_bytes(), &mut buf).expect("hash is 32 bytes, buffer is 64 bytes");
    buf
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
            &message.v3_hex_encoded(),
            b"966a4cb31b6d05bf02ac0cc1f5933eebbead0a30fc6f04b463041928f7bfd769"
        );
    }

    #[test]
    fn test_v2_hex_matches_main_for_fixed_inputs() {
        let message = ConfigureFeedPublisherRewardsAuthMessageV2 {
            program_id: Pubkey::new_from_array([1; 32]),
            genesis_hash: Pubkey::new_from_array([5; 32]),
            node_id: Pubkey::new_from_array([2; 32]),
            rewards_token_owner_key: Pubkey::new_from_array([3; 32]),
            rewards_token_mint_key: Pubkey::new_from_array([4; 32]),
            deadline_slot: 0xdead_beef,
        };

        // What the `v2` message returned before the terms hash existed.
        assert_eq!(
            &message.v2_hex_encoded(),
            b"aa053dd621d18efdeab89ff90ccbab472d8af3314f00ce36a93865ea2950b704"
        );
    }

    #[test]
    fn test_signed_hex_is_v2_without_terms_and_v3_with_terms() {
        let message = ConfigureFeedPublisherRewardsAuthMessage {
            program_id: Pubkey::new_from_array([1; 32]),
            genesis_hash: Pubkey::new_from_array([5; 32]),
            node_id: Pubkey::new_from_array([2; 32]),
            rewards_token_owner_key: Pubkey::new_from_array([3; 32]),
            rewards_token_mint_key: Pubkey::new_from_array([4; 32]),
            terms_sha256: [0; 32],
            deadline_slot: 0xdead_beef,
        };
        assert_eq!(
            &message.to_signed_hex(),
            b"aa053dd621d18efdeab89ff90ccbab472d8af3314f00ce36a93865ea2950b704"
        );

        let message = ConfigureFeedPublisherRewardsAuthMessage {
            terms_sha256: [6; 32],
            ..message
        };
        assert_eq!(
            &message.to_signed_hex(),
            b"966a4cb31b6d05bf02ac0cc1f5933eebbead0a30fc6f04b463041928f7bfd769"
        );
    }

    #[test]
    fn test_signature_without_terms_verifies_over_the_v2_hex() {
        let keypair = Keypair::new();
        let message = ConfigureFeedPublisherRewardsAuthMessage {
            program_id: *crate::feed_subscription::ID,
            genesis_hash: Pubkey::new_unique(),
            node_id: keypair.pubkey(),
            rewards_token_owner_key: Pubkey::new_unique(),
            rewards_token_mint_key: Pubkey::new_unique(),
            terms_sha256: [0; 32],
            deadline_slot: 12_345,
        };
        let sign = |hex: &[u8]| {
            OffchainMessage::new(0, hex)
                .unwrap()
                .sign(&keypair)
                .unwrap()
        };

        assert!(message.has_valid_signature(&sign(&message.to_signed_hex())));
        // The program reads no `v3` message while it has no terms.
        assert!(!message.has_valid_signature(&sign(&message.v3_hex_encoded())));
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
        let hex = message.to_signed_hex();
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
