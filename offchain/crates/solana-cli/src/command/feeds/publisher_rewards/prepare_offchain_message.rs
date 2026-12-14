use std::{io::Write, time::Duration};

use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum};
use doublezero_cli_core::CliContext;
use doublezero_solana_client_tools::{
    account::zero_copy::ZeroCopyAccountOwnedData, rpc::SolanaConnectionOptions,
};
use doublezero_solana_sdk::feed_subscription::{
    ID,
    state::{FeedPublisherRewards, find_feed_publisher_rewards_address},
    types::ConfigureFeedPublisherRewardsAuthMessage,
};
use solana_sdk::{account::Account, pubkey::Pubkey};

use super::rewards_mint_arg::RewardsMintArg;

/*
   doublezero-solana feeds publisher-rewards prepare-offchain-message \
       --node-id <PUBKEY> --rewards-token-owner <WALLET> --accept-terms <SHA256> \
       [--rewards-token-mint <MINT|2z|usdc|wsol>] \
       [--deadline-slot <ABS> | --valid-for <DURATION>] [--json]
*/

const DEFAULT_VALID_FOR: Duration = Duration::from_secs(60 * 60);

// Cluster-independent on purpose, so the deadline a `--valid-for` gives is reproducible.
const NOMINAL_SLOT_DURATION: Duration = Duration::from_millis(350);

#[derive(Debug, Args)]
pub struct PrepareOffchainMessageCommand {
    /// Validator identity that signs the message.
    #[arg(long)]
    node_id: Pubkey,

    /// Mint to be paid in: a base58 pubkey or one of `2z`, `usdc`, `wsol`.
    #[arg(long, default_value = "2z")]
    rewards_token_mint: RewardsMintArg,

    /// Wallet whose associated token account is paid.
    #[arg(long = "rewards-token-owner", value_name = "REWARDS_TOKEN_OWNER")]
    rewards_token_owner_key: Pubkey,

    /// Last slot at which the program accepts the signature.
    #[arg(long, conflicts_with = "valid_for")]
    deadline_slot: Option<u64>,

    /// How long the signature stays valid, such as `1h` or `30m`, converted at a nominal 350 ms
    /// per slot. Defaults to `1h`.
    #[arg(long, value_parser = humantime::parse_duration)]
    valid_for: Option<Duration>,

    /// Accept the DoubleZero Terms of Use that the command prints, by passing their SHA-256 as
    /// it prints it. Refused when it is not the hash of the terms in effect. Not needed while the
    /// feed subscription program sets no terms.
    #[arg(long, value_name = "SHA256", value_parser = super::parse_terms_sha256)]
    accept_terms: Option<[u8; 32]>,

    /// Print JSON instead of the summary. The terms print to stderr.
    #[arg(long)]
    json: bool,

    #[command(flatten)]
    connection_options: SolanaConnectionOptions,
}

