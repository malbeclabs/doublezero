use crate::{
    authorize::{authorize, FEED_ADMIN_FLAGS},
    error::DoubleZeroError,
    processors::feed::{
        add_feed_to_groups, check_feed_name_free, check_groups_on_bond, claim_feed_name,
        create::{validate_feed_groups, validate_feed_name},
        group_keys, next_group_accounts, release_feed_name, remove_feed_from_groups,
        split_feed_name_index,
    },
    serializer::try_acc_write,
    state::{
        feature_flags::{is_feature_enabled, FeatureFlag},
        feed::{Feed, FeedChain, FeedStatus},
        globalstate::GlobalState,
        index::Index,
    },
};
use borsh::BorshSerialize;
use borsh_incremental::BorshDeserializeIncremental;
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    msg,
    pubkey::Pubkey,
};

/// `code` and `exchange` are the PDA seeds and therefore immutable; `name`, the group set, and
/// the chain are mutable.
///
/// A name change takes the Index account of the feed's current name and the Index account of the
/// new name, after the groups. The feed claims the new name and gives back the current one. When
/// the two names are the same without ASCII case, they share one Index account, and the feed
/// claims the name if it has no claim yet. That is how a feed created before feeds claimed their
/// names gets its claim. The accounts are optional, so an older client still renames a feed, but
/// a rename to another name takes both accounts or neither.
#[derive(BorshSerialize, BorshDeserializeIncremental, PartialEq, Debug, Clone, Default)]
pub struct FeedUpdateArgs {
    pub name: Option<String>,
    /// The number of groups the feed adds. Their accounts follow the system program.
    pub added_group_count: u8,
    /// The number of groups the feed removes. Their accounts follow the added groups.
    pub removed_group_count: u8,
    /// The hash of the feed's groups as the caller read them. A group change fails when the feed's
    /// groups changed since then.
    pub expected_groups_hash: [u8; 32],
    #[incremental(default = None)]
    pub feed_chain: Option<FeedChain>,
    /// The feed's name as the caller read it. When set, the update fails if the feed's name
    /// changed since then, so a stale caller cannot undo a newer rename.
    #[incremental(default = None)]
    pub expected_name: Option<String>,
}

