use crate::{
    error::DoubleZeroError,
    processors::feed::{release_feed_name, split_feed_name_index},
    serializer::try_acc_write,
    state::feed::{Feed, FeedStatus},
};
use borsh::BorshSerialize;
use borsh_incremental::BorshDeserializeIncremental;
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    clock::Clock,
    entrypoint::ProgramResult,
    msg,
    pubkey::Pubkey,
    sysvar::Sysvar,
};

#[derive(BorshSerialize, BorshDeserializeIncremental, PartialEq, Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FeedFinalizeRetirementArgs {}

/// Move a feed from `Retiring` to `Retired` once its notice has elapsed.
///
/// Permissionless, unlike every other feed instruction. The outcome is fixed the moment retirement
/// starts: the clock decides, and this instruction can only agree with it. Requiring an authority
/// would add a way for a feed to sit in `Retiring` forever because whoever held the key stopped
/// caring, and a seat holder given a date deserves the date rather than someone's attention.
///
/// A retired feed gives its name back, because a bonded feed cannot be deleted and would hold the
/// name forever. The Index account of the name follows the system program and is optional, so an
/// older client still finalizes. Its rent goes to the feed's builder, who paid it at create, so
/// the builder's account follows the Index account. A catalog feed has no builder, and its rent
/// goes to the payer, as `DeleteFeed` does.
pub fn process_finalize_feed_retirement(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    _value: &FeedFinalizeRetirementArgs,
) -> ProgramResult {
    let accounts_iter = &mut accounts.iter();

    let feed_account = next_account_info(accounts_iter)?;
    let payer_account = next_account_info(accounts_iter)?;
    let _system_program = next_account_info(accounts_iter)?;

    assert!(payer_account.is_signer, "Payer must be a signer");
    assert_eq!(feed_account.owner, program_id, "Invalid PDA Account Owner");
    assert!(feed_account.is_writable, "PDA Account is not writable");

    let mut feed = Feed::try_from(feed_account)?;
    let (name_index_account, rest) =
        split_feed_name_index(program_id, &feed.name, accounts_iter.collect())?;

    if feed.status != FeedStatus::Retiring {
        msg!(
            "Feed {} is {}, so it has no retirement to finish",
            feed_account.key,
            feed.status
        );
        return Err(DoubleZeroError::FeedNotRetiring.into());
    }

    let now = Clock::get()?.unix_timestamp;
    if now < feed.retires_at {
        msg!(
            "Feed {} retires at {}, and it is {}",
            feed_account.key,
            feed.retires_at,
            now
        );
        return Err(DoubleZeroError::RetirementNoticeNotElapsed.into());
    }

    feed.status = FeedStatus::Retired;
    try_acc_write(&feed, feed_account, payer_account, accounts)?;

    // Give the name back last: the close moves lamports by hand, which must follow every system
    // program call in the instruction.
    if let Some(name_index_account) = name_index_account {
        let rent_receiver =
            if feed.builder == Pubkey::default() || payer_account.key == &feed.builder {
                payer_account
            } else {
                rest.into_iter()
                    .find(|account| account.key == &feed.builder)
                    .ok_or_else(|| {
                        msg!(
                            "Pass the account of builder {} to receive the rent of the name claim",
                            feed.builder
                        );
                        DoubleZeroError::InvalidArgument
                    })?
            };
        release_feed_name(
            program_id,
            name_index_account,
            feed_account.key,
            rent_receiver,
            &feed.name,
        )?;
    }

    // The `FeedRetired` event, as a log line. This program has no event mechanism: no
    // `sol_log_data`, no return data, only `msg!`. Nothing consumes this yet. A bond backs many
    // feeds, so a future release of the bond waits until its last feed retires. A new mechanism
    // for one absent consumer would buy nothing. The shape is fixed so that whoever consumes it
    // can parse it without this line changing.
    msg!(
        "FeedRetired feed={} builder={} bond_ref={}",
        feed_account.key,
        feed.builder,
        feed.bond_ref
    );

    Ok(())
}