impl PrepareOffchainMessageCommand {
    pub async fn execute(self, ctx: &CliContext, out: &mut impl Write) -> Result<()> {
        ensure!(
            self.node_id != Pubkey::default(),
            "--node-id must not be the default pubkey"
        );
        ensure!(
            self.rewards_token_owner_key != Pubkey::default(),
            "--rewards-token-owner must not be the default pubkey"
        );

        let connection = crate::command::solana_connection(ctx, &self.connection_options);
        // With terms, the message holds the hash in effect, so the program refuses it once the
        // terms change. Without terms, it is the message from before the terms hash.
        let terms_sha256 = super::try_fetch_program_config(&connection)
            .await?
            .terms_sha256;
        // On stderr with `--json`, so the JSON stays parseable.
        if self.json {
            super::try_accept_terms(
                &mut std::io::stderr(),
                &terms_sha256,
                self.accept_terms.as_ref(),
            )?;
        } else {
            super::try_accept_terms(out, &terms_sha256, self.accept_terms.as_ref())?;
        }

        let rewards_token_mint_key = self.rewards_token_mint.try_resolve(&connection).await?;
        super::try_check_feed_publishers_reward_token(&connection, &rewards_token_mint_key).await?;

        let genesis_hash = connection
            .get_genesis_hash()
            .await
            .context("reading the genesis hash")?;
        let cluster = connection
            .try_network_environment()
            .await
            .context("reading the cluster")?
            .to_possible_value()
            .expect("every cluster has a name");
        let current_slot = connection
            .get_slot()
            .await
            .context("reading the current slot")?;

        let feed_publisher_rewards_key = find_feed_publisher_rewards_address(&self.node_id).0;
        let feed_publisher_rewards_account = connection
            .get_account_with_commitment(&feed_publisher_rewards_key, connection.commitment())
            .await
            .with_context(|| {
                format!("reading the feed publisher rewards at {feed_publisher_rewards_key}")
            })?
            .value;
        let last_accepted_deadline_slot = try_last_accepted_deadline_slot(
            &feed_publisher_rewards_key,
            feed_publisher_rewards_account,
        )?;

        let deadline_slot = try_deadline_slot(
            current_slot,
            last_accepted_deadline_slot,
            self.deadline_slot,
            self.valid_for,
        )?;

        let hex = ConfigureFeedPublisherRewardsAuthMessage {
            program_id: *ID,
            genesis_hash: Pubkey::from(genesis_hash.to_bytes()),
            node_id: self.node_id,
            rewards_token_owner_key: self.rewards_token_owner_key,
            rewards_token_mint_key,
            terms_sha256,
            deadline_slot,
        }
        .to_signed_hex();
        let hex = std::str::from_utf8(&hex).expect("hex is ASCII");

        if self.json {
            let mut report = serde_json::json!({
                "hex": hex,
                "deadline_slot": deadline_slot,
                "cluster": cluster.get_name(),
                "genesis_hash": genesis_hash.to_string(),
            });
            if let (Some(report), serde_json::Value::Object(terms)) =
                (report.as_object_mut(), super::terms_json(&terms_sha256))
            {
                report.extend(terms);
            }
            writeln!(out, "{report}")?;
        } else {
            writeln!(out, "Hex message:    {hex}")?;
            writeln!(out, "Deadline slot:  {deadline_slot}")?;
            writeln!(
                out,
                "Cluster:        {} ({genesis_hash})",
                cluster.get_name()
            )?;
            writeln!(out)?;
            writeln!(out, "Sign with:")?;
            writeln!(
                out,
                "  solana sign-offchain-message {hex} --keypair <validator-identity>"
            )?;
            writeln!(out)?;
            writeln!(out, "Then submit:")?;
            writeln!(
                out,
                "  doublezero-solana feeds publisher-rewards configure \\
    --node-id {} --rewards-token-mint {rewards_token_mint_key} --rewards-token-owner {} \\
    --deadline-slot {deadline_slot} --signature <BASE58>{}",
                self.node_id,
                self.rewards_token_owner_key,
                super::accept_terms_arg(&terms_sha256)
            )?;
        }

        Ok(())
    }
}

fn try_last_accepted_deadline_slot(
    feed_publisher_rewards_key: &Pubkey,
    feed_publisher_rewards_account: Option<Account>,
) -> Result<u64> {
    feed_publisher_rewards_account
        // Anyone can send SOL to the address before the program creates the account there.
        .filter(|account| account.owner == *ID)
        .map(|account| {
            ZeroCopyAccountOwnedData::<FeedPublisherRewards>::from_account(&account)
                .map(|feed_publisher_rewards| feed_publisher_rewards.last_accepted_deadline_slot)
                .with_context(|| {
                    format!(
                        "the feed publisher rewards at {feed_publisher_rewards_key} is malformed"
                    )
                })
        })
        .transpose()
        .map(Option::unwrap_or_default)
}

/// The deadline slot to sign, refused when the program would refuse it: already passed, more
/// than `MAX_DEADLINE_SLOTS_AHEAD` past the current slot, or not above the deadline of the
/// signature the program accepted last for this validator.
fn try_deadline_slot(
    current_slot: u64,
    last_accepted_deadline_slot: u64,
    deadline_slot: Option<u64>,
    valid_for: Option<Duration>,
) -> Result<u64> {
    let deadline_slot = deadline_slot.unwrap_or_else(|| {
        let valid_for = valid_for.unwrap_or(DEFAULT_VALID_FOR);
        let slots = u64::try_from(valid_for.as_millis() / NOMINAL_SLOT_DURATION.as_millis())
            .unwrap_or(u64::MAX);
        current_slot.saturating_add(slots)
    });
    let accepted_deadline_slots = current_slot
        ..=current_slot
            .saturating_add(ConfigureFeedPublisherRewardsAuthMessage::MAX_DEADLINE_SLOTS_AHEAD);
    ensure!(
        accepted_deadline_slots.contains(&deadline_slot),
        "deadline slot {deadline_slot} is outside {}..={}, the range the feed program accepts at \
         the current slot {current_slot}",
        accepted_deadline_slots.start(),
        accepted_deadline_slots.end()
    );
    ensure!(
        deadline_slot > last_accepted_deadline_slot,
        "deadline slot {deadline_slot} is not above {last_accepted_deadline_slot}, the deadline \
         of the signature the feed program accepted last for this validator. Pass a \
         `--deadline-slot` above {last_accepted_deadline_slot}"
    );
    Ok(deadline_slot)
}

