use crate::{
    authorize::split_trailing_permission,
    error::DoubleZeroError,
    ip_proof::split_trailing_instructions_sysvar,
    seeds::{SEED_PREFIX, SEED_USER},
    serializer::{try_acc_create, try_acc_write},
    state::user::*,
};
use borsh::BorshSerialize;
use borsh_incremental::BorshDeserializeIncremental;
use core::fmt;
use doublezero_ip_proof::IpOwnershipProof;
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    msg,
    program_error::ProgramError,
    pubkey::Pubkey,
};
use std::net::Ipv4Addr;

use super::{
    create_core::{create_user_core, CreateUserCoreAccounts, CreateUserCoreResult},
    resource_onchain_helpers,
};
use crate::{
    processors::{
        feed::require_feed_admits,
        multicastgroup::{
            feed::load_feeds,
            subscribe::{check_mgroup_allowlists, update_user_multicastgroup_roles},
            subscribe_feed::MAX_USER_FEEDS,
        },
        validation::validate_program_account,
    },
    state::{accesspass::AccessPassType, globalstate::GlobalState, multicastgroup::MulticastGroup},
};

#[derive(BorshSerialize, BorshDeserializeIncremental, PartialEq, Clone)]
pub struct UserCreateSubscribeArgs {
    pub user_type: UserType,
    pub cyoa_type: UserCYOA,
    #[incremental(default = Ipv4Addr::UNSPECIFIED)]
    pub client_ip: std::net::Ipv4Addr,
    pub publisher: bool,
    pub subscriber: bool,
    #[incremental(default = Ipv4Addr::UNSPECIFIED)]
    pub tunnel_endpoint: std::net::Ipv4Addr,
    /// Number of DzPrefixBlock accounts passed for on-chain allocation. Must be > 0:
    /// user creation always allocates resources and activates atomically.
    #[incremental(default = 0)]
    pub dz_prefix_count: u8,
    /// Custom owner pubkey. When set (non-default), the payer must be in the foundation allowlist.
    /// The access pass is looked up using this owner instead of the payer.
    #[incremental(default = Pubkey::default())]
    pub owner: Pubkey,
    /// RFC-27 proof that the caller can originate traffic from `client_ip`. Optional on the wire:
    /// a client built before RFC-27 sends a payload that simply ends here, and
    /// `BorshDeserializeIncremental` reads that clean EOF as `None`. Whether `None` is acceptable
    /// is `FeatureFlag::RequireIpOwnershipProof`'s call, not the decoder's.
    #[incremental(default = None)]
    pub ip_proof: Option<IpOwnershipProof>,
    /// Number of additional writable MulticastGroup accounts following the dz_prefix
    /// blocks (before the EdgeSeat feed accounts). The user is subscribed to the
    /// primary group plus every extra group atomically, before resource allocation and
    /// activation. Old encodings without this byte decode as 0 (single-group behavior).
    #[incremental(default = 0)]
    pub extra_group_count: u8,
}

impl fmt::Debug for UserCreateSubscribeArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "user_type: {}, cyoa_type: {}, client_ip: {}, tunnel_endpoint: {}, dz_prefix_count: {}, owner: {}, ip_proof: {}, extra_group_count: {}",
            self.user_type,
            self.cyoa_type,
            self.client_ip,
            self.tunnel_endpoint,
            self.dz_prefix_count,
            self.owner,
            self.ip_proof.is_some(),
            self.extra_group_count,
        )
    }
}

