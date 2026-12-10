mod configure;
mod prepare_offchain_message;
mod rewards_mint_arg;
mod status;

use std::io::Write;

use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Subcommand};
use doublezero_cli_core::CliContext;
use doublezero_solana_client_tools::{
    account::zero_copy::ZeroCopyAccountOwnedData, rpc::SolanaConnection,
};
use doublezero_solana_sdk::feed_subscription::state::{
    FeedPublishersRewardToken, ProgramConfig, find_feed_publishers_reward_token_address,
    find_program_config_address,
};
use solana_sdk::pubkey::Pubkey;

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
    let program_config = connection
        .try_fetch_zero_copy_data_with_commitment::<ProgramConfig>(
            &program_config_key,
            connection.commitment(),
        )
        .await
        .with_context(|| {
            format!("reading the feed subscription program config (PDA {program_config_key})")
        })?;
    Ok(*program_config)
}

/// Parses `--accept-terms`: the full hex SHA-256 the command prints, in any case.
fn parse_terms_sha256(s: &str) -> Result<[u8; 32], String> {
    hex::decode(s)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| {
            format!(
                "expected the 64 hex characters of the terms SHA-256 that the command prints \
                 (got '{s}')"
            )
        })
}

/// The `--accept-terms` argument that accepts `terms_sha256`, with a leading space, or nothing
/// while the program sets no terms.
fn accept_terms_arg(terms_sha256: &[u8; 32]) -> String {
    if terms_sha256 == &[0; 32] {
        return String::new();
    }
    format!(" --accept-terms {}", hex::encode(terms_sha256))
}

/// The terms fields of a `--json` report. Each is null while the program sets no terms, and the
/// version is null for a hash this CLI does not know.
fn terms_json(terms_sha256: &[u8; 32]) -> serde_json::Value {
    let has_terms = terms_sha256 != &[0; 32];
    serde_json::json!({
        "terms_sha256": has_terms.then(|| hex::encode(terms_sha256)),
        "terms_version": terms_version(terms_sha256),
        "terms_url": has_terms.then_some(TERMS_URL),
    })
}

