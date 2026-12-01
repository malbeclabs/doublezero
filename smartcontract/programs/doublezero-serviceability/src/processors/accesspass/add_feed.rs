use crate::{
    error::DoubleZeroError,
    processors::accesspass::set_feeds::{
        build_feed_seat, load_edgeseat_pass_for_feed_change, FeedSeatConfig, MAX_ACCESS_PASS_FEEDS,
    },
    serializer::try_acc_write,
    state::accesspass::AccessPassType,
};
use borsh::{BorshDeserialize, BorshSerialize};
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    clock::Clock,
    entrypoint::ProgramResult,
    msg,
    pubkey::Pubkey,
    sysvar::Sysvar,
};
use std::net::Ipv4Addr;

/// Adds one feed seat to an EdgeSeat access pass, or replaces the seat of a feed the pass already
/// holds.
///
/// Decoded strictly. A short payload is refused instead of reading missing fields as defaults.
#[derive(BorshSerialize, BorshDeserialize, Debug, PartialEq, Clone)]
pub struct AddAccessPassFeedArgs {
    pub client_ip: Ipv4Addr,
    pub user_payer: Pubkey,
    pub seat: FeedSeatConfig,
}

impl TryFrom<&[u8]> for AddAccessPassFeedArgs {
    type Error = DoubleZeroError;

    fn try_from(mut value: &[u8]) -> Result<Self, DoubleZeroError> {
        AddAccessPassFeedArgs::deserialize(&mut value).map_err(|_| DoubleZeroError::InvalidArgument)
    }
}

/// Writes one feed seat and keeps every other seat on the pass as it is. Unlike
/// `SetAccessPassFeeds`, the caller does not resend the other seats, so a seat whose window has
/// passed cannot block the change.
///
/// Account layout: `[accesspass, globalstate, feed, payer, system, (permission)]`.
pub fn process_add_access_pass_feed(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    value: &AddAccessPassFeedArgs,
) -> ProgramResult {
    let accounts_iter = &mut accounts.iter();

    let accesspass_account = next_account_info(accounts_iter)?;
    let globalstate_account = next_account_info(accounts_iter)?;
    let feed_account = next_account_info(accounts_iter)?;
    let payer_account = next_account_info(accounts_iter)?;
    let _system_program = next_account_info(accounts_iter)?;

    #[cfg(test)]
    msg!("process_add_access_pass_feed({:?})", value);

    let mut accesspass = load_edgeseat_pass_for_feed_change(
        program_id,
        accesspass_account,
        globalstate_account,
        payer_account,
        accounts_iter,
        &value.client_ip,
        &value.user_payer,
    )?;
    let mut seats = accesspass.feed_seats().to_vec();

    let now = Clock::get()?.unix_timestamp;
    let seat = build_feed_seat(program_id, &value.seat, feed_account, &seats, now)?;

    if let Some(existing) = seats.iter_mut().find(|s| s.feed_key == seat.feed_key) {
        *existing = seat;
        msg!(
            "Changed the seat of feed {} on access pass",
            feed_account.key
        );
    } else {
        if seats.len() >= MAX_ACCESS_PASS_FEEDS {
            msg!(
                "An access pass holds at most {} feeds",
                MAX_ACCESS_PASS_FEEDS
            );
            return Err(DoubleZeroError::InvalidArgument.into());
        }
        seats.push(seat);
        msg!("Added feed {} to access pass", feed_account.key);
    }

    accesspass.accesspass_type = AccessPassType::EdgeSeat(seats);
    try_acc_write(&accesspass, accesspass_account, payer_account, accounts)?;

    Ok(())
}
