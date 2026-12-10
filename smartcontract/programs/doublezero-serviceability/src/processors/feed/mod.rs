pub mod activate;
pub mod create;
pub mod delete;
pub mod finalize_retirement;
pub mod halt;
pub mod resume;
pub mod retire;
pub mod update;

use crate::{
    authorize::{authorize, FEED_ADMIN_FLAGS},
    error::{DoubleZeroError, Validate},
    pda::{feed_name_seed, get_feed_name_index_pda},
    processors::validation::validate_program_account,
    seeds::{SEED_FEED_NAME, SEED_INDEX, SEED_PREFIX},
    serializer::{try_acc_close, try_acc_create, try_acc_write},
    state::{
        accesspass::AccessPass,
        accounttype::AccountType,
        bond_mirror::{stream_code_hash, BondMirror},
        feed::{Feed, FeedStatus},
        globalstate::GlobalState,
        index::Index,
        multicastgroup::MulticastGroup,
    },
};
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    msg,
    program_error::ProgramError,
    pubkey::Pubkey,
};

/// Take the next `count` accounts as the multicast groups that a feed instruction adds or removes.
pub(crate) fn next_group_accounts<'a, 'b: 'a>(
    accounts_iter: &mut impl Iterator<Item = &'a AccountInfo<'b>>,
    count: u8,
) -> Result<Vec<&'a AccountInfo<'b>>, ProgramError> {
    (0..count)
        .map(|_| next_account_info(accounts_iter))
        .collect()
}

/// Find the Index account of the feed name `name` in `tail`, and return it with the rest of `tail`.
///
/// The account is optional. A client from before feeds claimed their names does not send it, and
/// the instruction then neither claims nor gives back a name, as before. The account is found by
/// its address rather than its place, so it can ride after the groups and the bond mirror, and it
/// is taken out of the rest so the Permission account is still what `authorize` reads next. The
/// account may appear once: a second copy is refused rather than dropped.
pub(crate) fn split_feed_name_index<'a, 'b: 'a>(
    program_id: &Pubkey,
    name: &str,
    tail: Vec<&'a AccountInfo<'b>>,
) -> Result<(Option<&'a AccountInfo<'b>>, Vec<&'a AccountInfo<'b>>), ProgramError> {
    let (key, _) = get_feed_name_index_pda(program_id, name);
    let (found, rest): (Vec<_>, Vec<_>) = tail.into_iter().partition(|account| account.key == &key);
    if found.len() > 1 {
        msg!(
            "Pass the Index account of the feed name {:?} once, not {} times",
            name,
            found.len()
        );
        return Err(DoubleZeroError::InvalidArgument.into());
    }
    Ok((found.into_iter().next(), rest))
}

/// Check that `index_account` is the Index account of the feed name `name`, and return its bump.
fn check_feed_name_index(
    program_id: &Pubkey,
    index_account: &AccountInfo,
    name: &str,
) -> Result<u8, ProgramError> {
    let (expected, bump_seed) = get_feed_name_index_pda(program_id, name);
    if index_account.key != &expected {
        msg!(
            "Pass the Index account of the feed name {:?}: {}",
            name,
            expected
        );
        return Err(DoubleZeroError::InvalidArgument.into());
    }
    Ok(bump_seed)
}

/// Refuse a feed name that another feed already claims, and return the bump of its Index account.
///
/// A program cannot read every feed to find a name, so each feed claims its name with an Index
/// account at an address derived from the name. A name is free when that account is empty.
pub(crate) fn check_feed_name_free(
    program_id: &Pubkey,
    index_account: &AccountInfo,
    name: &str,
) -> Result<u8, ProgramError> {
    let bump_seed = check_feed_name_index(program_id, index_account, name)?;
    if !index_account.data_is_empty() {
        msg!("Feed name {:?} is already taken", name);
        return Err(ProgramError::AccountAlreadyInitialized);
    }
    Ok(bump_seed)
}

/// Create the Index account that claims `name` for the feed. Call [`check_feed_name_free`] first.
pub(crate) fn claim_feed_name<'a>(
    program_id: &Pubkey,
    index_account: &AccountInfo<'a>,
    feed_key: &Pubkey,
    payer_account: &AccountInfo<'a>,
    system_program: &AccountInfo<'a>,
    name: &str,
    bump_seed: u8,
) -> ProgramResult {
    let index = Index {
        account_type: AccountType::Index,
        pk: *feed_key,
        entity_account_type: AccountType::Feed,
        key: name.to_ascii_lowercase(),
        bump_seed,
    };
    try_acc_create(
        &index,
        index_account,
        payer_account,
        system_program,
        program_id,
        &[
            SEED_PREFIX,
            SEED_INDEX,
            SEED_FEED_NAME,
            &feed_name_seed(name),
            &[bump_seed],
        ],
    )
}

