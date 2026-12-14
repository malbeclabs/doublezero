use clap::{Args, Subcommand};

use crate::migrate::{
    feed_count::FeedCountMigrateCliCommand, feed_name::FeedNameMigrateCliCommand,
    flex_algo::FlexAlgoMigrateCliCommand, group_code::GroupCodeMigrateCliCommand,
    user_pda::MigrateUserPdaCliCommand,
};

#[derive(Args, Debug)]
pub struct MigrateCliCommand {
    #[command(subcommand)]
    pub command: MigrateCommands,
}

#[derive(Subcommand, Debug)]
pub enum MigrateCommands {
    /// Migrate user accounts to the new PDA scheme
    UserPda(MigrateUserPdaCliCommand),
    /// Backfill link topologies and Vpnv4 loopback FlexAlgoNodeSegments (RFC-18)
    FlexAlgo(FlexAlgoMigrateCliCommand),
    /// Set each multicast group's feed count to the number of feeds that list it
    FeedCount(FeedCountMigrateCliCommand),
    /// Claim the name of each feed that has no name claim, and list the names that cannot be
    /// claimed
    FeedName(FeedNameMigrateCliCommand),
    /// Claim the code of each multicast group that has no code claim, and list the codes that
    /// cannot be claimed
    GroupCode(GroupCodeMigrateCliCommand),
}