/// Print the terms in effect, then refuse unless `accept_terms` is their hash. The validator
/// passes the hash it read, so a rerun after the terms change, or a script that always passes
/// the same value, cannot accept terms the validator did not see. All zero means the program
/// has no terms, so there is nothing to accept.
fn try_accept_terms(
    out: &mut impl Write,
    terms_sha256: &[u8; 32],
    accept_terms: Option<&[u8; 32]>,
) -> Result<()> {
    if terms_sha256 == &[0; 32] {
        writeln!(
            out,
            "Terms: the feed subscription program sets no terms, so this accepts none."
        )?;
        writeln!(out)?;
        ensure!(
            accept_terms.is_none(),
            "the feed subscription program sets no terms, so there are none to accept. Run this \
             again without --accept-terms"
        );
        return Ok(());
    }

    let version = terms_version(terms_sha256);
    let terms_hex = hex::encode(terms_sha256);
    writeln!(out, "DoubleZero Terms of Use")?;
    writeln!(
        out,
        "  Version:  {}",
        version.unwrap_or("unknown to this CLI, read the link")
    )?;
    writeln!(out, "  Link:     {TERMS_URL}")?;
    writeln!(out, "  SHA-256:  {terms_hex}")?;
    writeln!(out)?;
    writeln!(
        out,
        "To accept these terms for the validator identity, pass --accept-terms {terms_hex}"
    )?;
    writeln!(out)?;

    let Some(accept_terms) = accept_terms else {
        bail!(
            "configuring publisher rewards accepts the DoubleZero Terms of Use{} at {TERMS_URL}. \
             Read them, then pass --accept-terms {terms_hex}",
            version.map_or_else(String::new, |version| format!(" version {version}"))
        );
    };
    ensure!(
        accept_terms == terms_sha256,
        "the terms changed since you read them. Now: version {}, SHA-256 {terms_hex}. Read them \
         at {TERMS_URL}, then pass --accept-terms {terms_hex}",
        version.unwrap_or("unknown to this CLI")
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
    use super::*;

    const TERMS_3_0_HEX: &str = "e74ec1d6913cee38f097f9bee3c0fc6afe09a763334213101de11581e330e07c";

    fn terms_3_0() -> [u8; 32] {
        hex::decode(TERMS_3_0_HEX).unwrap().try_into().unwrap()
    }

    fn accept_terms_output(
        terms_sha256: &[u8; 32],
        accept_terms: Option<[u8; 32]>,
    ) -> (String, Result<()>) {
        let mut out = Vec::new();
        let result = try_accept_terms(&mut out, terms_sha256, accept_terms.as_ref());
        (String::from_utf8(out).unwrap(), result)
    }

    #[test]
    fn test_known_terms_print_their_version() {
        let (out, result) = accept_terms_output(&terms_3_0(), Some(terms_3_0()));
        result.unwrap();
        assert_eq!(
            out,
            format!(
                "DoubleZero Terms of Use\n  \
                 Version:  3.0\n  \
                 Link:     https://doublezero.xyz/terms-protocol\n  \
                 SHA-256:  {TERMS_3_0_HEX}\n\n\
                 To accept these terms for the validator identity, pass \
                 --accept-terms {TERMS_3_0_HEX}\n\n"
            )
        );
    }

    #[test]
    fn test_terms_are_refused_without_the_flag() {
        let (out, result) = accept_terms_output(&terms_3_0(), None);
        // The terms print before the refusal, so the validator sees what to read.
        assert!(out.starts_with("DoubleZero Terms of Use\n  Version:  3.0\n"));
        assert_eq!(
            result.unwrap_err().to_string(),
            format!(
                "configuring publisher rewards accepts the DoubleZero Terms of Use version 3.0 at \
                 https://doublezero.xyz/terms-protocol. Read them, then pass --accept-terms \
                 {TERMS_3_0_HEX}"
            )
        );
    }

    // A rerun, or a script that always passes the same hash, must not accept terms the validator
    // did not read.
    #[test]
    fn test_terms_other_than_the_ones_read_are_refused() {
        let (_, result) = accept_terms_output(&terms_3_0(), Some([0xab; 32]));
        assert_eq!(
            result.unwrap_err().to_string(),
            format!(
                "the terms changed since you read them. Now: version 3.0, SHA-256 \
                 {TERMS_3_0_HEX}. Read them at https://doublezero.xyz/terms-protocol, then pass \
                 --accept-terms {TERMS_3_0_HEX}"
            )
        );

        let (_, result) = accept_terms_output(&[0xcd; 32], Some(terms_3_0()));
        assert_eq!(
            result.unwrap_err().to_string(),
            format!(
                "the terms changed since you read them. Now: version unknown to this CLI, \
                 SHA-256 {}. Read them at https://doublezero.xyz/terms-protocol, then pass \
                 --accept-terms {}",
                "cd".repeat(32),
                "cd".repeat(32)
            )
        );
    }

    #[test]
    fn test_unknown_terms_print_the_hash_and_continue() {
        let (out, result) = accept_terms_output(&[0xab; 32], Some([0xab; 32]));
        result.unwrap();
        assert!(out.contains("  Version:  unknown to this CLI, read the link\n"));
        assert!(out.contains(&format!("  SHA-256:  {}\n", "ab".repeat(32))));

        let (_, result) = accept_terms_output(&[0xab; 32], None);
        assert_eq!(
            result.unwrap_err().to_string(),
            format!(
                "configuring publisher rewards accepts the DoubleZero Terms of Use at \
                 https://doublezero.xyz/terms-protocol. Read them, then pass --accept-terms {}",
                "ab".repeat(32)
            )
        );
    }

    #[test]
    fn test_no_terms_need_no_flag() {
        let (out, result) = accept_terms_output(&[0; 32], None);
        result.unwrap();
        assert_eq!(
            out,
            "Terms: the feed subscription program sets no terms, so this accepts none.\n\n"
        );

        let (_, result) = accept_terms_output(&[0; 32], Some(terms_3_0()));
        assert_eq!(
            result.unwrap_err().to_string(),
            "the feed subscription program sets no terms, so there are none to accept. Run this \
             again without --accept-terms"
        );
    }

    #[test]
    fn test_accept_terms_arg_names_the_hash_in_effect() {
        assert_eq!(accept_terms_arg(&[0; 32]), "");
        assert_eq!(
            accept_terms_arg(&terms_3_0()),
            format!(" --accept-terms {TERMS_3_0_HEX}")
        );
    }

    #[test]
    fn test_terms_json_names_the_version_and_link() {
        assert_eq!(
            terms_json(&terms_3_0()),
            serde_json::json!({
                "terms_sha256": TERMS_3_0_HEX,
                "terms_version": "3.0",
                "terms_url": "https://doublezero.xyz/terms-protocol",
            })
        );
        assert_eq!(
            terms_json(&[0xab; 32]),
            serde_json::json!({
                "terms_sha256": "ab".repeat(32),
                "terms_version": null,
                "terms_url": "https://doublezero.xyz/terms-protocol",
            })
        );
        assert_eq!(
            terms_json(&[0; 32]),
            serde_json::json!({
                "terms_sha256": null,
                "terms_version": null,
                "terms_url": null,
            })
        );
    }

    #[test]
    fn test_accept_terms_takes_the_full_hash_in_any_case() {
        assert_eq!(parse_terms_sha256(TERMS_3_0_HEX).unwrap(), terms_3_0());
        assert_eq!(
            parse_terms_sha256(&TERMS_3_0_HEX.to_uppercase()).unwrap(),
            terms_3_0()
        );
        for refused in ["", "e74ec1d6", "zz", &format!("{TERMS_3_0_HEX}00")] {
            assert_eq!(
                parse_terms_sha256(refused).unwrap_err(),
                format!(
                    "expected the 64 hex characters of the terms SHA-256 that the command \
                     prints (got '{refused}')"
                )
            );
        }
    }
}
