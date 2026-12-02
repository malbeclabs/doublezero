use crate::{
    error::DoubleZeroError,
    processors::accesspass::set_feeds::{load_edgeseat_pass_for_feed_change, seat_cap_total},
    serializer::try_acc_write,
    state::accesspass::AccessPassType,
};
use borsh::{BorshDeserialize, BorshSerialize};
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    msg,
    pubkey::Pubkey,
};
use std::net::Ipv4Addr;

/// Removes the seat of one feed from an EdgeSeat access pass.
///
/// Decoded strictly. A short payload is refused instead of reading missing fields as defaults.
#[derive(BorshSerialize, BorshDeserialize, Debug, PartialEq, Clone)]
pub struct RemoveAccessPassFeedArgs {
    pub client_ip: Ipv4Addr,
    pub user_payer: Pubkey,
    pub feed_key: Pubkey,
}

impl TryFrom<&[u8]> for RemoveAccessPassFeedArgs {
    type Error = DoubleZeroError;

    fn try_from(mut value: &[u8]) -> Result<Self, DoubleZeroError> {
        RemoveAccessPassFeedArgs::deserialize(&mut value)
            .map_err(|_| DoubleZeroError::InvalidArgument)
    }
}

/// Removes one feed seat and keeps every other seat on the pass as it is.
///
/// The feed is named by its key, not passed as an account, so a seat can be removed after its
/// `Feed` account is gone. The program reads no dates, so a seat whose window has passed never
/// blocks the removal. As with `SetAccessPassFeeds`, a seat is removed even while users hold it.
/// Those users keep the feed and their place in the pass's live count until `UnsubscribeFeed` or
/// `DeleteUser` releases them. The program sets the multicast user cap of the pass to the sum of the
/// caps of the seats that stay.
///
/// Account layout: `[accesspass, globalstate, payer, system, (permission)]`.
pub fn process_remove_access_pass_feed(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    value: &RemoveAccessPassFeedArgs,
) -> ProgramResult {
    let accounts_iter = &mut accounts.iter();

    let accesspass_account = next_account_info(accounts_iter)?;
    let globalstate_account = next_account_info(accounts_iter)?;
    let payer_account = next_account_info(accounts_iter)?;
    let _system_program = next_account_info(accounts_iter)?;

    #[cfg(test)]
    msg!("process_remove_access_pass_feed({:?})", value);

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

    let before = seats.len();
    seats.retain(|s| s.feed_key != value.feed_key);
    if seats.len() == before {
        msg!("Feed {} is not on the access pass", value.feed_key);
        return Err(DoubleZeroError::FeedNotOnAccessPass.into());
    }

    accesspass.max_public_multicast_users = seat_cap_total(&seats);
    accesspass.accesspass_type = AccessPassType::EdgeSeat(seats);
    try_acc_write(&accesspass, accesspass_account, payer_account, accounts)?;

    msg!("Removed feed {} from access pass", value.feed_key);

    Ok(())
}
