use crate::{
    authorize::authorize,
    error::DoubleZeroError,
    pda::get_resource_extension_pda,
    processors::{
        index::release_index, multicastgroup::split_code_index, resource::deallocate_ip,
        validation::validate_program_account,
    },
    resource::ResourceType,
    serializer::try_acc_close,
    state::{globalstate::GlobalState, multicastgroup::*, permission::permission_flags},
};
use borsh::BorshSerialize;
use borsh_incremental::BorshDeserializeIncremental;
use core::fmt;
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    msg,
    program_error::ProgramError,
    pubkey::Pubkey,
};

#[derive(BorshSerialize, BorshDeserializeIncremental, PartialEq, Clone, Default)]
pub struct MulticastGroupDeleteArgs {
    /// Onchain deallocation is mandatory; the field must be `true`.
    /// Retained for ABI stability.
    #[incremental(default = false)]
    pub use_onchain_deallocation: bool,
}

impl fmt::Debug for MulticastGroupDeleteArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "use_onchain_deallocation: {}",
            self.use_onchain_deallocation
        )
    }
}

pub fn process_delete_multicastgroup(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    value: &MulticastGroupDeleteArgs,
) -> ProgramResult {
    if !value.use_onchain_deallocation {
        return Err(DoubleZeroError::InvalidArgument.into());
    }

    let accounts_iter = &mut accounts.iter();

    let multicastgroup_account = next_account_info(accounts_iter)?;
    let globalstate_account = next_account_info(accounts_iter)?;

    // Account layout: [mgroup, globalstate, multicast_group_block, owner, payer, system]
    let multicast_group_block_ext = next_account_info(accounts_iter)?;
    let owner_account = next_account_info(accounts_iter)?;

    let payer_account = next_account_info(accounts_iter)?;
    let system_program = next_account_info(accounts_iter)?;

    #[cfg(test)]
    msg!("process_delete_multicastgroup({:?})", value);

    // Check if the payer is a signer
    assert!(payer_account.is_signer, "Payer must be a signer");

    // Check the owner of the accounts
    assert_eq!(
        multicastgroup_account.owner, program_id,
        "Invalid PDA Account Owner"
    );
    assert_eq!(
        globalstate_account.owner, program_id,
        "Invalid GlobalState Account Owner"
    );
    assert_eq!(
        *system_program.unsigned_key(),
        solana_system_interface::program::ID,
        "Invalid System Program Account Owner"
    );
    assert!(
        multicastgroup_account.is_writable,
        "PDA Account is not writable"
    );

    let globalstate = GlobalState::load(program_id, globalstate_account)?;
    let multicastgroup: MulticastGroup = MulticastGroup::try_from(multicastgroup_account)?;
    // The Index account of the group's code comes after the payer's Permission account, where a
    // program from before codes were claimed ignores it. Optional for older clients, which leave
    // the claim in place.
    let (code_index, rest) =
        split_code_index(program_id, &multicastgroup.code, accounts_iter.collect())?;
    // Authorization: MULTICAST_ADMIN (Permission account) or foundation/sentinel (legacy).
    let mut rest = rest.into_iter();
    authorize(
        program_id,
        &mut rest,
        payer_account.key,
        &globalstate,
        permission_flags::MULTICAST_ADMIN,
    )?;
    // A client that read the group before a rename sends the Index account of the old code. The
    // program would not find it, and the group would close with its new code still claimed.
    if let Some(extra) = rest.next() {
        msg!(
            "Account {} is not the Index account of the code {}. Read the group again",
            extra.key,
            multicastgroup.code
        );
        return Err(DoubleZeroError::InvalidArgument.into());
    }

    if matches!(multicastgroup.status, MulticastGroupStatus::Deleting) {
        return Err(DoubleZeroError::InvalidStatus.into());
    }

    if multicastgroup.publisher_count != 0 || multicastgroup.subscriber_count != 0 {
        #[cfg(test)]
        msg!(
            "MulticastGroup has active publishers or subscribers: {:?}",
            multicastgroup
        );
        return Err(DoubleZeroError::MulticastGroupNotEmpty.into());
    }

    let (expected_pda, _, _) =
        get_resource_extension_pda(program_id, ResourceType::MulticastGroupBlock);
    validate_program_account!(
        multicast_group_block_ext,
        program_id,
        writable = true,
        pda = &expected_pda,
        "MulticastGroupBlock"
    );

    if multicastgroup.owner != *owner_account.key {
        return Err(ProgramError::InvalidAccountData);
    }

    deallocate_ip(
        multicast_group_block_ext,
        multicastgroup.multicast_ip.into(),
    );

    try_acc_close(multicastgroup_account, owner_account)?;
    // Give the code back, so a new group can take it. The rent goes with the group's own rent to
    // its owner, who paid it when a builder created the group on its bond.
    if let Some(code_index) = code_index {
        release_index(
            program_id,
            code_index,
            multicastgroup_account.key,
            owner_account,
        )?;
    }

    #[cfg(test)]
    msg!("DeleteMulticastGroup (atomic): deallocated and closed");

    Ok(())
}
