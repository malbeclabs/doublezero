pub mod create;
pub mod delete;

use crate::{
    error::DoubleZeroError, processors::validation::validate_program_account,
    serializer::try_acc_close, state::index::Index,
};
use solana_program::{
    account_info::AccountInfo, entrypoint::ProgramResult, msg, program_error::ProgramError,
    pubkey::Pubkey,
};

/// Take the account at `key` out of `tail`, and return it with the rest of `tail`.
///
/// An instruction that claims a key finds the Index account by its address, so the account can
/// ride anywhere in the tail. The rest keeps its order, so the Permission account is still what
/// `authorize` reads next. The account may appear once: a second copy is refused.
pub(crate) fn split_index_account<'a, 'b: 'a>(
    key: &Pubkey,
    tail: Vec<&'a AccountInfo<'b>>,
) -> Result<(Option<&'a AccountInfo<'b>>, Vec<&'a AccountInfo<'b>>), ProgramError> {
    let (found, rest): (Vec<_>, Vec<_>) = tail.into_iter().partition(|account| account.key == key);
    if found.len() > 1 {
        msg!(
            "Pass the Index account {} once, not {} times",
            key,
            found.len()
        );
        return Err(DoubleZeroError::InvalidArgument.into());
    }
    Ok((found.into_iter().next(), rest))
}

/// Close `index_account` when it claims its key for `entity_key`, and send its rent to `receiver`.
///
/// The caller checks the address. An empty account is left alone: an entity created before its
/// kind claimed keys has none. An account that claims the key for another entity is left alone
/// too, because only an entity created before the claim shares a key with another one.
pub(crate) fn release_index(
    program_id: &Pubkey,
    index_account: &AccountInfo,
    entity_key: &Pubkey,
    receiver: &AccountInfo,
) -> ProgramResult {
    if index_account.data_is_empty() {
        return Ok(());
    }
    validate_program_account!(index_account, program_id, writable = true, "Index");
    if Index::try_from(index_account)?.pk != *entity_key {
        return Ok(());
    }
    try_acc_close(index_account, receiver)
}