/// Close the Index account that claims `name` for the feed, so another feed can take the name.
///
/// An empty account is left alone: a feed created before feeds claimed their names has none. An
/// account that claims the name for another feed is left alone too, because only a feed created
/// before the claim shares a name with another feed.
pub(crate) fn release_feed_name(
    program_id: &Pubkey,
    index_account: &AccountInfo,
    feed_key: &Pubkey,
    payer_account: &AccountInfo,
    name: &str,
) -> ProgramResult {
    check_feed_name_index(program_id, index_account, name)?;
    if index_account.data_is_empty() {
        return Ok(());
    }
    validate_program_account!(index_account, program_id, writable = true, "Index");
    if Index::try_from(index_account)?.pk != *feed_key {
        return Ok(());
    }
    try_acc_close(index_account, payer_account)
}

pub(crate) fn group_keys(group_accounts: &[&AccountInfo]) -> Vec<Pubkey> {
    group_accounts.iter().map(|account| *account.key).collect()
}

/// Add one to the feed count of each group. A feed must not list a private group, because a feed
/// seat would then add a user to a group that is for members only.
pub(crate) fn add_feed_to_groups(
    program_id: &Pubkey,
    group_accounts: &[&AccountInfo],
    payer_account: &AccountInfo,
    accounts: &[AccountInfo],
) -> ProgramResult {
    for account in group_accounts {
        validate_program_account!(*account, program_id, writable = true, "MulticastGroup");
        let mut group = MulticastGroup::try_from(*account)?;
        if group.private {
            msg!(
                "Multicast group {} is private, so a feed cannot list it",
                account.key
            );
            return Err(DoubleZeroError::PrivateGroupInFeed.into());
        }
        group.feed_count = group
            .feed_count
            .checked_add(1)
            .ok_or(ProgramError::ArithmeticOverflow)?;
        try_acc_write(&group, account, payer_account, accounts)?;
    }
    Ok(())
}

/// Subtract one from the feed count of each group.
pub(crate) fn remove_feed_from_groups(
    program_id: &Pubkey,
    group_accounts: &[&AccountInfo],
    payer_account: &AccountInfo,
    accounts: &[AccountInfo],
) -> ProgramResult {
    for account in group_accounts {
        if account.data_is_empty() {
            continue;
        }
        validate_program_account!(*account, program_id, writable = true, "MulticastGroup");
        let mut group = MulticastGroup::try_from(*account)?;
        group.feed_count = group
            .feed_count
            .checked_sub(1)
            .ok_or(ProgramError::ArithmeticOverflow)?;
        try_acc_write(&group, account, payer_account, accounts)?;
    }
    Ok(())
}

/// Check that every group a bonded feed lists is its builder's own: created on the feed's bond, or
/// assigned to the builder by an admin with no bond.
///
/// A seat on a feed lets its holder join every group the feed lists, so a feed the builder admits
/// with its own bond may list only its own groups. A group with no bond can only have been given to
/// the builder by an admin, since a builder creates groups on a bond. A group on another of the
/// builder's bonds is refused, because each bond backs one stream. Each group's account must be
/// among `group_accounts`, in any order.
pub(crate) fn check_groups_on_bond(
    program_id: &Pubkey,
    builder: &Pubkey,
    bond_ref: &Pubkey,
    groups: &[Pubkey],
    group_accounts: &[&AccountInfo],
) -> ProgramResult {
    for group_key in groups {
        let Some(account) = group_accounts.iter().find(|a| a.key == group_key) else {
            msg!(
                "Multicast group {} has no account in the instruction",
                group_key
            );
            return Err(DoubleZeroError::GroupNotOnBond.into());
        };
        if account.owner != program_id {
            msg!(
                "Multicast group {} is not a serviceability account",
                group_key
            );
            return Err(DoubleZeroError::GroupNotOnBond.into());
        }
        let group =
            MulticastGroup::try_from(*account).map_err(|_| DoubleZeroError::GroupNotOnBond)?;
        let on_this_bond = group.bond_ref == *bond_ref || group.bond_ref == Pubkey::default();
        if group.owner != *builder || !on_this_bond {
            msg!(
                "Multicast group {} is owned by {} on bond {}, not by {} on bond {}",
                group_key,
                group.owner,
                group.bond_ref,
                builder,
                bond_ref
            );
            return Err(DoubleZeroError::GroupNotOnBond.into());
        }
    }
    Ok(())
}

/// Check that the feed is on the access pass and serves the metro of the device.
pub fn check_feed_on_pass_and_metro(
    program_id: &Pubkey,
    accesspass: &AccessPass,
    device_exchange: &Pubkey,
    feed_account: &AccountInfo,
) -> ProgramResult {
    if feed_account.owner != program_id {
        return Err(DoubleZeroError::InvalidAccountOwner.into());
    }
    let feed = Feed::try_from(feed_account)?;

    if !accesspass
        .feed_seats()
        .iter()
        .any(|s| s.feed_key == *feed_account.key)
    {
        msg!(
            "Feed {} is not provisioned on the access pass",
            feed_account.key
        );
        return Err(DoubleZeroError::FeedNotOnAccessPass.into());
    }

    if feed.exchange != *device_exchange {
        msg!(
            "Device exchange {} not served by feed {} (serves {})",
            device_exchange,
            feed_account.key,
            feed.exchange
        );
        return Err(DoubleZeroError::MetroMismatch.into());
    }

    Ok(())
}

