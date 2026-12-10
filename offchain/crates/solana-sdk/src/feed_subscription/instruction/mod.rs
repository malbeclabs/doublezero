pub mod account;

use std::io;

use borsh::{BorshDeserialize, BorshSerialize};
use doublezero_program_tools::{DISCRIMINATOR_LEN, Discriminator};
use solana_sdk::pubkey::Pubkey;

/// An authorization the validator identity signs with `solana sign-offchain-message`: the ed25519
/// signature and the last slot at which the program accepts it.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct ValidatorOffchainAuthorization {
    pub deadline_slot: u64,
    pub signature: [u8; 64],
}

/// The feed subscription instructions this SDK builds. The onchain program has more. Add a
/// variant here, with its discriminator, when a command needs one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedSubscriptionInstructionData {
    /// Manager only (pause-gated). Sets a validator client's share, in basis points, up to 3,500.
    ConfigureValidatorClientRewardsProportion(u16),
    /// Manager only (pause-gated). Moves a team's 2Z claim holding for one month to a token account
    /// the manager picks, and closes the holding to the oracle.
    ClaimFeedValidatorClientRewards,
    /// Validator identity or its offchain signature (pause-gated). Creates the publisher's
    /// `FeedPublisherRewards` when missing and sets its rewards owner and mint.
    ConfigureFeedPublisherRewards {
        rewards_token_owner_key: Pubkey,
        /// `None` when the validator identity signs the transaction.
        offchain_authorization: Option<ValidatorOffchainAuthorization>,
        /// The program's `terms_sha256`, all zero while it has none. The program records it as
        /// accepted. All zero sends no hash at all, the data from before the terms hash, which the
        /// program reads as no terms.
        terms_sha256: [u8; 32],
    },
}

impl FeedSubscriptionInstructionData {
    pub const CONFIGURE_VALIDATOR_CLIENT_REWARDS_PROPORTION: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::configure_validator_client_rewards_proportion");
    pub const CLAIM_FEED_VALIDATOR_CLIENT_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::claim_feed_validator_client_rewards");
    pub const CONFIGURE_FEED_PUBLISHER_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::configure_feed_publisher_rewards");
    pub const ROUTE_PUBLISHER_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::route_publisher_rewards");
    pub const DISTRIBUTE_SOLANA_PUBLISHER_REWARDS: Discriminator<DISCRIMINATOR_LEN> =
        Discriminator::new_sha2(b"dz::ix::distribute_solana_publisher_rewards");
}

impl BorshSerialize for FeedSubscriptionInstructionData {
    fn serialize<W: io::Write>(&self, writer: &mut W) -> io::Result<()> {
        match self {
            Self::ConfigureValidatorClientRewardsProportion(proportion_bps) => {
                Self::CONFIGURE_VALIDATOR_CLIENT_REWARDS_PROPORTION.serialize(writer)?;
                proportion_bps.serialize(writer)
            }
            Self::ClaimFeedValidatorClientRewards => {
                Self::CLAIM_FEED_VALIDATOR_CLIENT_REWARDS.serialize(writer)
            }
            Self::ConfigureFeedPublisherRewards {
                rewards_token_owner_key,
                offchain_authorization,
                terms_sha256,
            } => {
                Self::CONFIGURE_FEED_PUBLISHER_REWARDS.serialize(writer)?;
                rewards_token_owner_key.serialize(writer)?;
                offchain_authorization.serialize(writer)?;
                if terms_sha256 == &[0; 32] {
                    return Ok(());
                }
                terms_sha256.serialize(writer)
            }
        }
    }
}

