use clap::{Args, Subcommand};

use crate::user::{
    create::CreateIbrlUserCliCommand, create_subscribe::CreateSubscribeUserCliCommand,
    delete::DeleteUserCliCommand, get::GetUserCliCommand, list::ListUserCliCommand,
    request_ban::RequestBanUserCliCommand, subscribe::SubscribeUserCliCommand,
    update::UpdateUserCliCommand,
};

#[derive(Args, Debug)]
pub struct UserCliCommand {
    #[command(subcommand)]
    pub command: UserCommands,
}

#[derive(Debug, Subcommand)]
pub enum UserCommands {
    /// Create a new IBRL user
    #[command(hide = true, alias = "create")]
    CreateIbrl(CreateIbrlUserCliCommand),
    /// Create and subscribe a new user
    #[command(hide = true)]
    CreateSubscribe(CreateSubscribeUserCliCommand),
    /// Subscribe an existing user
    #[command(hide = true)]
    Subscribe(SubscribeUserCliCommand),
    /// Update an existing user
    #[command(hide = true)]
    Update(UpdateUserCliCommand),
    /// List all users
    #[command()]
    List(Box<ListUserCliCommand>),
    /// Get details for a specific user
    #[command()]
    Get(GetUserCliCommand),
    /// Delete a user
    #[command(hide = true)]
    Delete(DeleteUserCliCommand),
    /// Request a ban for a user
    #[command(hide = true)]
    RequestBan(RequestBanUserCliCommand),
}