pub fn process_create_subscribe_user(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    value: &UserCreateSubscribeArgs,
) -> ProgramResult {
    if value.dz_prefix_count == 0 {
        msg!("dz_prefix_count must be > 0; CreateSubscribeUser requires on-chain allocation");
        return Err(DoubleZeroError::InvalidArgument.into());
    }

    // Peel the optional trailing Instructions sysvar first, so split_trailing_permission below
    // still sees [.., payer, system, permission?] as the last thing in the list.
    let (accounts, instructions_sysvar_account) = split_trailing_instructions_sysvar(accounts);

    let accounts_iter = &mut accounts.iter();

    let user_account = next_account_info(accounts_iter)?;
    let device_account = next_account_info(accounts_iter)?;
    let mgroup_account = next_account_info(accounts_iter)?;
    let accesspass_account = next_account_info(accounts_iter)?;
    let globalstate_account = next_account_info(accounts_iter)?;

    // Required ResourceExtension accounts for on-chain allocation.
    // Account layout:
    //   [user, device, mgroup, accesspass, globalstate,
    //    user_tunnel_block, multicast_publisher_block, device_tunnel_ids, dz_prefix_0..N,
    //    payer, system, optional_instructions_sysvar]
    // The sysvar has already been split off above, so `accounts` here ends at the permission slot.
    let (
        user_tunnel_block_ext,
        multicast_publisher_block_ext,
        device_tunnel_ids_ext,
        dz_prefix_accounts,
    ) = resource_onchain_helpers::parse_resource_extension_accounts(
        accounts_iter,
        value.dz_prefix_count,
    )?
    .expect("dz_prefix_count > 0 guarantees Some");

    // Trailing layout after the resource-extension accounts:
    // [mgroup₁..mgroupₙ, feed₁..feedₘ, payer, system, permission?]. The extra multicast groups
    // (batch subscription, counted by args.extra_group_count) come first. Every account after
    // them is a feed. An old client sends at most one feed.
    // The payer's Permission PDA (appended by the SDK unconditionally, authorizing a USER_ADMIN
    // owner-override inside create_user_core when initialized) is last.
    // split_trailing_permission identifies the Permission by PDA match rather than by
    // position, so the variable-length regions never confuse it.
    let remaining: Vec<&AccountInfo> = accounts_iter.collect();
    let (payer_account, system_program, leading, permission_account) =
        split_trailing_permission(program_id, &remaining)?;
    let extra_group_count = value.extra_group_count as usize;
    if extra_group_count > leading.len() {
        msg!(
            "extra_group_count {} exceeds {} supplied accounts",
            extra_group_count,
            leading.len()
        );
        return Err(DoubleZeroError::InvalidArgument.into());
    }
    let (extra_group_accounts, feed_accounts) = leading.split_at(extra_group_count);

    validate_program_account!(
        mgroup_account,
        program_id,
        writable = true,
        "MulticastGroup"
    );
    for extra_group_account in extra_group_accounts {
        validate_program_account!(
            *extra_group_account,
            program_id,
            writable = true,
            "MulticastGroup"
        );
    }
    // Reject duplicate group accounts. A duplicate aliases the same account data
    // twice in the batch loop, making the final counter state depend on write
    // ordering — an explicit error is a clearer contract than an accidental no-op.
    for (i, group_key) in std::iter::once(mgroup_account.key)
        .chain(extra_group_accounts.iter().map(|a| a.key))
        .enumerate()
    {
        if extra_group_accounts[i..].iter().any(|a| a.key == group_key) {
            msg!("duplicate multicast group {} in batch", group_key);
            return Err(DoubleZeroError::InvalidArgument.into());
        }
    }

    msg!("process_create_subscribe_user({:?})", value);

    let mgroup_is_private = MulticastGroup::try_from(mgroup_account)?.private;
    let extra_groups_are_private = extra_group_accounts
        .iter()
        .map(|account| MulticastGroup::try_from(*account).map(|group| group.private))
        .collect::<Result<Vec<bool>, _>>()?;
    // A call that names a private group must ask for a role. Without a role, the call would skip
    // the allowlist check and the cap check.
    if value.user_type == UserType::Multicast
        && !value.publisher
        && !value.subscriber
        && (mgroup_is_private || extra_groups_are_private.iter().any(|private| *private))
    {
        msg!("A multicast user that names a private group must be a publisher or a subscriber");
        return Err(DoubleZeroError::InvalidArgument.into());
    }
    // A multicast user that joins only private groups does not count against the pass-wide
    // multicast cap. A unicast user always counts.
    let joins_only_private_groups = value.user_type == UserType::Multicast
        && mgroup_is_private
        && extra_groups_are_private.iter().all(|private| *private);

    let globalstate = GlobalState::load(program_id, globalstate_account)?;
    let core_accounts = CreateUserCoreAccounts {
        user_account,
        device_account,
        accesspass_account,
        globalstate: &globalstate,
        tenant_account: None, // No tenant support for multicast group users
        payer_account,
        permission_account,
        instructions_sysvar_account,
    };

    let owner_override = if value.owner != Pubkey::default() {
        Some(value.owner)
    } else {
        None
    };

    let Some(mut result) = create_user_core(
        program_id,
        accounts,
        &core_accounts,
        value.user_type,
        value.cyoa_type,
        value.client_ip,
        value.tunnel_endpoint,
        value.publisher,
        owner_override,
        !joins_only_private_groups,
        value.ip_proof.as_ref(),
    )?
    else {
        // A duplicate is an error here, not a no-op: falling through would tick a second feed
        // seat and push a duplicate feed_pks entry that delete would double-release.
        return Err(ProgramError::AccountAlreadyInitialized);
    };

    let edge_seat = value.user_type == UserType::Multicast
        && matches!(
            result.accesspass.accesspass_type,
            AccessPassType::EdgeSeat(_)
        );
    let feed_groups: Vec<Pubkey> = if edge_seat {
        std::iter::once((mgroup_account, mgroup_is_private))
            .chain(
                extra_group_accounts
                    .iter()
                    .copied()
                    .zip(extra_groups_are_private.iter().copied()),
            )
            .filter(|(_, private)| !private)
            .map(|(account, _)| *account.key)
            .collect()
    } else {
        Vec::new()
    };
    // A multicast user must end up with a group role or a feed. The private-group check above only
    // covers a call that names a private group; with public groups and both roles false, nothing
    // else would be added, and the user would hold a device slot and a pass slot for no group.
    if value.user_type == UserType::Multicast
        && !value.publisher
        && !value.subscriber
        && feed_groups.is_empty()
    {
        msg!("A multicast user must be a publisher, a subscriber, or hold a feed");
        return Err(DoubleZeroError::InvalidArgument.into());
    }
    if !feed_groups.is_empty() {
        add_feeds_to_user(program_id, &mut result, feed_accounts, &feed_groups)?;
    }

    check_mgroup_allowlists(
        &result.accesspass,
        mgroup_account.key,
        value.publisher,
        value.subscriber && !feed_groups.contains(mgroup_account.key),
    )?;
    let subscribe_result = update_user_multicastgroup_roles(
        mgroup_account,
        &mut result.user,
        value.publisher,
        value.subscriber,
    )?;

    // Each extra group follows the same rules as the main group. Any failure aborts the whole
    // instruction.
    for extra_group_account in extra_group_accounts {
        check_mgroup_allowlists(
            &result.accesspass,
            extra_group_account.key,
            value.publisher,
            value.subscriber && !feed_groups.contains(extra_group_account.key),
        )?;
        let extra_result = update_user_multicastgroup_roles(
            extra_group_account,
            &mut result.user,
            value.publisher,
            value.subscriber,
        )?;
        try_acc_write(
            &extra_result.mgroup,
            extra_group_account,
            payer_account,
            accounts,
        )?;
    }

    // Always allocate resources and activate atomically.
    resource_onchain_helpers::validate_and_allocate_user_resources(
        program_id,
        &mut result.user,
        user_tunnel_block_ext,
        multicast_publisher_block_ext,
        device_tunnel_ids_ext,
        &dz_prefix_accounts,
    )?;

    result.user.try_activate(&mut result.accesspass)?;

    try_acc_create(
        result.user.as_ref(),
        user_account,
        payer_account,
        system_program,
        program_id,
        &[
            SEED_PREFIX,
            SEED_USER,
            &result.user.client_ip.octets(),
            &[result.user.user_type as u8],
            &[result.bump_seed],
        ],
    )?;

    try_acc_write(
        &subscribe_result.mgroup,
        mgroup_account,
        payer_account,
        accounts,
    )?;
    try_acc_write(&result.device, device_account, payer_account, accounts)?;
    try_acc_write(
        &result.accesspass,
        accesspass_account,
        payer_account,
        accounts,
    )?;

    Ok(())
}

