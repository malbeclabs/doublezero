pub mod allowlist;
pub mod create;
pub mod delete;
pub mod feed;
pub mod reactivate;
pub mod subscribe;
pub mod subscribe_feed;
pub mod suspend;
pub mod unsubscribe_feed;
pub mod update;

use crate::{
    error::DoubleZeroError, pda::get_index_pda, processors::index::split_index_account,
    seeds::SEED_MULTICAST_GROUP,
};
use solana_program::{
    account_info::AccountInfo,
    msg,
    program_error::ProgramError,
    pubkey::{Pubkey, MAX_SEED_LEN},
};

/// Find the Index account of the group code `code` in `tail`, and return it with the rest of
/// `tail`. Each group claims its code with this account, so no two groups share a code in any
/// ASCII case.
///
/// The account is optional on the admin path. A client from before admin groups claimed their
/// codes does not send it, and the instruction then neither claims nor gives back a code, as
/// before. A code too long for a seed has no Index account here, and [`check_code_len`] refuses it.
pub(crate) fn split_code_index<'a, 'b: 'a>(
    program_id: &Pubkey,
    code: &str,
    tail: Vec<&'a AccountInfo<'b>>,
) -> Result<(Option<&'a AccountInfo<'b>>, Vec<&'a AccountInfo<'b>>), ProgramError> {
    if code.len() > MAX_SEED_LEN {
        return Ok((None, tail));
    }
    split_index_account(
        &get_index_pda(program_id, SEED_MULTICAST_GROUP, code).0,
        tail,
    )
}

/// Refuse a group code longer than a seed, because its Index account has no address.
pub(crate) fn check_code_len(code: &str) -> Result<(), DoubleZeroError> {
    if code.len() > MAX_SEED_LEN {
        msg!(
            "Multicast group code is {} bytes, more than {}",
            code.len(),
            MAX_SEED_LEN
        );
        return Err(DoubleZeroError::CodeTooLong);
    }
    Ok(())
}