pub fn process_update_feed(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    value: &FeedUpdateArgs,
) -> ProgramResult {
    if value == &FeedUpdateArgs::default() {
        msg!("UpdateFeed with no fields set");
        return Err(DoubleZeroError::InvalidArgument.into());
    }

    let accounts_iter = &mut accounts.iter();

    let feed_account = next_account_info(accounts_iter)?;
    let globalstate_account = next_account_info(accounts_iter)?;
    let payer_account = next_account_info(accounts_iter)?;
    let system_program = next_account_info(accounts_iter)?;
    let added_accounts = next_group_accounts(accounts_iter, value.added_group_count)?;
    let removed_accounts = next_group_accounts(accounts_iter, value.removed_group_count)?;
    let added = group_keys(&added_accounts);
    let removed = group_keys(&removed_accounts);

    assert!(payer_account.is_signer, "Payer must be a signer");
    assert_eq!(feed_account.owner, program_id, "Invalid PDA Account Owner");
    assert_eq!(
        globalstate_account.owner, program_id,
        "Invalid GlobalState Account Owner"
    );
    assert!(feed_account.is_writable, "PDA Account is not writable");

    let globalstate = GlobalState::load(program_id, globalstate_account)?;
    let mut feed = Feed::try_from(feed_account)?;

    // The Index accounts of the current and the new name, found by address. Optional for older
    // clients. Two names that differ only in ASCII case share one account.
    let tail: Vec<&AccountInfo> = accounts_iter.collect();
    let (current_index_account, new_index_account, authorize_candidates) = match &value.name {
        Some(name) if !feed.name.eq_ignore_ascii_case(name) => {
            let (current, rest) = split_feed_name_index(program_id, &feed.name, tail)?;
            let (new, rest) = split_feed_name_index(program_id, name, rest)?;
            // One account alone would claim the new name and keep the old claim, or give back the
            // old name and claim nothing.
            if current.is_some() != new.is_some() {
                msg!("A rename takes the Index accounts of both the current and the new name, or neither");
                return Err(DoubleZeroError::InvalidArgument.into());
            }
            (current, new, rest)
        }
        Some(name) => {
            let (same, rest) = split_feed_name_index(program_id, name, tail)?;
            (None, same, rest)
        }
        None => (None, None, tail),
    };

    // A bonded feed's own builder may rename it and add groups, held to the same rule as at
    // create: every group it adds must be the builder's own. It may not remove one: a subscriber's
    // leave drops only the groups the feed lists then, so a removed group would stay with every
    // subscriber who leaves after it. Anyone else needs the catalog permission, as before.
    let builder_signs = feed.builder != Pubkey::default()
        && &feed.builder == payer_account.key
        && is_feature_enabled(globalstate.feature_flags, FeatureFlag::AllowBondedFeeds);
    if builder_signs {
        if value.feed_chain.is_some() {
            msg!("A feed's builder cannot set its chain");
            return Err(DoubleZeroError::NotAllowed.into());
        }
        if matches!(feed.status, FeedStatus::Retiring | FeedStatus::Retired) {
            msg!("A retiring or retired feed's groups cannot change");
            return Err(DoubleZeroError::NotAllowed.into());
        }
        if !removed.is_empty() {
            msg!("A feed's builder can add groups but not remove them");
            return Err(DoubleZeroError::NotAllowed.into());
        }
        check_groups_on_bond(
            program_id,
            &feed.builder,
            &feed.bond_ref,
            &added,
            &added_accounts,
        )?;
        // As at create, the builder path is new, so no older client depends on renaming without
        // the Index accounts. The pair check above makes one account imply the other.
        if value.name.is_some() && new_index_account.is_none() {
            msg!("A builder's rename must pass the Index accounts of the current and the new name");
            return Err(DoubleZeroError::FeedNameClaimMissing.into());
        }
    } else {
        authorize(
            program_id,
            &mut authorize_candidates.into_iter(),
            payer_account.key,
            &globalstate,
            FEED_ADMIN_FLAGS,
        )?;
    }

    if let Some(ref name) = value.name {
        validate_feed_name(name)?;
    }
    if let Some(expected_name) = &value.expected_name {
        if &feed.name != expected_name {
            msg!(
                "Feed {} is named {:?}, not {:?}. Read the feed again",
                feed_account.key,
                feed.name,
                expected_name
            );
            return Err(DoubleZeroError::InvalidArgument.into());
        }
    }
    if (!added.is_empty() || !removed.is_empty())
        && value.expected_groups_hash != Feed::groups_hash(&feed.groups)
    {
        msg!(
            "Feed {} changed its groups after the caller read them. Read the feed again",
            feed_account.key
        );
        return Err(DoubleZeroError::FeedGroupsChanged.into());
    }
    for (i, group) in removed.iter().enumerate() {
        if removed[..i].contains(group) {
            msg!("Group {} is removed twice", group);
            return Err(DoubleZeroError::InvalidArgument.into());
        }
        if !feed.groups.contains(group) {
            msg!("Feed does not list group {}", group);
            return Err(DoubleZeroError::InvalidArgument.into());
        }
    }
    if let Some(group) = added.iter().find(|group| feed.groups.contains(group)) {
        msg!("Feed already lists group {}", group);
        return Err(DoubleZeroError::InvalidArgument.into());
    }
    if !added.is_empty() || !removed.is_empty() {
        feed.groups.retain(|group| !removed.contains(group));
        feed.groups.extend(&added);
        validate_feed_groups(&feed.groups)?;
    }

    let read_name = feed.name.clone();
    if let Some(name) = &value.name {
        rename_feed(
            program_id,
            &mut feed,
            feed_account.key,
            name,
            new_index_account,
            payer_account,
            system_program,
        )?;
    }
    if let Some(feed_chain) = value.feed_chain {
        // The rewards process uses the chain or the builder of a feed to find who gets the
        // rewards. A feed with both would not show clearly who gets them.
        if feed.builder != Pubkey::default() && feed_chain != FeedChain::Unspecified {
            msg!("Bonded feed must not name a chain");
            return Err(DoubleZeroError::InvalidArgument.into());
        }
        feed.feed_chain = feed_chain;
    }

    try_acc_write(&feed, feed_account, payer_account, accounts)?;
    remove_feed_from_groups(program_id, &removed_accounts, payer_account, accounts)?;
    add_feed_to_groups(program_id, &added_accounts, payer_account, accounts)?;
    // Give back the old name last. The release moves lamports by hand, and the runtime refuses a
    // later call to the system program, such as the one that grows an account, after that.
    if let Some(current_index_account) = current_index_account {
        release_feed_name(
            program_id,
            current_index_account,
            feed_account.key,
            payer_account,
            &read_name,
        )?;
    }

    msg!("Updated feed: {}", feed_account.key);

    Ok(())
}

/// Give the feed the name `name`, and claim the name when the caller sent its Index account. The
/// caller gives back the old name.
fn rename_feed<'a>(
    program_id: &Pubkey,
    feed: &mut Feed,
    feed_key: &Pubkey,
    name: &str,
    new_index_account: Option<&AccountInfo<'a>>,
    payer_account: &AccountInfo<'a>,
    system_program: &AccountInfo<'a>,
) -> ProgramResult {
    if let Some(new_index_account) = new_index_account {
        let keeps_name = feed.name.eq_ignore_ascii_case(name);
        let claimed_here = keeps_name
            && !new_index_account.data_is_empty()
            && new_index_account.owner == program_id
            && Index::try_from(new_index_account)?.pk == *feed_key;
        // A feed that keeps its name and already holds the claim has nothing to claim.
        if !claimed_here {
            let bump_seed = check_feed_name_free(program_id, new_index_account, name)?;
            claim_feed_name(
                program_id,
                new_index_account,
                feed_key,
                payer_account,
                system_program,
                name,
                bump_seed,
            )?;
        }
    }
    feed.name = name.to_string();
    Ok(())
}
