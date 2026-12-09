//! Narrow ledger-client trait covering the subset of `CliCommand` methods used
//! by daemon verbs.
//!
//! The binary provides a blanket adapter from `CliCommandImpl` → `LedgerClient`.
//! This trait is intentionally narrow — it only includes SDK operations that
//! daemon-control verbs actually call. It will be expanded as verbs migrate
//! into this crate.

use std::{collections::HashMap, net::Ipv4Addr};

use doublezero_config::Environment;
use doublezero_sdk::{
    commands::{
        multicastgroup::{
            subscribe::UpdateMulticastGroupRolesCommand, subscribe_feed::SubscribeFeedCommand,
            unsubscribe_feed::UnsubscribeFeedCommand,
        },
        user::{create::CreateUserCommand, create_subscribe::CreateSubscribeUserCommand},
    },
    Device, Exchange, Feed, GlobalState, MulticastGroup, Tenant, User,
};
use doublezero_serviceability::state::accesspass::{AccessPass, AccessPassKind};
use mockall::automock;
use solana_sdk::pubkey::Pubkey;

/// The subset of SDK/ledger operations used by daemon-control verbs.
///
/// All daemon verbs need `get_environment()` for the daemon/client environment
/// match check. More complex verbs (`connect`, `disconnect`) use the
/// additional methods — those are added as those verbs migrate into this crate.
#[automock]
pub trait LedgerClient: Send + Sync {
    fn get_environment(&self) -> Environment;

    /// The operator's payer pubkey (used to distinguish self-owned users).
    fn get_payer(&self) -> Pubkey;

    /// The serviceability program ID (`connect` derives access pass PDAs from it).
    fn get_program_id(&self) -> Pubkey;

    /// Verify the operator has a usable keypair (id.json or an alternative
    /// keypair source) and a non-zero credit balance — the preconditions for
    /// mutating ledger operations. Diagnostics route through `tracing`.
    fn check_requirements(&self) -> eyre::Result<()>;

    /// Fetch onchain global state (`connect --device` checks the payer against
    /// its `qa_allowlist`).
    fn get_globalstate(&self) -> eyre::Result<GlobalState>;

    /// List all users on the ledger.
    fn list_user(&self) -> eyre::Result<HashMap<Pubkey, User>>;

    /// Delete the user account at `pubkey`. `kind` is the kind of access pass the caller means
    /// to remove; `None` takes it from the pass the delete resolves, which is what a self
    /// delete wants since no operator is there to declare one.
    fn delete_user(
        &self,
        pubkey: Pubkey,
        accesspass_pk: Option<Pubkey>,
        kind: Option<AccessPassKind>,
    ) -> eyre::Result<()>;

    /// Fetch the user account at `pubkey` (used to poll for deletion).
    fn get_user(&self, pubkey: Pubkey) -> eyre::Result<User>;

    /// List all devices known to the ledger, keyed by pubkey. Used by
    /// `latency` and `connect` to map latency records to onchain device state.
    fn list_device(&self) -> eyre::Result<HashMap<Pubkey, Device>>;

    /// List all exchanges known to the ledger, keyed by pubkey. Used by `connect` to resolve a
    /// device's `exchange_pk` to a human-readable metro name for operator-facing messages.
    fn list_exchange(&self) -> eyre::Result<HashMap<Pubkey, Exchange>>;

    /// The current DZ ledger epoch (used for AccessPass expiry enforcement).
    fn get_epoch(&self) -> eyre::Result<u64>;

    /// Find the AccessPass `create_user` will attach for a user at `client_ip`: the payer's
    /// dynamic (0.0.0.0) pass when one exists, otherwise the pass at `client_ip`.
    fn resolve_accesspass(
        &self,
        client_ip: Ipv4Addr,
        user_payer: Pubkey,
    ) -> eyre::Result<Option<AccessPass>>;

    /// The AccessPass that SubscribeFeed and UnsubscribeFeed use for an existing user.
    fn resolve_user_accesspass(
        &self,
        user_pk: Pubkey,
        user: &User,
        selected_accesspass_pk: Option<Pubkey>,
    ) -> eyre::Result<AccessPass>;

    /// Fetch the AccessPass stored at the `(client_ip, user_payer)` PDA, or `None` if there is
    /// none. Unlike [`LedgerClient::resolve_accesspass`], this never reads a different address.
    fn get_accesspass(
        &self,
        client_ip: Ipv4Addr,
        user_payer: Pubkey,
    ) -> eyre::Result<Option<AccessPass>>;

    /// Fetch a device by pubkey or code.
    fn get_device(&self, pubkey_or_code: String) -> eyre::Result<Device>;

    /// Fetch a tenant by pubkey or code, returning its pubkey and account.
    fn get_tenant(&self, pubkey_or_code: String) -> eyre::Result<(Pubkey, Tenant)>;

    /// List all multicast groups on the ledger, keyed by pubkey.
    fn list_multicastgroup(&self) -> eyre::Result<HashMap<Pubkey, MulticastGroup>>;

    /// Create a unicast user account; returns the new user's pubkey.
    fn create_user(&self, cmd: CreateUserCommand) -> eyre::Result<Pubkey>;

    /// Create a multicast user account subscribed to its first group; returns
    /// the new user's pubkey.
    fn create_subscribe_user(&self, cmd: CreateSubscribeUserCommand) -> eyre::Result<Pubkey>;

    /// The wire size in bytes of the transaction that `create_subscribe_user` sends for `cmd`.
    fn create_subscribe_user_transaction_size(
        &self,
        cmd: CreateSubscribeUserCommand,
    ) -> eyre::Result<usize>;

    /// Add or update a user's publisher/subscriber roles on a multicast group.
    fn update_multicastgroup_roles(
        &self,
        cmd: UpdateMulticastGroupRolesCommand,
    ) -> eyre::Result<()>;

    /// List all feeds on the ledger, keyed by pubkey.
    fn list_feed(&self) -> eyre::Result<HashMap<Pubkey, Feed>>;

    /// Join whole feeds on the user's EdgeSeat access pass.
    fn subscribe_feed(&self, cmd: SubscribeFeedCommand) -> eyre::Result<()>;

    /// Leave whole feeds on the user's EdgeSeat access pass.
    fn unsubscribe_feed(&self, cmd: UnsubscribeFeedCommand) -> eyre::Result<()>;
}