/// Reject a feed that is not publishing, before a seat is spent on it.
///
/// This is the whole enforcement of feed lifecycle on the subscriber side. A feed that is pending
/// conformance, halted by its builder, or retired stops admitting subscribers the moment its
/// status changes, so retirement and slashing need no sweep over the access passes that already
/// carry a seat for it.
///
/// `Retiring` admits, and that is the point of the state. RFC-29 gives seat holders thirty days
/// notice *before publication stops*, so a feed serves its existing holders throughout. Refusing
/// here would lock out anyone who reconnects on the first day of the notice, which would leave the
/// notice protecting only the population that cannot come back. A new seat is refused instead
/// where seats are provisioned, so nobody buys into a feed that is closing.
///
/// Call this where a seat is spent, never from the shared coverage check: `unsubscribe_feed` runs
/// through that too, and gating there would leave a user holding a seat on a retired feed with no
/// way to release it.
pub fn require_feed_admits(feed_key: &Pubkey, feed: &Feed) -> Result<(), DoubleZeroError> {
    if !matches!(feed.status, FeedStatus::Active | FeedStatus::Retiring) {
        msg!(
            "Feed {} is {}, so it admits no subscribers",
            feed_key,
            feed.status
        );
        return Err(DoubleZeroError::FeedNotActive);
    }
    Ok(())
}

/// Whether `payer` may change this feed's lifecycle.
///
/// Two ways in, for different reasons. The feed's own builder, because RFC-29 makes halt the
/// builder's lever and a builder that cannot halt its own feed cannot rotate its upstream source.
/// A `FEED_AUTHORITY` or `FOUNDATION` key, because a feed whose builder has gone quiet must still
/// be stoppable, and every other feed instruction already authorizes that way.
///
/// A catalog feed has no builder, so only the second way applies to it. The default pubkey is not
/// a signer anyone can produce, but the check is explicit rather than relying on that.
pub fn require_feed_writer<'a, 'b: 'a, I>(
    program_id: &Pubkey,
    accounts_iter: &mut I,
    payer: &Pubkey,
    globalstate: &GlobalState,
    feed: &Feed,
) -> ProgramResult
where
    I: Iterator<Item = &'a AccountInfo<'b>>,
{
    if feed.builder != Pubkey::default() && &feed.builder == payer {
        return Ok(());
    }

    authorize(
        program_id,
        accounts_iter,
        payer,
        globalstate,
        FEED_ADMIN_FLAGS,
    )
}

/// Whether the bond behind `feed` still covers the rate it publishes at.
///
/// The feed must be the mirror's first feed, or its code must match the stream the bond backs.
/// The first feed passes whatever the stream is. An old mirror can take another code as its
/// stream after that feed was made. The caller has checked that the program owns the feed, and
/// `CreateFeed` made it at its own address, so `feed_key` is the feed's address. The tier is
/// checked too, because a mirror can be corrected downward while a feed sits halted.
pub fn require_bond_still_covers(
    program_id: &Pubkey,
    mirror_account: &AccountInfo,
    feed_key: &Pubkey,
    feed: &Feed,
) -> Result<(), DoubleZeroError> {
    if mirror_account.data_is_empty() || mirror_account.owner != program_id {
        msg!("No bond mirror written for bond {}", feed.bond_ref);
        return Err(DoubleZeroError::BondMirrorMissing);
    }

    let mirror =
        BondMirror::try_from(mirror_account).map_err(|_| DoubleZeroError::InvalidAccountType)?;
    mirror.validate()?;

    if mirror.bond_ref != feed.bond_ref || mirror.builder != feed.builder {
        msg!("Bond mirror names a different bond or builder");
        return Err(DoubleZeroError::InvalidArgument);
    }
    // The mirror's first feed always passes. An old mirror may take another code as its stream
    // after that feed was made.
    let on_stream =
        mirror.feed_key == *feed_key || mirror.stream_code_hash == stream_code_hash(&feed.code);
    if !on_stream {
        msg!("Bond mirror backs another stream");
        return Err(DoubleZeroError::FeedNotOnBondStream);
    }

    if !mirror.tier.covers(feed.committed_rate_bits_per_sec) {
        msg!(
            "Tier {} covers up to {} bits/sec, feed commits to {}",
            mirror.tier,
            mirror.tier.max_rate_bits_per_sec(),
            feed.committed_rate_bits_per_sec
        );
        return Err(DoubleZeroError::BondDoesNotCoverRate);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every status, because no instruction writes `Pending` any more: a `Pending` dropped from the
    // match would pass every test that drives real instructions.
    #[test]
    fn test_only_an_active_or_retiring_feed_admits() {
        for (status, admits) in [
            (FeedStatus::Pending, false),
            (FeedStatus::Active, true),
            (FeedStatus::Halted, false),
            (FeedStatus::Retiring, true),
            (FeedStatus::Retired, false),
        ] {
            let feed = Feed {
                status,
                ..Feed::default()
            };
            assert_eq!(
                require_feed_admits(&Pubkey::new_unique(), &feed).is_ok(),
                admits,
                "{status:?}"
            );
        }
    }
}
