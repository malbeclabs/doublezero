use crate::{
    authorize::{authorize, FEED_ADMIN_FLAGS},
    error::DoubleZeroError,
    processors::feed::{
        group_keys, next_group_accounts, release_feed_name, remove_feed_from_groups,
        split_feed_name_index,
    },
    serializer::try_acc_close,
    state::{
        feed::{Feed, FeedStatus},
        globalstate::GlobalState,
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

#[derive(BorshSerialize, BorshDeserializeIncremental, PartialEq, Debug, Clone, Default)]
pub struct FeedDeleteArgs {}

pub fn process_delete_feed(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    _value: &FeedDeleteArgs,
) -> ProgramResult {
    let accounts_iter = &mut accounts.iter();

    let feed_account = next_account_info(accounts_iter)?;
    let globalstate_account = next_account_info(accounts_iter)?;
    let payer_account = next_account_info(accounts_iter)?;
    let _system_program = next_account_info(accounts_iter)?;

    assert!(payer_account.is_signer, "Payer must be a signer");
    assert_eq!(feed_account.owner, program_id, "Invalid PDA Account Owner");
    assert_eq!(
        globalstate_account.owner, program_id,
        "Invalid GlobalState Account Owner"
    );
    assert!(feed_account.is_writable, "PDA Account is not writable");

    // Validate the account really is a Feed before closing it (guards against closing an unrelated
    // program-owned account). Feeds are not reference-counted: a still-referenced feed_key that is
    // deleted fails closed at connect (the metro gate can't load the deleted Feed), so deleting a
    // catalog feed is safe and the oracle owns keeping feeds and passes in sync.
    let feed = Feed::try_from(feed_account)?;
    let group_count =
        u8::try_from(feed.groups.len()).map_err(|_| DoubleZeroError::InvalidArgument)?;
    let group_accounts = next_group_accounts(accounts_iter, group_count)?;
    if group_keys(&group_accounts) != feed.groups {
        msg!("Pass the account of each group the feed lists, in the feed's order");
        return Err(DoubleZeroError::InvalidArgument.into());
    }

    // The Index account of the feed's name, which the delete gives back. Optional for older
    // clients.
    let (name_index_account, authorize_candidates) =
        split_feed_name_index(program_id, &feed.name, accounts_iter.collect())?;

    let globalstate = GlobalState::load(program_id, globalstate_account)?;
    authorize(
        program_id,
        &mut authorize_candidates.into_iter(),
        payer_account.key,
        &globalstate,
        FEED_ADMIN_FLAGS,
    )?;

    // A bonded feed is not a catalog entry an admin can drop. Its bond mirror counts this feed
    // and may name it in `feed_key`, and closing the feed here would leave the mirror pointing at
    // an account that no longer exists. Retirement is the path out. A bond backs many feeds, so a
    // future release of the bond waits until its last feed retires. Both land in the feed
    // lifecycle work (D2).
    if feed.builder != Pubkey::default() {
        msg!(
            "Feed {} is bonded by builder {}; retire it instead",
            feed_account.key,
            feed.builder
        );
        return Err(DoubleZeroError::BondedFeedCannotBeDeleted.into());
    }

    // A feed under notice is not a catalog entry to drop either. Closing it here would end the
    // thirty days seat holders were promised, and the promise is the only thing `Retiring` means.
    // Finalize it first: `Retired` deletes like anything else.
    if feed.status == FeedStatus::Retiring {
        msg!(
            "Feed {} is retiring and cannot be deleted until its notice elapses",
            feed_account.key
        );
        return Err(DoubleZeroError::RetiringFeedCannotBeDeleted.into());
    }

    remove_feed_from_groups(program_id, &group_accounts, payer_account, accounts)?;
    // Free the name, so a new feed can take it.
    if let Some(name_index_account) = name_index_account {
        release_feed_name(
            program_id,
            name_index_account,
            feed_account.key,
            payer_account,
            &feed.name,
        )?;
    }

    msg!("Deleted feed: {}", feed_account.key);

    try_acc_close(feed_account, payer_account)?;

    Ok(())
}
