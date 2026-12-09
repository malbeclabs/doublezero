mod configure;
mod prepare_offchain_message;
mod rewards_mint_arg;
mod status;

use std::io::Write;

use anyhow::{Context, Result, ensure};
use clap::{Args, Subcommand};
use doublezero_cli_core::CliContext;
use doublezero_solana_client_tools::{
    account::zero_copy::ZeroCopyAccountOwnedData, rpc::SolanaConnection,
};
use doublezero_solana_sdk::{
    DISCRIMINATOR_LEN,
    feed_subscription::state::{
        FeedPublishersRewardToken, ProgramConfig, find_feed_publishers_reward_token_address,
        find_program_config_address,
    },
};
use solana_sdk::{account::Account, pubkey::Pubkey};

#[derive(Debug, Args)]
pub struct PublisherRewardsCommand {
    #[command(subcommand)]
    pub command: PublisherRewardsSubcommand,
}

impl PublisherRewardsCommand {
    pub async fn execute(self, ctx: &CliContext, out: &mut impl Write) -> Result<()> {
        self.command.execute(ctx, out).await
    }
}

#[derive(Debug, Subcommand)]
pub enum PublisherRewardsSubcommand {
    /// Print the hex message the validator identity signs with `solana sign-offchain-message`.
    PrepareOffchainMessage(prepare_offchain_message::PrepareOffchainMessageCommand),
    /// Set the wallet and mint a publisher is paid in, creating its account when missing.
    Configure(configure::ConfigureCommand),
    /// Print where a publisher is paid and what it was paid in recent months.
    Status(status::StatusCommand),
}

impl PublisherRewardsSubcommand {
    pub async fn execute(self, ctx: &CliContext, out: &mut impl Write) -> Result<()> {
        match self {
            Self::PrepareOffchainMessage(command) => command.execute(ctx, out).await,
            Self::Configure(command) => command.execute(ctx, out).await,
            Self::Status(command) => command.execute(ctx, out).await,
        }
    }
}

// Where a validator reads the terms that `configure` accepts.
const TERMS_URL: &str = "https://doublezero.xyz/terms-protocol";

// The versions of the DoubleZero Terms of Use this CLI knows, with the hex sha256 of their text.
// A hash that is not here still works, but the CLI cannot name its version.
const KNOWN_TERMS: &[(&str, &str)] = &[(
    "3.0",
    "e74ec1d6913cee38f097f9bee3c0fc6afe09a763334213101de11581e330e07c",
)];

fn terms_version(terms_sha256: &[u8; 32]) -> Option<&'static str> {
    let terms_hex = hex::encode(terms_sha256);
    KNOWN_TERMS
        .iter()
        .find(|(_, known_hex)| *known_hex == terms_hex)
        .map(|(version, _)| *version)
}

async fn try_fetch_program_config(connection: &SolanaConnection) -> Result<ProgramConfig> {
    let program_config_key = find_program_config_address().0;
    let account = connection
        .get_account_with_commitment(&program_config_key, connection.commitment())
        .await
        .with_context(|| {
            format!("reading the feed subscription program config (PDA {program_config_key})")
        })?
        .value
        .with_context(|| {
            format!("the feed subscription program config (PDA {program_config_key}) is missing")
        })?;
    try_program_config_from_account(&account).with_context(|| {
        format!("the feed subscription program config at {program_config_key} is malformed")
    })
}

/// The program config, with the fields an account from before them lacks read as zero, as the
/// program reads them. So an account without the terms hash has no terms.
fn try_program_config_from_account(account: &Account) -> Result<ProgramConfig> {
    let mut account = account.clone();
    let full_len = DISCRIMINATOR_LEN + size_of::<ProgramConfig>();
    if account.data.len() < full_len {
        account.data.resize(full_len, 0);
    }
    ZeroCopyAccountOwnedData::<ProgramConfig>::from_account(&account)
        .map(|program_config| *program_config)
        .context("the discriminator or the layout does not match")
}

/// Print the terms that a configure with `terms_sha256` accepts, then refuse without
/// `--accept-terms`. All zero means the program has no terms, so there is nothing to accept.
fn try_accept_terms(
    out: &mut impl Write,
    terms_sha256: &[u8; 32],
    accept_terms: bool,
) -> Result<()> {
    if terms_sha256 == &[0; 32] {
        writeln!(
            out,
            "Terms: the feed subscription program sets no terms, so this accepts none."
        )?;
        writeln!(out)?;
        return Ok(());
    }

    let version = terms_version(terms_sha256);
    writeln!(out, "DoubleZero Terms of Use")?;
    writeln!(
        out,
        "  Version:  {}",
        version.unwrap_or("unknown to this CLI, read the link")
    )?;
    writeln!(out, "  Link:     {TERMS_URL}")?;
    writeln!(out, "  SHA-256:  {}", hex::encode(terms_sha256))?;
    writeln!(out)?;
    writeln!(
        out,
        "With --accept-terms, the validator identity accepts these terms."
    )?;
    writeln!(out)?;

    ensure!(
        accept_terms,
        "configuring publisher rewards accepts the DoubleZero Terms of Use{} at {TERMS_URL}. Read \
         them, then pass --accept-terms",
        version.map_or_else(String::new, |version| format!(" version {version}"))
    );
    Ok(())
}

