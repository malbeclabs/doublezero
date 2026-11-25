use crate::{
    authorize::{authorize, feed_authority_role},
    error::DoubleZeroError,
    pda::get_accesspass_pda,
    serializer::try_acc_write,
    state::{
        accesspass::{AccessPass, AccessPassType, FeedSeat},
        feed::{Feed, FeedStatus},
        globalstate::GlobalState,
        permission::permission_flags,
    },
};
use borsh::{BorshDeserialize, BorshSerialize};
use borsh_incremental::BorshDeserializeIncremental;
use shank::ShankType;
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    clock::Clock,
    entrypoint::ProgramResult,
    msg,
    program_error::ProgramError,
    pubkey::Pubkey,
    sysvar::Sysvar,
};
use std::net::Ipv4Addr;

/// Upper bound on the number of feed seats provisioned in a single call. Bounds the AccessPass
/// account growth and the duplicate scan below; mirrors the catalog-side feed limits.
pub const MAX_ACCESS_PASS_FEEDS: usize = 64;

/// Per-feed provisioning input paired by position with the passed `Feed` accounts. The `feed_key`
/// is read from the account (not duplicated here) and `current_users` is maintained server-side,
/// so the caller supplies each feed's billing state: the current cap, the future cap, the
/// anniversary day, and the window/termination boundaries (see [`FeedSeat`]). The granter computes
/// `window_end` / `terminates_at` with anniversary clamping and passes them.
#[derive(BorshSerialize, BorshDeserialize, Debug, PartialEq, Clone)]
pub struct FeedSeatConfig {
    pub max_users: u8,
    pub max_future_users: u8,
    pub anniversary_day: u8,
    pub window_end: i64,
    pub terminates_at: i64,
}

/// Provision the feed_keys (SKU seats) onto an EdgeSeat access pass. The provisioning actor is the
/// oracle, authorized via its `ACCESS_PASS_ADMIN` Permission — not the deprecated `feed_authority`
/// slot. `current_users` is preserved for feeds already present on the pass; caps come from the
/// caller (seeded from the coupon).
///
/// Each entry in `feeds` is paired by position with a `Feed` account (see
/// `process_set_access_pass_feeds` for the account layout).
#[derive(BorshSerialize, BorshDeserializeIncremental, Debug, PartialEq, Clone, ShankType)]
pub struct SetAccessPassFeedsArgs {
    #[incremental(default = Ipv4Addr::UNSPECIFIED)]
    #[idl_type("[u8; 4]")]
    pub client_ip: Ipv4Addr,
    pub user_payer: Pubkey,
    pub feeds: Vec<FeedSeatConfig>,
}

pub fn process_set_access_pass_feeds(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    value: &SetAccessPassFeedsArgs,
) -> ProgramResult {
    if value.feeds.len() > MAX_ACCESS_PASS_FEEDS {
        msg!(
            "SetAccessPassFeeds accepts at most {} feeds, got {}",
            MAX_ACCESS_PASS_FEEDS,
            value.feeds.len()
        );
        return Err(DoubleZeroError::InvalidArgument.into());
    }

    let accounts_iter = &mut accounts.iter();

    // Account layout: [accesspass, globalstate, feed_0 .. feed_{N-1}, payer, system, (permission)].
    // The trailing [payer, system, permission] convention matches the sibling accesspass handlers.
    let accesspass_account = next_account_info(accounts_iter)?;
    let globalstate_account = next_account_info(accounts_iter)?;

    // One Feed account per requested seat, in the same order as `value.feeds`.
    let mut feed_accounts = Vec::with_capacity(value.feeds.len());
    for _ in 0..value.feeds.len() {
        feed_accounts.push(next_account_info(accounts_iter)?);
    }

    let payer_account = next_account_info(accounts_iter)?;
    let _system_program = next_account_info(accounts_iter)?;

    let mut accesspass = load_edgeseat_pass_for_feed_change(
        program_id,
        accesspass_account,
        globalstate_account,
        payer_account,
        accounts_iter,
        &value.client_ip,
        &value.user_payer,
    )?;
    let prior_seats = accesspass.feed_seats().to_vec();

    // Current on-chain time, used to reject billing windows that have already elapsed. Read via the
    // Clock syscall (no account to pass); the granter is trusted, so this is a sanity floor rather
    // than the authoritative timing (the oracle drives the actual flip/removal).
    let now = Clock::get()?.unix_timestamp;

    // Validate each referenced Feed and preserve live counts. Feeds are not reference-counted, so
    // this only reads the Feed accounts (to bind feed_key and confirm the feed exists) and never
    // writes them; dropping a feed from a pass needs nothing here.
    let mut new_seats: Vec<FeedSeat> = Vec::with_capacity(value.feeds.len());
    for (config, feed_account) in value.feeds.iter().zip(feed_accounts.iter()) {
        // Reject a feed_key listed more than once: it would write duplicate seats.
        if new_seats.iter().any(|s| s.feed_key == *feed_account.key) {
            msg!(
                "Duplicate feed_key in SetAccessPassFeeds: {}",
                feed_account.key
            );
            return Err(DoubleZeroError::InvalidArgument.into());
        }
        new_seats.push(build_feed_seat(
            program_id,
            config,
            feed_account,
            &prior_seats,
            now,
        )?);
    }

    accesspass.accesspass_type = AccessPassType::EdgeSeat(new_seats);
    try_acc_write(&accesspass, accesspass_account, payer_account, accounts)?;

    msg!("Set {} feed(s) on access pass", value.feeds.len());

    Ok(())
}

