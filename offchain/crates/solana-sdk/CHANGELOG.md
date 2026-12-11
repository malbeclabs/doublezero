# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

- `feed_subscription`: `FeedPublisherRewards` exposes `last_accepted_deadline_slot`, the deadline of the offchain signature the program accepted last for the validator
- `feed_subscription`: `ConfigureFeedPublisherRewardsAuthMessage` holds the terms hash before the deadline slot, and its domain tag is `v3`. `to_signed_hex` is the one hex to sign: the `ConfigureFeedPublisherRewardsAuthMessageV2` hex while the hash is zero, the `v3` hex otherwise. `ConfigureFeedPublisherRewards` carries `terms_sha256` last, and sends no hash when it is zero. `FeedSubscriptionInstructionData::try_from_instruction_data` decodes a whole instruction's data and replaces `BorshDeserialize`, because only the data length tells a missing hash apart. `ProgramConfig` reads the terms hashes and the terms hold bit, and `FeedPublisherRewards` reads the accepted slot at byte 120 and the accepted terms hash at byte 144. `ConfigureFeedPublisherRewardsAuthMessage::has_valid_signature` checks a signature as the program does
- `feed_subscription`: `ConfigureFeedPublisherRewardsAuthMessage` holds the cluster's genesis hash, and its domain tag is `v2`. A signature for a message without the genesis hash no longer verifies (malbeclabs/infra#4119)
- remove the `shred_subscription` module, because the shred-subscription program is closed on Solana mainnet-beta and devnet. `environment_usdc_token_mint_key` returns the same USDC mints as before.
- `feed_subscription`: add the `ConfigureFeedPublisherRewards` instruction with its `ValidatorOffchainAuthorization` and account list, the `ConfigureFeedPublisherRewardsAuthMessage` a validator identity signs offchain, the `FeedPublishersRewardToken` enabled flag, and the `FeedPublisherRewards` and `FeedPublishersRewardToken` PDA helpers (malbeclabs/infra#3109)
- `feed_subscription`: add the `ClaimFeedValidatorClientRewards` instruction with its account list, the `FeedDistribution` feed key and month, the `ProgramConfig` oracle key, and the `find_claim_holding_address` and `find_feed_distribution_journal_address` PDA helpers (malbeclabs/infra#3206)
- add the `feed_subscription` module, a copy of the feed subscription program's `ProgramConfig` flags, `ValidatorClientRewards` account, PDA helpers and `ConfigureValidatorClientRewardsProportion` instruction with its account list, for offchain consumers (malbeclabs/infra#2805)
- add `parse_metro_history_price_at_epoch` and `parse_device_history_premium_at_epoch` for reading a `MetroHistory`/`DeviceHistory` ring entry at a specific epoch, mirroring the onchain `RingBuffer::find` (backwards walk from `current_index` bounded by `total_count`, so `epoch == 0` cannot match a zero-initialized slot), plus `seat_usdc_price_dollars` mirroring `DeviceSubscription::usdc_price_dollars`. `parse_metro_history` / `parse_device_history` keep returning the newest entry (#405)
- migrate to Solana 3.0: workspace `solana-*` crates and `solana-sdk` move to the 3.0 line, `solana-program-test` to 3.0.12, and the doublezero SDK git-deps repin from `client/v0.27.1` to the malbeclabs/doublezero#3830 merge revision (malbeclabs/infra#1853)
- remove `build_memo_instruction` (moved to `Wallet::build_memo_instruction` in `solana-client-tools`, alongside the memo compute-unit helpers)
- add `find_claim_holding_address` PDA helper and `CLAIM_HOLDING_SEED_PREFIX` constant for `ValidatorClientRewards` claim holding accounts
- add `ValidatorClientRewards` as a `Pod` mirror of the onchain struct, with a `checked_short_description` accessor and a compile-time assertion pinning the account at 184 bytes
- add `parse_program_config_shred_oracle_key` helper for reading `ProgramConfig.shred_oracle_key`
- add `InitializeClaimHolding` and `ClaimValidatorClientRewards` instruction variants and the `ClaimHoldingId` Borsh struct (rename mirrors on-chain `shred-subscription/v0.6.6`: discriminator string `dz::ix::initialize_claim_holding_account` → `dz::ix::initialize_claim_holding`)
- add `InitializeClaimHoldingAccounts` builder for the `InitializeClaimHolding` instruction
- add `ClaimValidatorClientRewardsAccounts` builder for the `ClaimValidatorClientRewards` instruction (6 fixed + N holding accounts)
- add shred-subscription publisher-rewards SDK surface for offchain consumers:
  - `ValidatorPublisherRewards` and `ShredRewardToken` `Pod` types with `PrecomputedDiscriminator` impls, plus `state::find_validator_publisher_rewards_address` and `state::find_shred_reward_token_address` PDA helpers.
  - `instruction::ShredSubscriptionInstructionData::{InitializeValidatorPublisherRewards, ConfigureValidatorPublisherRewards}` variants with discriminators and Borsh round-trip.
  - `instruction::account::{InitializeValidatorPublisherRewardsAccounts, ConfigureValidatorPublisherRewardsAccounts}` account-list builders.
  - `instruction::ValidatorOffchainAuthorization` envelope carrying an ed25519 signature + deadline-slot for the offchain auth path.
  - new `types::ConfigureValidatorPublisherRewardsAuthMessage` mirroring the on-chain canonical bytes (sha256 over `DOMAIN_TAG || bytemuck::bytes_of(self)`, hex-encoded for `solana sign-offchain-message`).
- add `bytemuck` and `hex` dependencies (and `solana-offchain-message` dev-dependency) for shred-subscription publisher-rewards sign/verify round-trip tests
- add `RequestProratedInstantSeatWithdrawal` instruction variant and accounts builder
- add `find_shred_distribution_address` PDA helper and `parse_client_seat_last_usdc_price_dollars` parser for prorated withdrawal integration
- add `is_prorated_service_enabled` helper and `ProgramConfig` flag/offset constants for raw-byte parsing
- add `RequestInstantSeatWithdrawal` instruction builder and `withdraw_seat_request` PDA helper
- add reservation module: PDA helpers, instruction builders, and account parsers for the seat reservation program
- add more revenue-distribution fetch methods ([#243](https://github.com/doublezerofoundation/doublezero-offchain/pull/243))
- add `build_memo_instruction` ([#232](https://github.com/doublezerofoundation/doublezero-offchain/pull/232))
- add fetch submodule ([#231](https://github.com/doublezerofoundation/doublezero-offchain/pull/231))
- re-export Passport and Revenue Distribution program interfaces ([#225](https://github.com/doublezerofoundation/doublezero-offchain/pull/225))