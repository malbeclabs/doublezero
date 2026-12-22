use crate::{
    authorize::authorize,
    error::DoubleZeroError,
    pda::get_resource_extension_pda,
    processors::{
        bond_mirror::split_bond_mirror,
        index::{create::create_index_account, release_index},
        multicastgroup::{check_code_len, split_code_index},
        resource::{allocate_specific_ip, deallocate_ip},
        validation::validate_program_account,
    },
    resource::ResourceType,
    seeds::SEED_MULTICAST_GROUP,
    serializer::try_acc_write,
    state::{
        bond_mirror::BondMirror,
        feature_flags::{is_feature_enabled, FeatureFlag},
        globalstate::GlobalState,
        index::Index,
        multicastgroup::*,
        permission::permission_flags,
    },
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
    /// The group's code as the caller read it. When set, the update fails if the code changed
    /// since then, so a stale caller cannot undo a newer rename.
    #[incremental(default = None)]
    pub expected_code: Option<String>,
}

impl fmt::Debug for MulticastGroupUpdateArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "code: {:?}, multicast_ip: {:?}, max_bandwidth: {:?}, publisher_count: {:?}, subscriber_count: {:?}, use_onchain_allocation: {}, owner: {:?}, private: {:?}, max_publishers: {:?}, max_subscribers: {:?}, feed_count: {:?}, expected_private_caps_hash: {:?}, autosubscribe: {:?}, expected_code: {:?}",
            self.code, self.multicast_ip, self.max_bandwidth, self.publisher_count, self.subscriber_count, self.use_onchain_allocation, self.owner, self.private, self.max_publishers, self.max_subscribers, self.feed_count, self.expected_private_caps_hash, self.autosubscribe, self.expected_code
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
    let globalstate = GlobalState::load(program_id, globalstate_account)?;
    let mut multicastgroup: MulticastGroup = MulticastGroup::try_from(multicastgroup_account)?;

    let tail: Vec<&AccountInfo> = accounts_iter.collect();
    // A group created on a bond records the bond, and its builder owns it. The bond's mirror, found
    // by address, names the builder. The program looks for the mirror only when the payer can be
    // the builder, so other updates derive no address.
    let may_be_builder =
        is_feature_enabled(globalstate.feature_flags, FeatureFlag::AllowBondedFeeds)
            && multicastgroup.bond_ref != Pubkey::default()
            && multicastgroup.owner == *payer_account.key;
    let (mirror_account, tail) = split_bond_mirror(
        program_id,
        may_be_builder.then_some(&multicastgroup.bond_ref),
        &mut tail.into_iter(),
    );
    // A code change takes the Index accounts of the current and the new code, after the payer's
    // Permission account, where a program from before codes were claimed ignores them. The group
    // claims the new code and gives back the current one. Two codes that differ only in ASCII case
    // share one account, and the group then claims the code if it has no claim yet. On the admin
    // path the accounts are optional, so an older client still renames a group, but without them
    // the group neither claims nor gives back a code. The builder path requires them.
    let (current_index, new_index, rest) = match &value.code {
        Some(code) if !multicastgroup.code.eq_ignore_ascii_case(code) => {
            let (current, rest) = split_code_index(program_id, &multicastgroup.code, tail)?;
            let (new, rest) = split_code_index(program_id, code, rest)?;
            (current, new, rest)
        }
        Some(code) => {
            let (same, rest) = split_code_index(program_id, code, tail)?;
            (None, same, rest)
        }
        None => (None, None, tail),
    };
    // The builder of a group created on its bond may change the group's code, and nothing else.
    // The same checks as `CreateMulticastGroup`'s bond path: the cluster allows bonded feeds, the
    // bond's mirror names the payer as its builder, and the payer owns the group. An admin who
    // gives the group to another owner stops the builder. The path checks who the builder is, not
    // the bond's tier, as `UpdateFeed`'s builder path does. Anyone else needs MULTICAST_ADMIN, as
    // before.
    let builder_signs = may_be_builder
        && mirror_account.is_some_and(|mirror| {
            mirror_names_builder(program_id, mirror, &multicastgroup, payer_account.key)
        });
    if builder_signs {
        if multicastgroup.status != MulticastGroupStatus::Activated {
            msg!(
                "Multicast group {} is {}, so its builder cannot change it",
                multicastgroup.code,
                multicastgroup.status
            );
            return Err(DoubleZeroError::NotAllowed.into());
        }
        check_builder_rename(value)?;
        if let Some(code) = &value.code {
            check_code_len(code)?;
        }
        // The builder path is new, so no older client depends on a rename without the claims.
        // The pair check below makes the new code's account imply the current one.
        if new_index.is_none() || value.expected_code.is_none() {
            msg!("A builder's rename must pass the Index accounts of the current and the new code, and the code it read");
            return Err(DoubleZeroError::MulticastGroupCodeClaimMissing.into());
        }
    } else {
        // Authorization: MULTICAST_ADMIN (Permission account) or foundation/sentinel (legacy).
        authorize(
            program_id,
            &mut rest.into_iter(),
            payer_account.key,
            &globalstate,
            permission_flags::MULTICAST_ADMIN,
        )?;
    }

    if let Some(code) = &value.code {
        check_code_len(code)?;
    }
    // One account alone would claim the new code and keep the old claim, or give back the old
    // code and claim nothing.
    let renames = value
        .code
        .as_ref()
        .is_some_and(|code| !multicastgroup.code.eq_ignore_ascii_case(code));
    if renames && current_index.is_some() != new_index.is_some() {
        msg!("A code change takes the Index accounts of both the current and the new code, or neither");
        return Err(DoubleZeroError::InvalidArgument.into());
    }
    if let Some(expected_code) = &value.expected_code {
        if &multicastgroup.code != expected_code {
            msg!(
                "Multicast group {} has the code {}, not {}. Read the group again",
                multicastgroup_account.key,
                multicastgroup.code,
                expected_code
            );
            return Err(DoubleZeroError::InvalidArgument.into());
        }
    }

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
        let code = validate_account_code(code).map_err(|_| DoubleZeroError::InvalidAccountCode)?;
        // Group codes are ASCII, as on create. See `CreateMulticastGroup`.
        if !code.is_ascii() {
            msg!("Multicast group code must be ASCII");
            return Err(DoubleZeroError::InvalidAccountCode.into());
        }
        if let Some(new_index) = new_index {
            claim_code(
                program_id,
                new_index,
                multicastgroup_account,
                payer_account,
                system_program,
                &code,
            )?;
        }
        multicastgroup.code = code;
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
    // Give back the old code last. The release moves lamports by hand, and the runtime refuses a
    // later call to the system program, such as the one that grows an account, after that.
    if let Some(current_index) = current_index {
        release_index(
            program_id,
            current_index,
            multicastgroup_account.key,
            payer_account,
        )?;
    }

    #[cfg(test)]
    msg!("Updated: {:?}", multicastgroup);

    Ok(())
}