// On an edge_seat pass, a multicast user joins each public group through a feed on the pass. Each
// public group in the call must be on one of the feeds, and each feed must list one of those
// groups. For each feed, the program adds 1 to the user count on the pass and adds the feed to
// the user. A feed lets the user subscribe to its groups without the subscriber allowlist. A feed
// does not let the user publish, so a publisher must always be on the publisher allowlist.
fn add_feeds_to_user(
    program_id: &Pubkey,
    result: &mut CreateUserCoreResult,
    feed_accounts: &[&AccountInfo],
    feed_groups: &[Pubkey],
) -> ProgramResult {
    if feed_accounts.is_empty() {
        return Err(DoubleZeroError::FeedAccountRequired.into());
    }
    if feed_accounts.len() > MAX_USER_FEEDS {
        msg!(
            "the call names {} feeds; a user may hold at most {}",
            feed_accounts.len(),
            MAX_USER_FEEDS
        );
        return Err(DoubleZeroError::UserFeedLimitExceeded.into());
    }
    let feeds = load_feeds(
        program_id,
        &result.accesspass,
        &result.device.exchange_pk,
        feed_accounts,
        &[],
    )?;
    if let Some(group) = feed_groups
        .iter()
        .find(|group| !feeds.iter().any(|(_, feed)| feed.groups.contains(group)))
    {
        msg!("No feed in the call lists group {}", group);
        return Err(DoubleZeroError::GroupNotInFeed.into());
    }
    for (feed_key, feed) in &feeds {
        if !feed_groups.iter().any(|group| feed.groups.contains(group)) {
            msg!("Feed {} lists no group in the call", feed_key);
            return Err(DoubleZeroError::FeedListsNoGroup.into());
        }
        require_feed_admits(feed_key, feed)?;
        result.accesspass.try_take_feed_seat(feed_key)?;
        result.user.feed_pks.push(*feed_key);
    }
    Ok(())
}
