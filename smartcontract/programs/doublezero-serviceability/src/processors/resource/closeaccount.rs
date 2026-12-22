use crate::{
    authorize::authorize,
    error::DoubleZeroError,
    serializer::try_acc_close,
    state::{
        accounttype::AccountType, globalstate::GlobalState, permission::permission_flags,
        resource_extension::ResourceExtensionBorrowed,
    },
};
use borsh::BorshSerialize;
use borsh_incremental::BorshDeserializeIncremental;
use core::fmt;
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    msg,
    pubkey::Pubkey,
};

#[derive(BorshSerialize, BorshDeserializeIncremental, PartialEq, Clone, Default)]
pub struct ResourceExtensionCloseAccountArgs {}

impl fmt::Debug for ResourceExtensionCloseAccountArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "")
    }
}

pub fn process_closeaccount_resource_extension(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    _value: &ResourceExtensionCloseAccountArgs,
) -> ProgramResult {
    let accounts_iter = &mut accounts.iter();

    let resource_account = next_account_info(accounts_iter)?;
    let owner_account = next_account_info(accounts_iter)?;
    let globalstate_account = next_account_info(accounts_iter)?;
    let payer_account = next_account_info(accounts_iter)?;
    let _system_program = next_account_info(accounts_iter)?;

    #[cfg(test)]
    msg!("process_closeaccount_resource_extension({:?})", _value);

    // Check if the payer is a signer
    assert!(payer_account.is_signer, "Payer must be a signer");

    // Check the owner of the accounts
    assert_eq!(
        resource_account.owner, program_id,
        "Invalid PDA Account Owner"
    );
    assert_eq!(
        globalstate_account.owner, program_id,
        "Invalid GlobalState Account Owner"
    );

    assert!(resource_account.is_writable, "PDA Account is not writable");
    assert!(owner_account.is_writable, "Owner Account is not writable");

    // Authorization: RESOURCE_ADMIN (Permission account) or foundation (legacy).
    let globalstate = GlobalState::load(program_id, globalstate_account)?;
    authorize(
        program_id,
        accounts_iter,
        payer_account.key,
        &globalstate,
        permission_flags::RESOURCE_ADMIN,
    )?;

    // Verify the target really is a ResourceExtension before closing it. Without
    // this, a RESOURCE_ADMIN could pass any writable, program-owned account (e.g.
    // a Permission PDA) and close it outright, bypassing the Permission
    // self-lockout guards in update/suspend/delete. See issue #4009.
    let account_type = resource_account
        .data
        .borrow()
        .first()
        .copied()
        .map(AccountType::from)
        .unwrap_or(AccountType::None);
    if account_type != AccountType::ResourceExtension {
        return Err(DoubleZeroError::InvalidAccountType.into());
    }
    // The rent goes back to the account that funded the resource, the owner that the resource
    // stores. Without this check, the caller chooses the account that gets the rent.
    let stored_owner = {
        let mut buffer = resource_account.data.borrow_mut();
        ResourceExtensionBorrowed::inplace_from(&mut buffer[..])?.owner
    };
    if *owner_account.key != stored_owner {
        msg!(
            "ResourceExtension {} refunds its owner {}, not {}",
            resource_account.key,
            stored_owner,
            owner_account.key
        );
        return Err(DoubleZeroError::InvalidOwnerPubkey.into());
    }

    try_acc_close(resource_account, owner_account)?;

    #[cfg(test)]
    msg!("CloseAccount: ResourceExtension closed");

    Ok(())
}
