pub mod allowlist;
pub mod create;
pub mod delete;
pub mod get;
pub mod list;
pub mod reactivate;
pub mod subscribe;
pub mod subscribe_feed;
pub mod suspend;
pub mod unsubscribe_feed;
pub mod update;

/// Check a group code before a client sends it. The program refuses a code longer than a seed,
/// because the Index account that claims the code has no address then.
pub(crate) fn validate_group_code(code: &str) -> eyre::Result<String> {
    let code = doublezero_program_common::validate_account_code(code)
        .map_err(|err| eyre::eyre!("invalid code: {err}"))?;
    if code.len() > solana_sdk::pubkey::MAX_SEED_LEN {
        eyre::bail!(
            "invalid code: {} is {} bytes, and a group code holds at most {}",
            code,
            code.len(),
            solana_sdk::pubkey::MAX_SEED_LEN
        );
    }
    Ok(code)
}