/// Checks the accounts shared by the instructions that change the feed seats of a pass, authorizes
/// the payer, and returns the pass.
///
/// The pass must be an existing EdgeSeat pass at the PDA of `(client_ip, user_payer)`. The payer
/// needs `ACCESS_PASS_ADMIN`, and the feed authority may change only the passes it owns, as in
/// `SetAccessPass`, `SetAccessPassFlags` and `CloseAccessPass`. `accounts_iter` must be positioned
/// at the optional trailing Permission account.
pub(crate) fn load_edgeseat_pass_for_feed_change<'a, 'b>(
    program_id: &Pubkey,
    accesspass_account: &AccountInfo<'a>,
    globalstate_account: &AccountInfo<'a>,
    payer_account: &AccountInfo<'a>,
    accounts_iter: &mut std::slice::Iter<'b, AccountInfo<'a>>,
    client_ip: &Ipv4Addr,
    user_payer: &Pubkey,
) -> Result<AccessPass, ProgramError> {
    assert!(payer_account.is_signer, "Payer must be a signer");
    assert_eq!(
        accesspass_account.owner, program_id,
        "Invalid AccessPass Account Owner"
    );
    assert_eq!(
        globalstate_account.owner, program_id,
        "Invalid GlobalState Account Owner"
    );
    assert!(
        accesspass_account.is_writable,
        "AccessPass Account is not writable"
    );

    let (expected_pda, _) = get_accesspass_pda(program_id, client_ip, user_payer);
    assert_eq!(
        accesspass_account.key, &expected_pda,
        "Invalid AccessPass PubKey"
    );

    // Provisioning actor authorized via ACCESS_PASS_ADMIN (Permission PDA or legacy fallback).
    let globalstate = GlobalState::load(program_id, globalstate_account)?;
    // Read before authorize() consumes it from the iterator.
    let feed_role = feed_authority_role(
        program_id,
        accounts_iter.clone().next(),
        payer_account.key,
        &globalstate,
    );
    authorize(
        program_id,
        accounts_iter,
        payer_account.key,
        &globalstate,
        permission_flags::ACCESS_PASS_ADMIN,
    )?;

    let accesspass = AccessPass::try_from(accesspass_account)?;

    if feed_role.limited_to_own_passes() && accesspass.owner != *payer_account.key {
        msg!("Feed authority can only change the feeds of access passes they own");
        return Err(DoubleZeroError::NotAllowed.into());
    }

    // Only EdgeSeat passes carry feed seats. Require the pass to already be EdgeSeat (the oracle
    // sets the type via SetAccessPass first) so these instructions can't silently convert a pass of
    // another type (e.g. SolanaValidator) into an EdgeSeat.
    if !matches!(accesspass.accesspass_type, AccessPassType::EdgeSeat(_)) {
        msg!("Changing feed seats requires an EdgeSeat access pass");
        return Err(DoubleZeroError::InvalidArgument.into());
    }

    Ok(accesspass)
}