impl FeedSubscriptionInstructionData {
    /// Decodes a whole instruction's data, as the program does. Not a `BorshDeserialize`, because
    /// `ConfigureFeedPublisherRewards` ends in a terms hash of 0 or 32 bytes that only the length
    /// of the whole data tells apart.
    pub fn try_from_instruction_data(data: &[u8]) -> io::Result<Self> {
        let mut data = data;
        let instruction = match Discriminator::deserialize(&mut data)? {
            Self::CONFIGURE_VALIDATOR_CLIENT_REWARDS_PROPORTION => {
                Self::ConfigureValidatorClientRewardsProportion(u16::deserialize(&mut data)?)
            }
            Self::CLAIM_FEED_VALIDATOR_CLIENT_REWARDS => Self::ClaimFeedValidatorClientRewards,
            Self::CONFIGURE_FEED_PUBLISHER_REWARDS => {
                let rewards_token_owner_key = Pubkey::deserialize(&mut data)?;
                let offchain_authorization =
                    Option::<ValidatorOffchainAuthorization>::deserialize(&mut data)?;
                // Data that ends before the hash names no terms.
                let terms_sha256 = match std::mem::take(&mut data) {
                    [] => [0; 32],
                    terms_bytes => terms_bytes.try_into().map_err(|_| {
                        io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!(
                                "the terms hash must be 0 or 32 bytes, got {}",
                                terms_bytes.len()
                            ),
                        )
                    })?,
                };
                Self::ConfigureFeedPublisherRewards {
                    rewards_token_owner_key,
                    offchain_authorization,
                    terms_sha256,
                }
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid discriminator",
                ));
            }
        };
        if !data.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} bytes follow the instruction data", data.len()),
            ));
        }
        Ok(instruction)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_configure_validator_client_rewards_proportion_frozen_bytes() {
        let ix = FeedSubscriptionInstructionData::ConfigureValidatorClientRewardsProportion(3_500);
        let bytes = borsh::to_vec(&ix).unwrap();

        // The discriminator is the one in the onchain IDL, then the share as a little-endian u16.
        assert_eq!(bytes, vec![230, 201, 59, 64, 173, 186, 113, 43, 0xAC, 0x0D]);
        assert_eq!(
            FeedSubscriptionInstructionData::try_from_instruction_data(&bytes).unwrap(),
            ix
        );
    }

    #[test]
    fn test_claim_feed_validator_client_rewards_frozen_bytes() {
        let ix = FeedSubscriptionInstructionData::ClaimFeedValidatorClientRewards;
        let bytes = borsh::to_vec(&ix).unwrap();

        // The discriminator in the onchain IDL, and no arguments.
        assert_eq!(bytes, vec![149, 214, 202, 33, 104, 18, 90, 151]);
        assert_eq!(
            FeedSubscriptionInstructionData::try_from_instruction_data(&bytes).unwrap(),
            ix
        );
    }

    #[test]
    fn test_configure_feed_publisher_rewards_frozen_bytes() {
        // The discriminator in the onchain IDL, then the owner.
        let mut direct_bytes = vec![79, 127, 26, 89, 7, 225, 23, 101];
        direct_bytes.extend_from_slice(&[3; 32]);
        let mut offchain_bytes = direct_bytes.clone();
        // No authorization.
        direct_bytes.push(0);
        // Some authorization, then its deadline slot as a little-endian u64 and its signature.
        offchain_bytes.push(1);
        offchain_bytes.extend_from_slice(&[0xEF, 0xBE, 0xAD, 0xDE, 0, 0, 0, 0]);
        offchain_bytes.extend_from_slice(&[7; 64]);
        // Without terms, the bytes stop here, as they did before the terms hash existed.
        let mut direct_terms_bytes = direct_bytes.clone();
        let mut offchain_terms_bytes = offchain_bytes.clone();
        // With terms, the hash comes last on both paths.
        direct_terms_bytes.extend_from_slice(&[9; 32]);
        offchain_terms_bytes.extend_from_slice(&[9; 32]);

        let offchain_authorization = Some(ValidatorOffchainAuthorization {
            deadline_slot: 0xdead_beef,
            signature: [7; 64],
        });
        // The program serializes these instructions to the same bytes.
        for (offchain_authorization, terms_sha256, expected_bytes) in [
            (None, [0; 32], direct_bytes),
            (offchain_authorization.clone(), [0; 32], offchain_bytes),
            (None, [9; 32], direct_terms_bytes),
            (offchain_authorization, [9; 32], offchain_terms_bytes),
        ] {
            let ix = FeedSubscriptionInstructionData::ConfigureFeedPublisherRewards {
                rewards_token_owner_key: Pubkey::new_from_array([3; 32]),
                offchain_authorization,
                terms_sha256,
            };
            let bytes = borsh::to_vec(&ix).unwrap();
            assert_eq!(bytes, expected_bytes);
            assert_eq!(
                FeedSubscriptionInstructionData::try_from_instruction_data(&bytes).unwrap(),
                ix
            );
        }
    }

    // The program reads the data of a client from before the terms hash as no terms, and refuses
    // a hash cut short.
    #[test]
    fn test_configure_feed_publisher_rewards_without_terms_hash_reads_no_terms() {
        let mut bytes = vec![79, 127, 26, 89, 7, 225, 23, 101];
        bytes.extend_from_slice(&[3; 32]);
        bytes.push(0);
        assert_eq!(
            FeedSubscriptionInstructionData::try_from_instruction_data(&bytes).unwrap(),
            FeedSubscriptionInstructionData::ConfigureFeedPublisherRewards {
                rewards_token_owner_key: Pubkey::new_from_array([3; 32]),
                offchain_authorization: None,
                terms_sha256: [0; 32],
            }
        );

        bytes.extend_from_slice(&[9; 31]);
        let error = FeedSubscriptionInstructionData::try_from_instruction_data(&bytes).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            error.to_string(),
            "the terms hash must be 0 or 32 bytes, got 31"
        );
    }

    #[test]
    fn test_trailing_bytes_are_refused() {
        // The share, then a byte no field reads.
        let bytes = [230, 201, 59, 64, 173, 186, 113, 43, 0xAC, 0x0D, 0];
        let error = FeedSubscriptionInstructionData::try_from_instruction_data(&bytes).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(error.to_string(), "1 bytes follow the instruction data");
    }

    #[test]
    fn test_unknown_discriminator_is_refused() {
        let error =
            FeedSubscriptionInstructionData::try_from_instruction_data(&[0; 10]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }
}
