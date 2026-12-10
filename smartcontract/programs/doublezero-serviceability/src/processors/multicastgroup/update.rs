use crate::{
    authorize::authorize,
    error::DoubleZeroError,
    pda::get_resource_extension_pda,
    processors::{
        resource::{allocate_specific_ip, deallocate_ip},
        validation::validate_program_account,
    },
    resource::ResourceType,
    serializer::try_acc_write,
    state::{globalstate::GlobalState, multicastgroup::*, permission::permission_flags},
};
use borsh::{BorshDeserialize, BorshSerialize};
use borsh_incremental::BorshDeserializeIncremental;
use doublezero_program_common::{types::NetworkV4, validate_account_code};
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    msg,
    pubkey::Pubkey,
};
use std::fmt;

/// A new feed count for a group, with the count the caller read. The program refuses the write
/// when the stored count differs from `expected`.
#[derive(BorshSerialize, BorshDeserialize, PartialEq, Eq, Clone, Copy, Debug)]
pub struct FeedCountUpdate {
    pub expected: u32,
    pub new: u32,
}

#[derive(BorshSerialize, BorshDeserializeIncremental, PartialEq, Clone, Default)]
pub struct MulticastGroupUpdateArgs {
    pub code: Option<String>,
    pub multicast_ip: Option<std::net::Ipv4Addr>,
    pub max_bandwidth: Option<u64>,
    pub publisher_count: Option<u32>,
    pub subscriber_count: Option<u32>,
    /// When true, onchain allocation is used for multicast_ip changes.
    /// Requires ResourceExtension account (MulticastGroupBlock).
    #[incremental(default = false)]
    pub use_onchain_allocation: bool,
    pub owner: Option<Pubkey>,
    pub private: Option<bool>,
    pub max_publishers: Option<u32>,
    pub max_subscribers: Option<u32>,
    /// Sets the feed count of a group created before the count existed, or of a group whose
    /// count is wrong.
    pub feed_count: Option<FeedCountUpdate>,
    /// The hash of the private flag and the two caps as the caller read them, from
    /// `MulticastGroup::private_caps_hash`. The program refuses the update when the stored values
    /// give a different hash.
    #[incremental(default = None)]
    pub expected_private_caps_hash: Option<[u8; 32]>,
    /// The roles that `doublezero connect ibrl` joins automatically, as `AUTOSUBSCRIBE_*` bits.
    /// `None` keeps the stored value.
    #[incremental(default = None)]
    pub autosubscribe: Option<u8>,
}

impl fmt::Debug for MulticastGroupUpdateArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "code: {:?}, multicast_ip: {:?}, max_bandwidth: {:?}, publisher_count: {:?}, subscriber_count: {:?}, use_onchain_allocation: {}, owner: {:?}, private: {:?}, max_publishers: {:?}, max_subscribers: {:?}, feed_count: {:?}, expected_private_caps_hash: {:?}, autosubscribe: {:?}",
            self.code, self.multicast_ip, self.max_bandwidth, self.publisher_count, self.subscriber_count, self.use_onchain_allocation, self.owner, self.private, self.max_publishers, self.max_subscribers, self.feed_count, self.expected_private_caps_hash, self.autosubscribe
        )
    }
}