/// Claim `code` for the group, unless the group already holds the claim. A code another group
/// holds is refused with `AccountAlreadyInitialized`, as at create.
fn claim_code<'a>(
    program_id: &Pubkey,
    index_account: &AccountInfo<'a>,
    group_account: &AccountInfo<'a>,
    payer_account: &AccountInfo<'a>,
    system_program: &AccountInfo<'a>,
    code: &str,
) -> ProgramResult {
    if !index_account.data_is_empty()
        && index_account.owner == program_id
        && Index::try_from(index_account)?.pk == *group_account.key
    {
        return Ok(());
    }
    create_index_account(
        program_id,
        index_account,
        group_account,
        payer_account,
        system_program,
        SEED_MULTICAST_GROUP,
        code,
    )
}

/// Whether `mirror_account` is the mirror of the bond the group was created on, and names `payer`
/// as its builder.
fn mirror_names_builder(
    program_id: &Pubkey,
    mirror_account: &AccountInfo,
    group: &MulticastGroup,
    payer: &Pubkey,
) -> bool {
    if mirror_account.owner != program_id || mirror_account.data_is_empty() {
        return false;
    }
    BondMirror::try_from(mirror_account)
        .is_ok_and(|mirror| mirror.bond_ref == group.bond_ref && &mirror.builder == payer)
}

/// Refuse a builder's update that sets anything but the code. The other fields set what an admin
/// decides: the address, the counts, the owner and the caps.
///
/// No `..` below: a new field does not compile until someone decides whether a builder may set it.
fn check_builder_rename(value: &MulticastGroupUpdateArgs) -> Result<(), DoubleZeroError> {
    let MulticastGroupUpdateArgs {
        code,
        multicast_ip,
        max_bandwidth,
        publisher_count,
        subscriber_count,
        use_onchain_allocation,
        owner,
        private,
        max_publishers,
        max_subscribers,
        feed_count,
        expected_private_caps_hash,
        autosubscribe,
        // The builder path requires the code it read.
        expected_code: _,
    } = value;
    let only_code = code.is_some()
        && multicast_ip.is_none()
        && max_bandwidth.is_none()
        && publisher_count.is_none()
        && subscriber_count.is_none()
        && !use_onchain_allocation
        && owner.is_none()
        && private.is_none()
        && max_publishers.is_none()
        && max_subscribers.is_none()
        && feed_count.is_none()
        && expected_private_caps_hash.is_none()
        && autosubscribe.is_none();
    if !only_code {
        msg!("A group's builder can change its code and nothing else");
        return Err(DoubleZeroError::NotAllowed);
    }
    Ok(())
}