/// Validates one requested seat against its `Feed` account and builds it. `prior_seats` are the
/// seats on the pass before the change: a feed already seated keeps its `current_users`, and only
/// a new seat is refused on a feed that is closing.
pub(crate) fn build_feed_seat(
    program_id: &Pubkey,
    config: &FeedSeatConfig,
    feed_account: &AccountInfo,
    prior_seats: &[FeedSeat],
    now: i64,
) -> Result<FeedSeat, ProgramError> {
    assert_eq!(feed_account.owner, program_id, "Invalid Feed Account Owner");
    let feed_key = *feed_account.key;

    // Confirm the account really is a Feed (owner checked above, discriminator here).
    let feed = Feed::try_from(feed_account)?;

    // No new seat on a feed that is closing. `require_feed_admits` lets a `Retiring` feed keep
    // serving the holders it already has, which is what the notice is for; selling a seat into
    // that window would hand someone thirty days of a service that is ending. A seat already on
    // the pass is untouched, so this refuses adding one rather than keeping one.
    if matches!(feed.status, FeedStatus::Retiring | FeedStatus::Retired)
        && !prior_seats.iter().any(|s| s.feed_key == feed_key)
    {
        msg!(
            "Feed {} is {}, so it takes no new seat",
            feed_key,
            feed.status
        );
        return Err(DoubleZeroError::FeedNotActive.into());
    }

    let current_users = prior_seats
        .iter()
        .find(|s| s.feed_key == feed_key)
        .map(|s| s.current_users)
        .unwrap_or(0);

    check_seat_caps(
        &feed_key,
        config.max_users,
        config.max_future_users,
        current_users,
    )?;

    // anniversary_day is a calendar day-of-month; the granter clamps to the shortest month.
    if !(1..=31).contains(&config.anniversary_day) {
        msg!(
            "anniversary_day {} out of range 1..=31 for feed {}",
            config.anniversary_day,
            feed_key
        );
        return Err(DoubleZeroError::FeedInvalidAnniversaryDay.into());
    }

    // window_end and terminates_at are absolute unix seconds. window_end must still be in the
    // future (the cap flip hasn't already elapsed) and no later than terminates_at; since
    // window_end > now and window_end <= terminates_at, terminates_at is future too. This
    // rejects unset (0), inverted, and already-elapsed windows in one check.
    if config.window_end <= now || config.window_end > config.terminates_at {
        msg!(
            "invalid billing window for feed {}: now {}, window_end {}, terminates_at {}",
            feed_key,
            now,
            config.window_end,
            config.terminates_at
        );
        return Err(DoubleZeroError::FeedInvalidBillingWindow.into());
    }

    Ok(FeedSeat {
        feed_key,
        max_users: config.max_users,
        max_future_users: config.max_future_users,
        current_users,
        anniversary_day: config.anniversary_day,
        window_end: config.window_end,
        terminates_at: config.terminates_at,
    })
}

/// Checks the caps of one seat. The current cap must admit at least one user and hold the live
/// count, and the future cap may not be below the current cap.
pub(crate) fn check_seat_caps(
    feed_key: &Pubkey,
    max_users: u8,
    max_future_users: u8,
    current_users: u8,
) -> ProgramResult {
    // A zero current cap admits no users, which is not a meaningful seat to provision.
    if max_users == 0 {
        msg!("max_users must be > 0 for feed {}", feed_key);
        return Err(DoubleZeroError::FeedMaxUsersZero.into());
    }

    // A re-provision must not set the current cap below the live count carried over from the
    // prior seat, or the seat would start over its cap.
    if max_users < current_users {
        msg!(
            "max_users {} below current_users {} for feed {}",
            max_users,
            current_users,
            feed_key
        );
        return Err(DoubleZeroError::FeedMaxUsersBelowCurrentUsers.into());
    }

    // For now the future cap may only grow (or hold) relative to the current cap. Shrinking it
    // would force a decision about which live users to drop when the cap flips at window_end,
    // which is unspecified; requiring max_future_users >= max_users keeps the flip a no-op for
    // existing users. (Stricter than #1907; revisit if attrition-based reduction is wanted.)
    if max_future_users < max_users {
        msg!(
            "max_future_users {} below max_users {} for feed {}",
            max_future_users,
            max_users,
            feed_key
        );
        return Err(DoubleZeroError::FeedMaxFutureUsersBelowMaxUsers.into());
    }

    Ok(())
}

/// The multicast user cap of an EdgeSeat pass: the sum of the current caps of its seats. A pass
/// holds at most `MAX_ACCESS_PASS_FEEDS` seats of at most 255 users each, so the sum fits a u16.
pub(crate) fn seat_cap_total(seats: &[FeedSeat]) -> u16 {
    seats.iter().map(|s| u16::from(s.max_users)).sum()
}