/// Refuse a mint the feed program has no reward token for, before a transaction or an offline
/// signature is spent on it. A disabled mint passes with a warning, as the program accepts it.
async fn try_check_feed_publishers_reward_token(
    connection: &SolanaConnection,
    rewards_token_mint_key: &Pubkey,
) -> Result<()> {
    let reward_token_key = find_feed_publishers_reward_token_address(rewards_token_mint_key).0;
    let reward_token_account = connection
        .get_account_with_commitment(&reward_token_key, connection.commitment())
        .await
        .with_context(|| {
            format!(
                "reading the feed publishers reward token for mint {rewards_token_mint_key} (PDA {reward_token_key})"
            )
        })?
        .value
        .with_context(|| {
            format!(
                "the feed program does not pay publishers in mint {rewards_token_mint_key}, which has no feed publishers reward token"
            )
        })?;
    let reward_token =
        ZeroCopyAccountOwnedData::<FeedPublishersRewardToken>::from_account(&reward_token_account)
            .with_context(|| {
                format!("the feed publishers reward token at {reward_token_key} is malformed")
            })?;
    // On stderr, so `--json` output stays parseable.
    if !reward_token.is_enabled() {
        eprintln!(
            "warning: mint {rewards_token_mint_key} is disabled, so the feed program pays this publisher in 2Z until it configures an enabled mint"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use doublezero_solana_sdk::PrecomputedDiscriminator;

    use super::*;

    fn terms_3_0() -> [u8; 32] {
        hex::decode(KNOWN_TERMS[0].1).unwrap().try_into().unwrap()
    }

    fn accept_terms_output(terms_sha256: &[u8; 32], accept_terms: bool) -> (String, Result<()>) {
        let mut out = Vec::new();
        let result = try_accept_terms(&mut out, terms_sha256, accept_terms);
        (String::from_utf8(out).unwrap(), result)
    }

    #[test]
    fn test_known_terms_print_their_version() {
        let (out, result) = accept_terms_output(&terms_3_0(), true);
        result.unwrap();
        assert_eq!(
            out,
            "DoubleZero Terms of Use\n  \
             Version:  3.0\n  \
             Link:     https://doublezero.xyz/terms-protocol\n  \
             SHA-256:  e74ec1d6913cee38f097f9bee3c0fc6afe09a763334213101de11581e330e07c\n\n\
             With --accept-terms, the validator identity accepts these terms.\n\n"
        );
    }

    #[test]
    fn test_terms_are_refused_without_the_flag() {
        let (out, result) = accept_terms_output(&terms_3_0(), false);
        // The terms print before the refusal, so the validator sees what to read.
        assert!(out.starts_with("DoubleZero Terms of Use\n  Version:  3.0\n"));
        assert_eq!(
            result.unwrap_err().to_string(),
            "configuring publisher rewards accepts the DoubleZero Terms of Use version 3.0 at \
             https://doublezero.xyz/terms-protocol. Read them, then pass --accept-terms"
        );
    }

    #[test]
    fn test_unknown_terms_print_the_hash_and_continue() {
        let (out, result) = accept_terms_output(&[0xab; 32], true);
        result.unwrap();
        assert!(out.contains("  Version:  unknown to this CLI, read the link\n"));
        assert!(out.contains(&format!("  SHA-256:  {}\n", "ab".repeat(32))));

        let (_, result) = accept_terms_output(&[0xab; 32], false);
        assert_eq!(
            result.unwrap_err().to_string(),
            "configuring publisher rewards accepts the DoubleZero Terms of Use at \
             https://doublezero.xyz/terms-protocol. Read them, then pass --accept-terms"
        );
    }

    #[test]
    fn test_program_config_from_before_the_terms_reads_no_terms() {
        // The 264-byte account from before the terms hash.
        let mut data = ProgramConfig::discriminator_slice().to_vec();
        data.resize(data.len() + 264, 0);
        let account = Account {
            data,
            ..Default::default()
        };

        let program_config = try_program_config_from_account(&account).unwrap();
        assert_eq!(program_config.terms_sha256, [0; 32]);
        assert!(!program_config.is_terms_hold_enabled());
    }

    #[test]
    fn test_no_terms_need_no_flag() {
        let (out, result) = accept_terms_output(&[0; 32], false);
        result.unwrap();
        assert_eq!(
            out,
            "Terms: the feed subscription program sets no terms, so this accepts none.\n\n"
        );
    }
}