pub fn process_update_multicastgroup(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    value: &MulticastGroupUpdateArgs,
) -> ProgramResult {
    // multicast_ip changes must go through the onchain path. Other updates leave the boolean
    // unset and skip the resource account entirely.
    if value.multicast_ip.is_some() && !value.use_onchain_allocation {
        return Err(DoubleZeroError::InvalidArgument.into());
    }

    let accounts_iter = &mut accounts.iter();

    let multicastgroup_account = next_account_info(accounts_iter)?;
    let globalstate_account = next_account_info(accounts_iter)?;

    // Account layout when the boolean is true:
    //   [mgroup, globalstate, multicast_group_block, payer, system]
    // Otherwise:
    //   [mgroup, globalstate, payer, system]
    let resource_extension_account = if value.use_onchain_allocation {
        Some(next_account_info(accounts_iter)?)
    } else {
        None
    };

    let payer_account = next_account_info(accounts_iter)?;
    let system_program = next_account_info(accounts_iter)?;

    #[cfg(test)]
    msg!("process_update_multicastgroup({:?})", value);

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
    // Parse the global state account & check if the payer is in the allowlist
    let globalstate = GlobalState::load(program_id, globalstate_account)?;
    // Authorization: MULTICAST_ADMIN (Permission account) or foundation/sentinel (legacy).
    authorize(
        program_id,
        accounts_iter,
        payer_account.key,
        &globalstate,
        permission_flags::MULTICAST_ADMIN,
    )?;

    // Parse the multicastgroup account
    let mut multicastgroup: MulticastGroup = MulticastGroup::try_from(multicastgroup_account)?;

    if let Some(expected) = value.expected_private_caps_hash {
        if expected
            != MulticastGroup::private_caps_hash(
                multicastgroup.private,
                multicastgroup.max_publishers,
                multicastgroup.max_subscribers,
            )
        {
            msg!(
                "Multicast group {} changed its private flag or caps after the caller read them. Read the group again",
                multicastgroup.code
            );
            return Err(DoubleZeroError::PrivateCapsChanged.into());
        }
    }

    if let Some(ref code) = value.code {
        multicastgroup.code =
            validate_account_code(code).map_err(|_| DoubleZeroError::InvalidAccountCode)?;
    }
    if let Some(ref multicast_ip) = value.multicast_ip {
        // Handle onchain allocation for IP changes
        if let Some(multicast_group_block_ext) = resource_extension_account.as_ref() {
            let (expected_pda, _, _) =
                get_resource_extension_pda(program_id, ResourceType::MulticastGroupBlock);
            validate_program_account!(
                multicast_group_block_ext,
                program_id,
                writable = true,
                pda = &expected_pda,
                "MulticastGroupBlock"
            );

            // Deallocate the old IP (if it was allocated)
            if multicastgroup.multicast_ip != std::net::Ipv4Addr::UNSPECIFIED {
                deallocate_ip(
                    multicast_group_block_ext,
                    multicastgroup.multicast_ip.into(),
                );
            }

            // Allocate the new specific IP
            let new_ip_net =
                NetworkV4::new(*multicast_ip, 32).map_err(|_| DoubleZeroError::InvalidArgument)?;
            allocate_specific_ip(multicast_group_block_ext, new_ip_net)?;
        }

        multicastgroup.multicast_ip = *multicast_ip;
    }
    if let Some(ref max_bandwidth) = value.max_bandwidth {
        multicastgroup.max_bandwidth = *max_bandwidth;
    }
    if let Some(ref publisher_count) = value.publisher_count {
        multicastgroup.publisher_count = *publisher_count;
    }
    if let Some(ref subscriber_count) = value.subscriber_count {
        multicastgroup.subscriber_count = *subscriber_count;
    }
    if let Some(ref owner) = value.owner {
        multicastgroup.owner = *owner;
    }
    if let Some(update) = value.feed_count {
        if update.expected != multicastgroup.feed_count {
            msg!(
                "Multicast group {} has a feed count of {}, not {}. Read the group again",
                multicastgroup.code,
                multicastgroup.feed_count,
                update.expected
            );
            return Err(DoubleZeroError::FeedCountChanged.into());
        }
    }
    if let Some(private) = value.private {
        // The stored count and a count set in this same call must both be 0.
        let feed_count = multicastgroup
            .feed_count
            .max(value.feed_count.map_or(0, |update| update.new));
        if private && !multicastgroup.private && feed_count > 0 {
            msg!(
                "Multicast group {} is listed by {} feed(s). Remove it from those feeds before you mark it private",
                multicastgroup.code,
                feed_count
            );
            return Err(DoubleZeroError::GroupListedByFeed.into());
        }
        multicastgroup.private = private;
    }
    if let Some(update) = value.feed_count {
        multicastgroup.feed_count = update.new;
    }
    if let Some(max_publishers) = value.max_publishers {
        multicastgroup.max_publishers = max_publishers;
    }
    if let Some(max_subscribers) = value.max_subscribers {
        multicastgroup.max_subscribers = max_subscribers;
    }
    if let Some(autosubscribe) = value.autosubscribe {
        // `try_acc_write` validates the group and refuses an undefined bit.
        multicastgroup.autosubscribe = autosubscribe;
    }

    try_acc_write(
        &multicastgroup,
        multicastgroup_account,
        payer_account,
        accounts,
    )?;

    #[cfg(test)]
    msg!("Updated: {:?}", multicastgroup);

    Ok(())
}