#[cfg(test)]
mod tests {
    use doublezero_solana_sdk::{DISCRIMINATOR_LEN, PrecomputedDiscriminator};

    use super::*;

    #[test]
    fn test_deadline_slot_defaults_to_an_hour_of_nominal_slots() {
        // 3,600,000 ms / 350 ms = 10,285 slots, truncated.
        assert_eq!(try_deadline_slot(100, 0, None, None).unwrap(), 100 + 10_285);
        // 1,800,000 ms / 350 ms = 5,142 slots, truncated.
        assert_eq!(
            try_deadline_slot(100, 0, None, Some(Duration::from_secs(30 * 60))).unwrap(),
            100 + 5_142
        );
        assert_eq!(try_deadline_slot(100, 0, Some(500), None).unwrap(), 500);
    }

    #[test]
    fn test_deadline_slot_refuses_what_the_program_refuses() {
        assert_eq!(
            try_deadline_slot(1_000, 0, Some(1_000), None).unwrap(),
            1_000
        );
        assert_eq!(
            try_deadline_slot(1_000, 0, Some(1_000 + 216_000), None).unwrap(),
            217_000
        );

        for (deadline_slot, valid_for, refused_deadline_slot) in [
            (Some(999), None, 999),
            (Some(217_001), None, 217_001),
            // A day of nominal slots is 246,857, past the program's 216,000.
            (
                None,
                Some(Duration::from_secs(24 * 60 * 60)),
                1_000 + 246_857,
            ),
        ] {
            assert_eq!(
                try_deadline_slot(1_000, 0, deadline_slot, valid_for)
                    .unwrap_err()
                    .to_string(),
                format!(
                    "deadline slot {refused_deadline_slot} is outside 1000..=217000, the range \
                     the feed program accepts at the current slot 1000"
                )
            );
        }
    }

    #[test]
    fn test_deadline_slot_refuses_what_a_later_signature_superseded() {
        // A signature with deadline 103,000 landed, so the one-hour default at slot 90,000 gives
        // 100,285, which the program refuses.
        assert_eq!(
            try_deadline_slot(90_000, 103_000, None, None)
                .unwrap_err()
                .to_string(),
            "deadline slot 100285 is not above 103000, the deadline of the signature the feed \
             program accepted last for this validator. Pass a `--deadline-slot` above 103000"
        );
        assert_eq!(
            try_deadline_slot(90_000, 103_000, Some(103_000), None)
                .unwrap_err()
                .to_string(),
            "deadline slot 103000 is not above 103000, the deadline of the signature the feed \
             program accepted last for this validator. Pass a `--deadline-slot` above 103000"
        );
        assert_eq!(
            try_deadline_slot(90_000, 103_000, Some(103_001), None).unwrap(),
            103_001
        );
    }

    #[test]
    fn test_last_accepted_deadline_slot_skips_an_account_the_program_does_not_own() {
        let feed_publisher_rewards_key = Pubkey::new_unique();

        assert_eq!(
            try_last_accepted_deadline_slot(&feed_publisher_rewards_key, None).unwrap(),
            0
        );

        // Someone sent 0.001 SOL to the address before the program created the account.
        let funded_account = Account {
            lamports: 1_000_000,
            owner: solana_sdk_ids::system_program::ID,
            ..Default::default()
        };
        assert_eq!(
            try_last_accepted_deadline_slot(&feed_publisher_rewards_key, Some(funded_account))
                .unwrap(),
            0
        );

        let mut data = FeedPublisherRewards::discriminator_slice().to_vec();
        // The program's 176-byte account, with the last accepted deadline slot at byte 112.
        data.resize(DISCRIMINATOR_LEN + 176, 0);
        data[DISCRIMINATOR_LEN + 112..][..8].copy_from_slice(&103_000_u64.to_le_bytes());
        let feed_publisher_rewards_account = Account {
            data,
            owner: *ID,
            ..Default::default()
        };
        assert_eq!(
            try_last_accepted_deadline_slot(
                &feed_publisher_rewards_key,
                Some(feed_publisher_rewards_account)
            )
            .unwrap(),
            103_000
        );
    }
}
