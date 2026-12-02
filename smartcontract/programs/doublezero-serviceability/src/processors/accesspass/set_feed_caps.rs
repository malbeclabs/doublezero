use crate::{
    error::DoubleZeroError,
    processors::accesspass::set_feeds::{
        check_seat_caps, load_edgeseat_pass_for_feed_change, seat_cap_total,
    },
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

/// Changes the caps of one feed seat on an EdgeSeat access pass.
///
/// Decoded strictly. A short payload is refused instead of reading missing fields as defaults.
#[derive(BorshSerialize, BorshDeserialize, Debug, PartialEq, Clone)]
pub struct SetAccessPassFeedCapsArgs {
    pub client_ip: Ipv4Addr,
    pub user_payer: Pubkey,
    pub feed_key: Pubkey,
    pub max_users: u8,
    pub max_future_users: u8,
}

impl TryFrom<&[u8]> for SetAccessPassFeedCapsArgs {
    type Error = DoubleZeroError;

    fn try_from(mut value: &[u8]) -> Result<Self, DoubleZeroError> {
        SetAccessPassFeedCapsArgs::deserialize(&mut value)
            .map_err(|_| DoubleZeroError::InvalidArgument)
    }
}

/// Sets the current and future caps of one seat, and keeps its live count, its anniversary day and
/// its dates. Every other seat stays as it is. The program sets the multicast user cap of the pass
/// to the sum of the seat caps.
///
/// The feed is named by its key, not passed as an account, because the seat is already on the
/// pass. The caps follow the same rules as `SetAccessPassFeeds`.
///
/// Account layout: `[accesspass, globalstate, payer, system, (permission)]`.
pub fn process_set_access_pass_feed_caps(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    value: &SetAccessPassFeedCapsArgs,
) -> ProgramResult {
    let accounts_iter = &mut accounts.iter();

    let accesspass_account = next_account_info(accounts_iter)?;
    let globalstate_account = next_account_info(accounts_iter)?;
    let payer_account = next_account_info(accounts_iter)?;
    let _system_program = next_account_info(accounts_iter)?;

    #[cfg(test)]
    msg!("process_set_access_pass_feed_caps({:?})", value);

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

    let Some(seat) = seats.iter_mut().find(|s| s.feed_key == value.feed_key) else {
        msg!("Feed {} is not on the access pass", value.feed_key);
        return Err(DoubleZeroError::FeedNotOnAccessPass.into());
    };
    check_seat_caps(
        &value.feed_key,
        value.max_users,
        value.max_future_users,
        seat.current_users,
    )?;
    seat.max_users = value.max_users;
    seat.max_future_users = value.max_future_users;

    accesspass.max_public_multicast_users = seat_cap_total(&seats);
    accesspass.accesspass_type = AccessPassType::EdgeSeat(seats);
    try_acc_write(&accesspass, accesspass_account, payer_account, accounts)?;

    msg!(
        "Set the caps of feed {} to {} and {}",
        value.feed_key,
        value.max_users,
        value.max_future_users
    );

    Ok(())
}
