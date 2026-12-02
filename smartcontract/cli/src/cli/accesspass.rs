use crate::accesspass::{
    add_feed::AddFeedAccessPassCliCommand,
    apply::ApplyAccessPassCliCommand,
    close::CloseAccessPassCliCommand,
    dzf_lock::{DzfLockAccessPassCliCommand, DzfUnlockAccessPassCliCommand},
    fund::FundAccessPassCliCommand,
    get::GetAccessPassCliCommand,
    list::ListAccessPassCliCommand,
    plan::PlanAccessPassCliCommand,
    remove_feed::RemoveFeedAccessPassCliCommand,
    set::SetAccessPassCliCommand,
    set_counts::SetCountsAccessPassCliCommand,
    set_feed_caps::SetFeedCapsAccessPassCliCommand,
    user_balances::UserBalancesAccessPassCliCommand,
};
use clap::{Args, Subcommand};

#[derive(Args, Debug)]
pub struct AccessPassCliCommand {
    #[command(subcommand)]
    pub command: AccessPassCommands,
}

#[derive(Debug, Subcommand)]
pub enum AccessPassCommands {
    /// Set access pass
    #[clap()]
    Set(SetAccessPassCliCommand),
    /// Show what a definition document would change, without writing
    #[clap()]
    Plan(PlanAccessPassCliCommand),
    /// Converge the ledger onto a definition document
    #[clap()]
    Apply(ApplyAccessPassCliCommand),
    /// Close access pass
    #[clap()]
    Close(CloseAccessPassCliCommand),
    /// List access passes
    #[clap()]
    List(ListAccessPassCliCommand),
    /// Get access pass details
    #[clap()]
    Get(GetAccessPassCliCommand),
    /// List unique user_payer addresses and their SOL balances
    #[clap()]
    UserBalances(UserBalancesAccessPassCliCommand),
    /// Fund user payers that have insufficient balance
    #[clap()]
    Fund(FundAccessPassCliCommand),
    /// Mark an access pass as DZF-locked (foundation-managed; ignored by automated reconcilers)
    #[clap()]
    DzfLock(DzfLockAccessPassCliCommand),
    /// Clear the DZF-locked mark on an access pass
    #[clap()]
    DzfUnlock(DzfUnlockAccessPassCliCommand),
    /// Add one feed to an EdgeSeat access pass, for testing only (mainnet-beta uses the frontend)
    #[clap()]
    AddFeed(AddFeedAccessPassCliCommand),
    /// Remove one feed from an EdgeSeat access pass and unsubscribe its users
    #[clap()]
    RemoveFeed(RemoveFeedAccessPassCliCommand),
    /// Change how many users one feed admits on an EdgeSeat access pass, for testing only
    #[clap()]
    SetFeedCaps(SetFeedCapsAccessPassCliCommand),
    /// Overwrite the user counts of an access pass with the users you counted on it
    #[clap()]
    SetCounts(SetCountsAccessPassCliCommand),
}
