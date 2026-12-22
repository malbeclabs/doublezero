//! Shared output helpers for daemon-control verbs.

use std::{collections::HashMap, io::Write, net::Ipv4Addr, time::Duration};

use doublezero_serviceability::state::user::{User, UserType};
use indicatif::{ProgressBar, ProgressStyle};
use solana_sdk::pubkey::Pubkey;
use tabled::{settings::Style, Table, Tabled};

use crate::client::DaemonClient;

/// Find the user account for `(client_ip, user_type)` owned by `payer`.
///
/// If no account belongs to `payer` but another keypair owns one for the same
/// `(client_ip, user_type)`, return an error naming the IP and owning keypair so
/// `connect` and `multicast` never adopt a previous tenant's account.
pub(crate) fn find_user_for_payer(
    users: &HashMap<Pubkey, User>,
    client_ip: Ipv4Addr,
    user_type: UserType,
    payer: Pubkey,
) -> eyre::Result<Option<(&Pubkey, &User)>> {
    if let Some(found) = users
        .iter()
        .find(|(_, u)| u.client_ip == client_ip && u.user_type == user_type && u.owner == payer)
    {
        return Ok(Some(found));
    }
    if let Some((pk, u)) = users
        .iter()
        .find(|(_, u)| u.client_ip == client_ip && u.user_type == user_type)
    {
        eyre::bail!(
            "A {user_type} user account ({pk}) already exists for IP {client_ip}, \
             owned by {owner} (your keypair is {payer}). This is most likely left over \
             from a previous tenant of {client_ip}; ask the owner to disconnect or delete it \
             before connecting.",
            owner = u.owner,
        );
    }
    Ok(None)
}

/// Build the standard daemon-verb progress spinner (stderr; transient UI).
/// Informational and result lines route through the shared writer instead.
pub(crate) fn init_spinner(len: u64) -> ProgressBar {
    if cfg!(test) {
        return ProgressBar::hidden();
    }
    let spinner = ProgressBar::new(len);
    spinner.set_style(
        ProgressStyle::default_spinner()
            .template("{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} {msg}")
            .expect("Failed to set template")
            .progress_chars("#>-")
            .tick_strings(&["-", "\\", "|", "/"]),
    );
    spinner.enable_steady_tick(Duration::from_millis(100));
    spinner.println("DoubleZero Network");
    spinner
}

/// Resolve the daemon-discovered client IP.
///
/// Used by `connect`, `disconnect`, and the multicast transport verbs.
pub async fn resolve_client_ip<D: DaemonClient>(daemon: &D) -> eyre::Result<Ipv4Addr> {
    let v2_status = daemon.v2_status().await?;
    if v2_status.client_ip.is_empty() {
        return Err(eyre::eyre!(
            "Daemon has not discovered its client IP. Ensure the daemon is running \
             and has started up successfully, or set --client-ip on the daemon."
        ));
    }
    v2_status.client_ip.parse().map_err(|e| {
        eyre::eyre!(
            "Daemon returned invalid client IP '{}': {e}",
            v2_status.client_ip
        )
    })
}

/// Render a list of records as either pretty-printed JSON or a psql-style table.
pub fn show_output<T, W: Write>(data: Vec<T>, is_output_json: bool, out: &mut W) -> eyre::Result<()>
where
    T: serde::Serialize + Tabled,
{
    let output = if is_output_json {
        serde_json::to_string_pretty(&data)?
    } else {
        Table::new(data)
            .with(Style::psql().remove_horizontals())
            .to_string()
    };
    writeln!(out, "{output}")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::{MockDaemonClient, V2StatusResponse};
    use doublezero_cli_core::testing::block_on;

    fn v2_status_with_client_ip(client_ip: &str) -> V2StatusResponse {
        V2StatusResponse {
            reconciler_enabled: true,
            client_ip: client_ip.to_string(),
            network: String::new(),
            services: vec![],
        }
    }

    #[test]
    fn test_resolve_client_ip_success() {
        block_on(async {
            let mut daemon = MockDaemonClient::new();
            daemon
                .expect_v2_status()
                .returning(|| Ok(v2_status_with_client_ip("1.2.3.4")));
            let ip = resolve_client_ip(&daemon).await.unwrap();
            assert_eq!(ip, Ipv4Addr::new(1, 2, 3, 4));
        });
    }

    #[test]
    fn test_resolve_client_ip_empty() {
        block_on(async {
            let mut daemon = MockDaemonClient::new();
            daemon
                .expect_v2_status()
                .returning(|| Ok(v2_status_with_client_ip("")));
            let err = resolve_client_ip(&daemon).await.unwrap_err();
            assert!(err.to_string().contains("has not discovered its client IP"));
        });
    }

    #[test]
    fn test_resolve_client_ip_invalid() {
        block_on(async {
            let mut daemon = MockDaemonClient::new();
            daemon
                .expect_v2_status()
                .returning(|| Ok(v2_status_with_client_ip("not-an-ip")));
            let err = resolve_client_ip(&daemon).await.unwrap_err();
            assert!(err.to_string().contains("invalid client IP"));
        });
    }

    #[test]
    fn test_resolve_client_ip_daemon_unreachable() {
        block_on(async {
            let mut daemon = MockDaemonClient::new();
            daemon
                .expect_v2_status()
                .returning(|| Err(eyre::eyre!("Unable to connect to doublezero daemon")));
            let err = resolve_client_ip(&daemon).await.unwrap_err();
            assert!(err.to_string().contains("Unable to connect"));
        });
    }
}
