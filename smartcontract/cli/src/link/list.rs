use crate::{
    doublezerocommand::CliCommand,
    topology::{resolve_topology_names, resolve_topology_names_short},
};
use clap::Args;
use doublezero_cli_core::{labeled_table, CliContext};
use doublezero_program_common::{serializer, types::NetworkV4};
use doublezero_sdk::{
    commands::{
        contributor::{get::GetContributorCommand, list::ListContributorCommand},
        device::list::ListDeviceCommand,
        link::list::ListLinkCommand,
        topology::list::ListTopologyCommand,
    },
    Contributor, Link, LinkLinkType, LinkStatus, TopologyInfo,
};
use doublezero_serviceability::state::link::{LinkDesiredStatus, LinkHealth};
use serde::Serialize;
use solana_sdk::pubkey::Pubkey;
use std::{
    collections::{HashMap, HashSet},
    io::Write,
    str::FromStr,
};
use tabled::{settings::Style, Tabled};

#[derive(Args, Debug)]
pub struct ListLinkCliCommand {
    /// Filter by the contributor that owns the link and, for DZX links,
    /// requested it (pubkey, code, or "me" for the contributors the current
    /// keypair owns)
    #[arg(long, short = 'c')]
    pub contributor: Option<String>,
    /// Filter by the contributor of the side Z device, which accepts DZX links
    /// (pubkey, code, or "me" for the contributors the current keypair owns)
    #[arg(long)]
    pub side_z_contributor: Option<String>,
    /// Filter by side A device (pubkey or code)
    #[arg(long)]
    pub side_a: Option<String>,
    /// Filter by side Z device (pubkey or code)
    #[arg(long)]
    pub side_z: Option<String>,
    /// Filter by link type (WAN, DZX)
    #[arg(long)]
    pub link_type: Option<String>,
    /// Filter by status (requested, provisioning, activated, soft-drained,
    /// hard-drained, deleting). DZX links wait in "requested" until the side Z
    /// contributor accepts them.
    #[arg(long)]
    pub status: Option<String>,
    /// Filter by health (unknown, pending, ready-for-service, impaired)
    #[arg(long)]
    pub health: Option<String>,
    /// Filter by desired status (pending, activated, drained)
    #[arg(long)]
    pub desired_status: Option<String>,
    /// Filter by link code (partial match)
    #[arg(long)]
    pub code: Option<String>,
    /// Filter by topology name (use "default" for links with no topology assignment)
    #[arg(long)]
    pub topology: Option<String>,
    /// List only WAN links.
    #[arg(long, default_value_t = false)]
    pub wan: bool,
    /// List only DXZ links.
    #[arg(long, default_value_t = false)]
    pub dzx: bool,
    /// Output as pretty JSON.
    #[arg(long, default_value_t = false)]
    pub json: bool,
    /// Output as compact JSON.
    #[arg(long, default_value_t = false)]
    pub json_compact: bool,
    /// Narrow table output: drops side names, mtu, tunnel_net, and owner;
    /// abbreviates health and drained status; shortens column headers.
    #[arg(long, default_value_t = false)]
    pub narrow: bool,
}

#[derive(Tabled, Serialize)]
pub struct LinkDisplay {
    #[serde(serialize_with = "serializer::serialize_pubkey_as_string")]
    pub account: Pubkey,
    pub code: String,
    #[tabled(rename = "contributor")]
    pub contributor_code: String,
    /// Contributor of the side Z device: the side that accepts a DZX link.
    pub side_z_contributor: String,
    #[serde(serialize_with = "serializer::serialize_pubkey_as_string")]
    #[tabled(rename = "side_a")]
    #[tabled(skip)]
    pub side_a_pk: Pubkey,
    pub side_a_name: String,
    pub side_a_iface_name: String,
    #[serde(serialize_with = "serializer::serialize_pubkey_as_string")]
    #[tabled(rename = "side_z")]
    #[tabled(skip)]
    pub side_z_pk: Pubkey,
    pub side_z_name: String,
    pub side_z_iface_name: String,
    pub link_type: LinkLinkType,
    #[tabled(display = "crate::util::display_as_bandwidth", rename = "bandwidth")]
    pub bandwidth: u64,
    pub mtu: u32,
    #[tabled(display = "crate::util::display_as_ms", rename = "delay_ms")]
    pub delay_ns: u64,
    #[tabled(display = "crate::util::display_as_ms", rename = "jitter_ms")]
    pub jitter_ns: u64,
    #[tabled(display = "crate::util::display_as_ms", rename = "delay_override_ms")]
    pub delay_override_ns: u64,
    pub tunnel_id: u16,
    pub tunnel_net: NetworkV4,
    #[tabled(skip)]
    pub desired_status: LinkDesiredStatus,
    pub status: LinkStatus,
    pub health: LinkHealth,
    #[serde(serialize_with = "serializer::serialize_pubkey_as_string")]
    pub owner: Pubkey,
    pub link_topologies: String,
    pub unicast_drained: bool,
    /// Raw topology pubkeys, moved from the source link, so `--narrow` can build
    /// an abbreviated `topos` cell lazily without precomputing it for every row.
    #[tabled(skip)]
    #[serde(skip)]
    pub link_topologies_raw: Vec<Pubkey>,
}

/// Narrow variant of [`LinkDisplay`] for terminals: drops the side device
/// names, mtu, tunnel_net, and owner; abbreviates health and drained status;
/// shortens the wider headers.
#[derive(Tabled)]
pub struct LinkDisplayNarrow {
    #[tabled(display = "crate::util::display_pubkey_short")]
    pub account: Pubkey,
    pub code: String,
    #[tabled(rename = "contributor")]
    pub contributor_code: String,
    #[tabled(rename = "z_contributor")]
    pub side_z_contributor: String,
    pub side_a_iface_name: String,
    pub side_z_iface_name: String,
    pub link_type: LinkLinkType,
    #[tabled(display = "crate::util::display_as_bandwidth", rename = "bandwidth")]
    pub bandwidth: u64,
    #[tabled(display = "crate::util::display_as_ms", rename = "delay_ms")]
    pub delay_ns: u64,
    #[tabled(display = "crate::util::display_as_ms", rename = "jtr_ms")]
    pub jitter_ns: u64,
    #[tabled(display = "crate::util::display_as_ms", rename = "dly_ovrd_ms")]
    pub delay_override_ns: u64,
    #[tabled(rename = "tnl_id")]
    pub tunnel_id: u16,
    pub status: String,
    pub health: String,
    #[tabled(rename = "topos")]
    pub link_topologies: String,
    pub unicast_drained: bool,
}

/// Abbreviate the drained statuses for narrow output; pass others through.
fn abbreviate_link_status(status: &LinkStatus) -> String {
    match status {
        LinkStatus::SoftDrained => "sft_drain".to_string(),
        LinkStatus::HardDrained => "hrd_drain".to_string(),
        other => other.to_string(),
    }
}

/// Abbreviate the one long health value for narrow output; pass others through.
fn abbreviate_link_health(health: &LinkHealth) -> String {
    match health {
        LinkHealth::ReadyForService => "ready".to_string(),
        other => other.to_string(),
    }
}

impl LinkDisplayNarrow {
    fn from_display(d: &LinkDisplay, topology_map: &HashMap<Pubkey, TopologyInfo>) -> Self {
        Self {
            account: d.account,
            code: d.code.clone(),
            contributor_code: d.contributor_code.clone(),
            side_z_contributor: d.side_z_contributor.clone(),
            side_a_iface_name: d.side_a_iface_name.clone(),
            side_z_iface_name: d.side_z_iface_name.clone(),
            link_type: d.link_type,
            bandwidth: d.bandwidth,
            delay_ns: d.delay_ns,
            jitter_ns: d.jitter_ns,
            delay_override_ns: d.delay_override_ns,
            tunnel_id: d.tunnel_id,
            status: abbreviate_link_status(&d.status),
            health: abbreviate_link_health(&d.health),
            link_topologies: resolve_topology_names_short(&d.link_topologies_raw, topology_map),
            unicast_drained: d.unicast_drained,
        }
    }
}

/// Resolve a contributor filter to the set of contributor pubkeys it matches.
/// "me" matches every contributor whose owner is the current payer; anything
/// else is looked up as a single contributor pubkey or code.
fn resolve_contributors<C: CliCommand>(
    client: &C,
    contributors: &HashMap<Pubkey, Contributor>,
    filter: &str,
) -> eyre::Result<HashSet<Pubkey>> {
    if filter.eq_ignore_ascii_case("me") {
        let payer = client.get_payer();
        let pks: HashSet<Pubkey> = contributors
            .iter()
            .filter(|(_, c)| c.owner == payer)
            .map(|(pk, _)| *pk)
            .collect();
        if pks.is_empty() {
            return Err(eyre::eyre!("No contributor is owned by {payer}"));
        }
        return Ok(pks);
    }
    match client.get_contributor(GetContributorCommand {
        pubkey_or_code: filter.to_string(),
    }) {
        Ok((pk, _)) => Ok(HashSet::from([pk])),
        Err(_) => Err(eyre::eyre!("Contributor '{}' not found", filter)),
    }
}

impl ListLinkCliCommand {
    pub async fn execute<C: CliCommand, W: Write>(
        self,
        ctx: &CliContext,
        client: &C,
        out: &mut W,
    ) -> eyre::Result<()> {
        let contributors = client.list_contributor(ListContributorCommand {})?;
        let devices = client.list_device(ListDeviceCommand)?;
        let mut links = client.list_link(ListLinkCommand)?;
        let topology_map = client
            .list_topology(ListTopologyCommand)
            .unwrap_or_default();

        // Filter by contributor if specified
        if let Some(contributor_filter) = &self.contributor {
            let contributor_pks = resolve_contributors(client, &contributors, contributor_filter)?;
            links.retain(|_, link| contributor_pks.contains(&link.contributor_pk));
        }

        // Filter by the side Z device's contributor (the DZX accepting side)
        if let Some(contributor_filter) = &self.side_z_contributor {
            let contributor_pks = resolve_contributors(client, &contributors, contributor_filter)?;
            links.retain(|_, link| {
                devices
                    .get(&link.side_z_pk)
                    .is_some_and(|dev| contributor_pks.contains(&dev.contributor_pk))
            });
        }

        let mut links: Vec<(Pubkey, Link)> = links.into_iter().collect();
        if self.wan {
            links.retain(|(_, link)| link.link_type == LinkLinkType::WAN);
        }
        if self.dzx {
            links.retain(|(_, link)| link.link_type == LinkLinkType::DZX);
        }

        // Filter by side_a device if specified
        if let Some(side_a_filter) = &self.side_a {
            let side_a_pk = devices
                .iter()
                .find(|(pk, dev)| pk.to_string() == *side_a_filter || dev.code == *side_a_filter)
                .map(|(pk, _)| *pk)
                .ok_or_else(|| eyre::eyre!("Side A device '{}' not found", side_a_filter))?;
            links.retain(|(_, link)| link.side_a_pk == side_a_pk);
        }

        // Filter by side_z device if specified
        if let Some(side_z_filter) = &self.side_z {
            let side_z_pk = devices
                .iter()
                .find(|(pk, dev)| pk.to_string() == *side_z_filter || dev.code == *side_z_filter)
                .map(|(pk, _)| *pk)
                .ok_or_else(|| eyre::eyre!("Side Z device '{}' not found", side_z_filter))?;
            links.retain(|(_, link)| link.side_z_pk == side_z_pk);
        }

        // Filter by link type if specified
        if let Some(link_type_filter) = &self.link_type {
            let link_type = LinkLinkType::from_str(link_type_filter)
                .map_err(|e| eyre::eyre!("Invalid link type '{}': {}", link_type_filter, e))?;
            links.retain(|(_, link)| link.link_type == link_type);
        }

        // Filter by status if specified
        if let Some(status_filter) = &self.status {
            let status = LinkStatus::from_str(status_filter)
                .map_err(|e| eyre::eyre!("Invalid status '{}': {}", status_filter, e))?;
            links.retain(|(_, link)| link.status == status);
        }

        // Filter by health if specified
        if let Some(health_filter) = &self.health {
            let health = LinkHealth::from_str(health_filter)
                .map_err(|e| eyre::eyre!("Invalid health '{}': {}", health_filter, e))?;
            links.retain(|(_, link)| link.link_health == health);
        }

        // Filter by desired status if specified
        if let Some(desired_status_filter) = &self.desired_status {
            let desired_status =
                LinkDesiredStatus::from_str(desired_status_filter).map_err(|e| {
                    eyre::eyre!("Invalid desired status '{}': {}", desired_status_filter, e)
                })?;
            links.retain(|(_, link)| link.desired_status == desired_status);
        }

        // Filter by code if specified (partial match)
        if let Some(code_filter) = &self.code {
            links.retain(|(_, link)| link.code.contains(code_filter));
        }

        // Filter by topology if specified
        if let Some(topology_filter) = &self.topology {
            let topology_filter = topology_filter.to_uppercase();
            if topology_filter == "DEFAULT" {
                links.retain(|(_, link)| link.link_topologies.is_empty());
            } else {
                let topology_pk = topology_map
                    .iter()
                    .find(|(_, t)| t.name == topology_filter)
                    .map(|(pk, _)| *pk)
                    .ok_or_else(|| eyre::eyre!("Topology '{}' not found", topology_filter))?;
                links.retain(|(_, link)| link.link_topologies.contains(&topology_pk));
            }
        }

        let mut tunnel_displays: Vec<LinkDisplay> = links
            .into_iter()
            .map(|(pubkey, link)| {
                let contributor_code = match contributors.get(&link.contributor_pk) {
                    Some(contributor) => contributor.code.clone(),
                    None => link.contributor_pk.to_string(),
                };
                let side_a_name = match devices.get(&link.side_a_pk) {
                    Some(device) => device.code.clone(),
                    None => link.side_a_pk.to_string(),
                };
                let (side_z_name, side_z_contributor) = match devices.get(&link.side_z_pk) {
                    Some(device) => (
                        device.code.clone(),
                        match contributors.get(&device.contributor_pk) {
                            Some(contributor) => contributor.code.clone(),
                            None => device.contributor_pk.to_string(),
                        },
                    ),
                    None => (link.side_z_pk.to_string(), String::new()),
                };

                LinkDisplay {
                    account: pubkey,
                    code: link.code,
                    contributor_code,
                    side_z_contributor,
                    side_a_pk: link.side_a_pk,
                    side_a_name,
                    side_a_iface_name: link.side_a_iface_name,
                    side_z_pk: link.side_z_pk,
                    side_z_name,
                    side_z_iface_name: link.side_z_iface_name,
                    link_type: link.link_type,
                    bandwidth: link.bandwidth,
                    mtu: link.mtu,
                    delay_ns: link.delay_ns,
                    jitter_ns: link.jitter_ns,
                    delay_override_ns: link.delay_override_ns,
                    tunnel_id: link.tunnel_id,
                    tunnel_net: link.tunnel_net,
                    desired_status: link.desired_status,
                    status: link.status,
                    health: link.link_health,
                    owner: link.owner,
                    link_topologies: resolve_topology_names(&link.link_topologies, &topology_map),
                    unicast_drained: link.link_flags
                        & doublezero_serviceability::state::link::LINK_FLAG_UNICAST_DRAINED
                        != 0,
                    link_topologies_raw: link.link_topologies,
                }
            })
            .collect();

        tunnel_displays.sort_by(|a, b| {
            a.side_a_name
                .cmp(&b.side_a_name)
                .then(a.side_z_name.cmp(&b.side_z_name))
                .then(a.code.cmp(&b.code))
        });

        let res = if self.json {
            serde_json::to_string_pretty(&tunnel_displays)?
        } else if self.json_compact {
            serde_json::to_string(&tunnel_displays)?
        } else if self.narrow {
            let narrow: Vec<LinkDisplayNarrow> = tunnel_displays
                .iter()
                .map(|d| LinkDisplayNarrow::from_display(d, &topology_map))
                .collect();
            labeled_table(narrow, &ctx.address_labels)
                .with(Style::psql().remove_horizontals())
                .to_string()
        } else {
            labeled_table(tunnel_displays, &ctx.address_labels)
                .with(Style::psql().remove_horizontals())
                .to_string()
        };

        writeln!(out, "{res}")?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use doublezero_cli_core::testing::{block_on, cli_context_default_for_tests};

    use crate::{link::list::ListLinkCliCommand, tests::utils::create_test_client};

    use doublezero_sdk::{
        commands::contributor::get::GetContributorCommand, Contributor, ContributorStatus, Device,
        DeviceStatus, DeviceType, Link, LinkLinkType, LinkStatus,
    };
    use doublezero_serviceability::state::accounttype::AccountType;
    use mockall::predicate;
    use solana_sdk::pubkey::Pubkey;
    use std::collections::HashMap;

    #[test]
    fn test_cli_link_list() {
        let mut client = create_test_client();

        let contributor_pk = Pubkey::from_str_const("HQ3UUt18uJqKaQFJhgV9zaTdQxUZjNrsKFgoEDquBkcx");
        let contributor = Contributor {
            account_type: AccountType::Contributor,
            index: 1,
            bump_seed: 2,
            reference_count: 0,
            code: "contributor1_code".to_string(),
            status: ContributorStatus::Activated,
            owner: contributor_pk,
            ops_manager_pk: Pubkey::default(),
        };

        client.expect_list_contributor().returning(move |_| {
            let mut contributors = HashMap::new();
            contributors.insert(contributor_pk, contributor.clone());
            Ok(contributors)
        });

        let location1_pubkey = Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo1");
        let location2_pubkey = Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo2");
        let exchange1_pubkey = Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo3");
        let exchange2_pubkey = Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo4");

        let device1_pubkey = Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9");
        let device1 = Device {
            account_type: AccountType::Device,
            index: 1,
            bump_seed: 2,
            reference_count: 0,
            code: "device1_code".to_string(),
            contributor_pk,
            location_pk: location1_pubkey,
            exchange_pk: exchange1_pubkey,
            device_type: DeviceType::Hybrid,
            public_ip: [1, 2, 3, 4].into(),
            dz_prefixes: "1.2.3.4/32".parse().unwrap(),
            status: DeviceStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9"),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "default".to_string(),
            interfaces: vec![],
            max_users: 255,
            users_count: 0,
            device_health: doublezero_serviceability::state::device::DeviceHealth::ReadyForUsers,
            desired_status:
                doublezero_serviceability::state::device::DeviceDesiredStatus::Activated,
            unicast_users_count: 0,
            multicast_subscribers_count: 0,
            max_unicast_users: 0,
            max_multicast_subscribers: 0,
            reserved_seats: 0,
            multicast_publishers_count: 0,
            max_multicast_publishers: 0,
            ..Default::default()
        };
        let device2_pubkey = Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9");
        let device2 = Device {
            account_type: AccountType::Device,
            index: 1,
            bump_seed: 2,
            reference_count: 0,
            code: "device2_code".to_string(),
            contributor_pk,
            location_pk: location2_pubkey,
            exchange_pk: exchange2_pubkey,
            device_type: DeviceType::Hybrid,
            public_ip: [1, 2, 3, 4].into(),
            dz_prefixes: "1.2.3.4/32".parse().unwrap(),
            status: DeviceStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9"),
            metrics_publisher_pk: Pubkey::new_unique(),
            mgmt_vrf: "default".to_string(),
            interfaces: vec![],
            max_users: 255,
            users_count: 0,
            device_health: doublezero_serviceability::state::device::DeviceHealth::ReadyForUsers,
            desired_status:
                doublezero_serviceability::state::device::DeviceDesiredStatus::Activated,
            unicast_users_count: 0,
            multicast_subscribers_count: 0,
            max_unicast_users: 0,
            max_multicast_subscribers: 0,
            reserved_seats: 0,
            multicast_publishers_count: 0,
            max_multicast_publishers: 0,
            ..Default::default()
        };

        client.expect_list_device().returning(move |_| {
            let mut devices = HashMap::new();
            devices.insert(device1_pubkey, device1.clone());
            devices.insert(device2_pubkey, device2.clone());
            Ok(devices)
        });

        let tunnel1_pubkey = Pubkey::from_str_const("1111111FVAiSujNZVgYSc27t6zUTWoKfAGxbRzzPR");
        let tunnel1 = Link {
            account_type: AccountType::Link,
            index: 1,
            bump_seed: 2,
            code: "tunnel_code".to_string(),
            contributor_pk,
            side_a_pk: device1_pubkey,
            side_z_pk: device2_pubkey,
            link_type: LinkLinkType::WAN,
            bandwidth: 10_000_000_000,
            mtu: 4500,
            delay_ns: 20_000,
            jitter_ns: 1121,
            delay_override_ns: 0,
            tunnel_id: 1234,
            tunnel_net: "1.2.3.4/32".parse().unwrap(),
            status: LinkStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9"),
            side_a_iface_name: "eth0".to_string(),
            side_z_iface_name: "eth1".to_string(),
            link_health: doublezero_serviceability::state::link::LinkHealth::ReadyForService,
            desired_status: doublezero_serviceability::state::link::LinkDesiredStatus::Activated,

            link_topologies: Vec::new(),
            link_flags: 0,
        };

        client.expect_list_link().returning(move |_| {
            let mut tunnels = HashMap::new();
            tunnels.insert(tunnel1_pubkey, tunnel1.clone());
            Ok(tunnels)
        });
        client
            .expect_list_topology()
            .returning(|_| Ok(HashMap::new()));

        let ctx = cli_context_default_for_tests();

        let mut output = Vec::new();
        let res = block_on(
            ListLinkCliCommand {
                contributor: None,
                side_z_contributor: None,
                side_a: None,
                side_z: None,
                link_type: None,
                status: None,
                health: None,
                desired_status: None,
                code: None,
                topology: None,
                wan: false,
                dzx: false,
                json: false,
                json_compact: false,
                narrow: false,
            }
            .execute(&ctx, &client, &mut output),
        );
        assert!(res.is_ok());

        let output_str = String::from_utf8(output).unwrap();
        assert_eq!(output_str, " account                                   | code        | contributor       | side_z_contributor | side_a_name  | side_a_iface_name | side_z_name  | side_z_iface_name | link_type | bandwidth | mtu  | delay_ms | jitter_ms | delay_override_ms | tunnel_id | tunnel_net | status    | health            | owner                                     | link_topologies | unicast_drained \n 1111111FVAiSujNZVgYSc27t6zUTWoKfAGxbRzzPR | tunnel_code | contributor1_code | contributor1_code  | device2_code | eth0              | device2_code | eth1              | WAN       | 10Gbps    | 4500 | 0.02ms   | 0.00ms    | 0.00ms            | 1234      | 1.2.3.4/32 | activated | ready-for-service | 11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9 | default         | false           \n");

        let mut output = Vec::new();
        let res = block_on(
            ListLinkCliCommand {
                contributor: None,
                side_z_contributor: None,
                side_a: None,
                side_z: None,
                link_type: None,
                status: None,
                health: None,
                desired_status: None,
                code: None,
                topology: None,
                wan: false,
                dzx: false,
                json: false,
                json_compact: true,
                narrow: false,
            }
            .execute(&ctx, &client, &mut output),
        );
        assert!(res.is_ok());

        let output_str = String::from_utf8(output).unwrap();
        assert_eq!(output_str, "[{\"account\":\"1111111FVAiSujNZVgYSc27t6zUTWoKfAGxbRzzPR\",\"code\":\"tunnel_code\",\"contributor_code\":\"contributor1_code\",\"side_z_contributor\":\"contributor1_code\",\"side_a_pk\":\"11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9\",\"side_a_name\":\"device2_code\",\"side_a_iface_name\":\"eth0\",\"side_z_pk\":\"11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9\",\"side_z_name\":\"device2_code\",\"side_z_iface_name\":\"eth1\",\"link_type\":\"WAN\",\"bandwidth\":10000000000,\"mtu\":4500,\"delay_ns\":20000,\"jitter_ns\":1121,\"delay_override_ns\":0,\"tunnel_id\":1234,\"tunnel_net\":\"1.2.3.4/32\",\"desired_status\":\"Activated\",\"status\":\"Activated\",\"health\":\"ReadyForService\",\"owner\":\"11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9\",\"link_topologies\":\"default\",\"unicast_drained\":false}]\n");
        // Narrow output: drops side names, mtu, tunnel_net, owner; abbreviates
        // health/status; shortens headers; fits within 240 cols.
        let mut output = Vec::new();
        let res = block_on(
            ListLinkCliCommand {
                contributor: None,
                side_z_contributor: None,
                side_a: None,
                side_z: None,
                link_type: None,
                status: None,
                health: None,
                desired_status: None,
                code: None,
                topology: None,
                wan: false,
                dzx: false,
                json: false,
                json_compact: false,
                narrow: true,
            }
            .execute(&ctx, &client, &mut output),
        );
        assert!(res.is_ok());
        let output_str = String::from_utf8(output).unwrap();
        let header = output_str.lines().next().unwrap();
        for expected in [
            "account",
            "code",
            "contributor",
            "side_a_iface_name",
            "side_z_iface_name",
            "link_type",
            "bandwidth",
            "delay_ms",
            "jtr_ms",
            "dly_ovrd_ms",
            "tnl_id",
            "status",
            "health",
            "topos",
            "unicast_drained",
        ] {
            assert!(header.contains(expected), "missing header {expected}");
        }
        for hidden in [
            "side_a_name",
            "side_z_name",
            "mtu",
            "tunnel_net",
            "tunnel_id",
            "jitter_ms",
            "delay_override_ms",
            "link_topologies",
            "owner",
        ] {
            assert!(
                !header.contains(hidden),
                "narrow header should not contain {hidden}"
            );
        }
        // ReadyForService is abbreviated to "ready".
        assert!(!output_str.contains("ready-for-service"));
        for line in output_str.lines() {
            assert!(
                line.len() <= 240,
                "narrow line exceeds 240 cols: {}",
                line.len()
            );
        }
    }

    #[test]
    fn test_abbreviate_link_status_and_health() {
        use doublezero_serviceability::state::link::{LinkHealth, LinkStatus};
        assert_eq!(
            super::abbreviate_link_status(&LinkStatus::SoftDrained),
            "sft_drain"
        );
        assert_eq!(
            super::abbreviate_link_status(&LinkStatus::HardDrained),
            "hrd_drain"
        );
        assert_eq!(
            super::abbreviate_link_status(&LinkStatus::Activated),
            "activated"
        );
        assert_eq!(
            super::abbreviate_link_health(&LinkHealth::ReadyForService),
            "ready"
        );
        assert_eq!(
            super::abbreviate_link_health(&LinkHealth::Impaired),
            "impaired"
        );
        assert_eq!(
            super::abbreviate_link_health(&LinkHealth::Pending),
            "pending"
        );
    }

    #[test]
    fn test_cli_link_list_filtered_by_contributor() {
        let mut client = create_test_client();

        let contributor1_pk =
            Pubkey::from_str_const("HQ3UUt18uJqKaQFJhgV9zaTdQxUZjNrsKFgoEDquBkcx");
        let contributor1 = Contributor {
            account_type: AccountType::Contributor,
            index: 1,
            bump_seed: 2,
            reference_count: 0,
            code: "contributor1_code".to_string(),
            status: ContributorStatus::Activated,
            owner: contributor1_pk,
            ops_manager_pk: Pubkey::default(),
        };
        let contributor2_pk = Pubkey::new_unique();
        let contributor2 = Contributor {
            account_type: AccountType::Contributor,
            index: 2,
            bump_seed: 3,
            reference_count: 0,
            code: "contributor2_code".to_string(),
            status: ContributorStatus::Activated,
            owner: contributor2_pk,
            ops_manager_pk: Pubkey::default(),
        };

        let contributor1_for_list = contributor1.clone();
        let contributor2_for_list = contributor2.clone();
        client.expect_list_contributor().returning(move |_| {
            let mut contributors = HashMap::new();
            contributors.insert(contributor1_pk, contributor1_for_list.clone());
            contributors.insert(contributor2_pk, contributor2_for_list.clone());
            Ok(contributors)
        });

        let contributor_lookup = contributor1.clone();
        client
            .expect_get_contributor()
            .with(predicate::eq(GetContributorCommand {
                pubkey_or_code: "contributor1_code".to_string(),
            }))
            .returning(move |_| Ok((contributor1_pk, contributor_lookup.clone())));

        let location1_pubkey = Pubkey::new_unique();
        let location2_pubkey = Pubkey::new_unique();
        let exchange1_pubkey = Pubkey::new_unique();
        let exchange2_pubkey = Pubkey::new_unique();

        let device1_pubkey = Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9");
        let device1 = Device {
            account_type: AccountType::Device,
            index: 1,
            bump_seed: 2,
            reference_count: 0,
            code: "device1_code".to_string(),
            contributor_pk: contributor1_pk,
            location_pk: location1_pubkey,
            exchange_pk: exchange1_pubkey,
            device_type: DeviceType::Hybrid,
            public_ip: [1, 2, 3, 4].into(),
            dz_prefixes: "1.2.3.4/32".parse().unwrap(),
            status: DeviceStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9"),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "default".to_string(),
            interfaces: vec![],
            max_users: 255,
            users_count: 0,
            device_health: doublezero_serviceability::state::device::DeviceHealth::ReadyForUsers,
            desired_status:
                doublezero_serviceability::state::device::DeviceDesiredStatus::Activated,
            unicast_users_count: 0,
            multicast_subscribers_count: 0,
            max_unicast_users: 0,
            max_multicast_subscribers: 0,
            reserved_seats: 0,
            multicast_publishers_count: 0,
            max_multicast_publishers: 0,
            ..Default::default()
        };
        let device2_pubkey = Pubkey::new_unique();
        let device2 = Device {
            account_type: AccountType::Device,
            index: 2,
            bump_seed: 3,
            reference_count: 0,
            code: "device2_code".to_string(),
            contributor_pk: contributor2_pk,
            location_pk: location2_pubkey,
            exchange_pk: exchange2_pubkey,
            device_type: DeviceType::Hybrid,
            public_ip: [5, 6, 7, 8].into(),
            dz_prefixes: "5.6.7.8/32".parse().unwrap(),
            status: DeviceStatus::Activated,
            owner: Pubkey::new_unique(),
            metrics_publisher_pk: Pubkey::new_unique(),
            mgmt_vrf: "default".to_string(),
            interfaces: vec![],
            max_users: 255,
            users_count: 0,
            device_health: doublezero_serviceability::state::device::DeviceHealth::ReadyForUsers,
            desired_status:
                doublezero_serviceability::state::device::DeviceDesiredStatus::Activated,
            unicast_users_count: 0,
            multicast_subscribers_count: 0,
            max_unicast_users: 0,
            max_multicast_subscribers: 0,
            reserved_seats: 0,
            multicast_publishers_count: 0,
            max_multicast_publishers: 0,
            ..Default::default()
        };

        client.expect_list_device().returning(move |_| {
            let mut devices = HashMap::new();
            devices.insert(device1_pubkey, device1.clone());
            devices.insert(device2_pubkey, device2.clone());
            Ok(devices)
        });

        let tunnel1_pubkey = Pubkey::from_str_const("1111111FVAiSujNZVgYSc27t6zUTWoKfAGxbRzzPR");
        let tunnel1 = Link {
            account_type: AccountType::Link,
            index: 1,
            bump_seed: 2,
            code: "tunnel_code".to_string(),
            contributor_pk: contributor1_pk,
            side_a_pk: device1_pubkey,
            side_z_pk: device2_pubkey,
            link_type: LinkLinkType::WAN,
            bandwidth: 10_000_000_000,
            mtu: 4500,
            delay_ns: 20_000,
            jitter_ns: 1121,
            delay_override_ns: 0,
            tunnel_id: 1234,
            tunnel_net: "1.2.3.4/32".parse().unwrap(),
            status: LinkStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9"),
            side_a_iface_name: "eth0".to_string(),
            side_z_iface_name: "eth1".to_string(),
            link_health: doublezero_serviceability::state::link::LinkHealth::ReadyForService,
            desired_status: doublezero_serviceability::state::link::LinkDesiredStatus::Activated,

            link_topologies: Vec::new(),
            link_flags: 0,
        };
        let tunnel2_pubkey = Pubkey::new_unique();
        let tunnel2 = Link {
            account_type: AccountType::Link,
            index: 2,
            bump_seed: 3,
            code: "tunnel_code_two".to_string(),
            contributor_pk: contributor2_pk,
            side_a_pk: device2_pubkey,
            side_z_pk: device1_pubkey,
            link_type: LinkLinkType::WAN,
            bandwidth: 5_000_000_000,
            mtu: 1500,
            delay_ns: 40_000,
            jitter_ns: 2000,
            delay_override_ns: 0,
            tunnel_id: 5678,
            tunnel_net: "5.6.7.8/32".parse().unwrap(),
            status: LinkStatus::Activated,
            owner: Pubkey::new_unique(),
            side_a_iface_name: "eth2".to_string(),
            side_z_iface_name: "eth3".to_string(),
            link_health: doublezero_serviceability::state::link::LinkHealth::ReadyForService,
            desired_status: doublezero_serviceability::state::link::LinkDesiredStatus::Activated,

            link_topologies: Vec::new(),
            link_flags: 0,
        };

        client.expect_list_link().returning(move |_| {
            let mut tunnels = HashMap::new();
            tunnels.insert(tunnel1_pubkey, tunnel1.clone());
            tunnels.insert(tunnel2_pubkey, tunnel2.clone());
            Ok(tunnels)
        });
        client
            .expect_list_topology()
            .returning(|_| Ok(HashMap::new()));

        let ctx = cli_context_default_for_tests();

        let mut output = Vec::new();
        let res = block_on(
            ListLinkCliCommand {
                contributor: Some("contributor1_code".to_string()),
                side_z_contributor: None,
                side_a: None,
                side_z: None,
                link_type: None,
                status: None,
                health: None,
                desired_status: None,
                code: None,
                topology: None,
                wan: false,
                dzx: false,
                json: false,
                json_compact: false,
                narrow: false,
            }
            .execute(&ctx, &client, &mut output),
        );
        assert!(res.is_ok());

        let output_str = String::from_utf8(output).unwrap();
        assert!(output_str.contains("tunnel_code"));
        assert!(!output_str.contains("tunnel_code_two"));
    }

    #[test]
    fn test_cli_link_list_filter_by_link_type() {
        let mut client = create_test_client();

        let contributor_pk = Pubkey::from_str_const("HQ3UUt18uJqKaQFJhgV9zaTdQxUZjNrsKFgoEDquBkcx");
        let contributor = Contributor {
            account_type: AccountType::Contributor,
            index: 1,
            bump_seed: 2,
            reference_count: 0,
            code: "contributor1_code".to_string(),
            status: ContributorStatus::Activated,
            owner: contributor_pk,
            ops_manager_pk: Pubkey::default(),
        };

        client.expect_list_contributor().returning(move |_| {
            let mut contributors = HashMap::new();
            contributors.insert(contributor_pk, contributor.clone());
            Ok(contributors)
        });

        let device1_pubkey = Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9");
        let device1 = Device {
            account_type: AccountType::Device,
            index: 1,
            bump_seed: 2,
            reference_count: 0,
            code: "device1_code".to_string(),
            contributor_pk,
            location_pk: Pubkey::new_unique(),
            exchange_pk: Pubkey::new_unique(),
            device_type: DeviceType::Hybrid,
            public_ip: [1, 2, 3, 4].into(),
            dz_prefixes: "1.2.3.4/32".parse().unwrap(),
            status: DeviceStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9"),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "default".to_string(),
            interfaces: vec![],
            max_users: 255,
            users_count: 0,
            device_health: doublezero_serviceability::state::device::DeviceHealth::ReadyForUsers,
            desired_status:
                doublezero_serviceability::state::device::DeviceDesiredStatus::Activated,
            unicast_users_count: 0,
            multicast_subscribers_count: 0,
            max_unicast_users: 0,
            max_multicast_subscribers: 0,
            reserved_seats: 0,
            multicast_publishers_count: 0,
            max_multicast_publishers: 0,
            ..Default::default()
        };

        let device2_pubkey = Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzoa");
        let device2 = Device {
            account_type: AccountType::Device,
            index: 2,
            bump_seed: 3,
            reference_count: 0,
            code: "device2_code".to_string(),
            contributor_pk,
            location_pk: Pubkey::new_unique(),
            exchange_pk: Pubkey::new_unique(),
            device_type: DeviceType::Hybrid,
            public_ip: [5, 6, 7, 8].into(),
            dz_prefixes: "5.6.7.8/32".parse().unwrap(),
            status: DeviceStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzoa"),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "default".to_string(),
            interfaces: vec![],
            max_users: 255,
            users_count: 0,
            device_health: doublezero_serviceability::state::device::DeviceHealth::ReadyForUsers,
            desired_status:
                doublezero_serviceability::state::device::DeviceDesiredStatus::Activated,
            unicast_users_count: 0,
            multicast_subscribers_count: 0,
            max_unicast_users: 0,
            max_multicast_subscribers: 0,
            reserved_seats: 0,
            multicast_publishers_count: 0,
            max_multicast_publishers: 0,
            ..Default::default()
        };

        client.expect_list_device().returning(move |_| {
            let mut devices = HashMap::new();
            devices.insert(device1_pubkey, device1.clone());
            devices.insert(device2_pubkey, device2.clone());
            Ok(devices)
        });

        let link1_pubkey = Pubkey::from_str_const("1111111FVAiSujNZVgYSc27t6zUTWoKfAGxbRzzPR");
        let link1 = Link {
            account_type: AccountType::Link,
            index: 1,
            bump_seed: 2,
            code: "wan_link".to_string(),
            contributor_pk,
            side_a_pk: device1_pubkey,
            side_z_pk: device2_pubkey,
            link_type: LinkLinkType::WAN,
            bandwidth: 10_000_000_000,
            mtu: 4500,
            delay_ns: 20_000,
            jitter_ns: 1121,
            delay_override_ns: 0,
            tunnel_id: 1234,
            tunnel_net: "1.2.3.4/32".parse().unwrap(),
            status: LinkStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9"),
            side_a_iface_name: "eth0".to_string(),
            side_z_iface_name: "eth1".to_string(),
            link_health: doublezero_serviceability::state::link::LinkHealth::ReadyForService,
            desired_status: doublezero_serviceability::state::link::LinkDesiredStatus::Activated,

            link_topologies: Vec::new(),
            link_flags: 0,
        };

        let link2_pubkey = Pubkey::from_str_const("1111111FVAiSujNZVgYSc27t6zUTWoKfAGxbRzzPS");
        let link2 = Link {
            account_type: AccountType::Link,
            index: 2,
            bump_seed: 3,
            code: "dzx_link".to_string(),
            contributor_pk,
            side_a_pk: device1_pubkey,
            side_z_pk: device2_pubkey,
            link_type: LinkLinkType::DZX,
            bandwidth: 5_000_000_000,
            mtu: 1500,
            delay_ns: 10_000,
            jitter_ns: 500,
            delay_override_ns: 0,
            tunnel_id: 5678,
            tunnel_net: "5.6.7.8/32".parse().unwrap(),
            status: LinkStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9"),
            side_a_iface_name: "eth2".to_string(),
            side_z_iface_name: "eth3".to_string(),
            link_health: doublezero_serviceability::state::link::LinkHealth::ReadyForService,
            desired_status: doublezero_serviceability::state::link::LinkDesiredStatus::Activated,

            link_topologies: Vec::new(),
            link_flags: 0,
        };

        client.expect_list_link().returning(move |_| {
            let mut links = HashMap::new();
            links.insert(link1_pubkey, link1.clone());
            links.insert(link2_pubkey, link2.clone());
            Ok(links)
        });
        client
            .expect_list_topology()
            .returning(|_| Ok(HashMap::new()));

        // Test filter by link_type=WAN (should return only link1)
        let ctx = cli_context_default_for_tests();
        let mut output = Vec::new();
        let res = block_on(
            ListLinkCliCommand {
                contributor: None,
                side_z_contributor: None,
                side_a: None,
                side_z: None,
                link_type: Some("WAN".to_string()),
                status: None,
                health: None,
                desired_status: None,
                code: None,
                topology: None,
                wan: false,
                dzx: false,
                json: false,
                json_compact: true,
                narrow: false,
            }
            .execute(&ctx, &client, &mut output),
        );
        assert!(res.is_ok());
        let output_str = String::from_utf8(output).unwrap();
        assert!(output_str.contains("wan_link"));
        assert!(!output_str.contains("dzx_link"));
    }

    #[test]
    fn test_cli_link_list_filter_by_side_a() {
        let mut client = create_test_client();

        let contributor_pk = Pubkey::from_str_const("HQ3UUt18uJqKaQFJhgV9zaTdQxUZjNrsKFgoEDquBkcx");
        let contributor = Contributor {
            account_type: AccountType::Contributor,
            index: 1,
            bump_seed: 2,
            reference_count: 0,
            code: "contributor1_code".to_string(),
            status: ContributorStatus::Activated,
            owner: contributor_pk,
            ops_manager_pk: Pubkey::default(),
        };

        client.expect_list_contributor().returning(move |_| {
            let mut contributors = HashMap::new();
            contributors.insert(contributor_pk, contributor.clone());
            Ok(contributors)
        });

        let device1_pubkey = Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9");
        let device1 = Device {
            account_type: AccountType::Device,
            index: 1,
            bump_seed: 2,
            reference_count: 0,
            code: "device_ams".to_string(),
            contributor_pk,
            location_pk: Pubkey::new_unique(),
            exchange_pk: Pubkey::new_unique(),
            device_type: DeviceType::Hybrid,
            public_ip: [1, 2, 3, 4].into(),
            dz_prefixes: "1.2.3.4/32".parse().unwrap(),
            status: DeviceStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9"),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "default".to_string(),
            interfaces: vec![],
            max_users: 255,
            users_count: 0,
            device_health: doublezero_serviceability::state::device::DeviceHealth::ReadyForUsers,
            desired_status:
                doublezero_serviceability::state::device::DeviceDesiredStatus::Activated,
            unicast_users_count: 0,
            multicast_subscribers_count: 0,
            max_unicast_users: 0,
            max_multicast_subscribers: 0,
            reserved_seats: 0,
            multicast_publishers_count: 0,
            max_multicast_publishers: 0,
            ..Default::default()
        };

        let device2_pubkey = Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzoa");
        let device2 = Device {
            account_type: AccountType::Device,
            index: 2,
            bump_seed: 3,
            reference_count: 0,
            code: "device_nyc".to_string(),
            contributor_pk,
            location_pk: Pubkey::new_unique(),
            exchange_pk: Pubkey::new_unique(),
            device_type: DeviceType::Hybrid,
            public_ip: [5, 6, 7, 8].into(),
            dz_prefixes: "5.6.7.8/32".parse().unwrap(),
            status: DeviceStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzoa"),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "default".to_string(),
            interfaces: vec![],
            max_users: 255,
            users_count: 0,
            device_health: doublezero_serviceability::state::device::DeviceHealth::ReadyForUsers,
            desired_status:
                doublezero_serviceability::state::device::DeviceDesiredStatus::Activated,
            unicast_users_count: 0,
            multicast_subscribers_count: 0,
            max_unicast_users: 0,
            max_multicast_subscribers: 0,
            reserved_seats: 0,
            multicast_publishers_count: 0,
            max_multicast_publishers: 0,
            ..Default::default()
        };

        client.expect_list_device().returning(move |_| {
            let mut devices = HashMap::new();
            devices.insert(device1_pubkey, device1.clone());
            devices.insert(device2_pubkey, device2.clone());
            Ok(devices)
        });

        let link1_pubkey = Pubkey::from_str_const("1111111FVAiSujNZVgYSc27t6zUTWoKfAGxbRzzPR");
        let link1 = Link {
            account_type: AccountType::Link,
            index: 1,
            bump_seed: 2,
            code: "link_ams_to_nyc".to_string(),
            contributor_pk,
            side_a_pk: device1_pubkey,
            side_z_pk: device2_pubkey,
            link_type: LinkLinkType::WAN,
            bandwidth: 10_000_000_000,
            mtu: 4500,
            delay_ns: 20_000,
            jitter_ns: 1121,
            delay_override_ns: 0,
            tunnel_id: 1234,
            tunnel_net: "1.2.3.4/32".parse().unwrap(),
            status: LinkStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9"),
            side_a_iface_name: "eth0".to_string(),
            side_z_iface_name: "eth1".to_string(),
            link_health: doublezero_serviceability::state::link::LinkHealth::ReadyForService,
            desired_status: doublezero_serviceability::state::link::LinkDesiredStatus::Activated,

            link_topologies: Vec::new(),
            link_flags: 0,
        };

        let link2_pubkey = Pubkey::from_str_const("1111111FVAiSujNZVgYSc27t6zUTWoKfAGxbRzzPS");
        let link2 = Link {
            account_type: AccountType::Link,
            index: 2,
            bump_seed: 3,
            code: "link_nyc_to_ams".to_string(),
            contributor_pk,
            side_a_pk: device2_pubkey,
            side_z_pk: device1_pubkey,
            link_type: LinkLinkType::WAN,
            bandwidth: 5_000_000_000,
            mtu: 1500,
            delay_ns: 10_000,
            jitter_ns: 500,
            delay_override_ns: 0,
            tunnel_id: 5678,
            tunnel_net: "5.6.7.8/32".parse().unwrap(),
            status: LinkStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9"),
            side_a_iface_name: "eth2".to_string(),
            side_z_iface_name: "eth3".to_string(),
            link_health: doublezero_serviceability::state::link::LinkHealth::ReadyForService,
            desired_status: doublezero_serviceability::state::link::LinkDesiredStatus::Activated,

            link_topologies: Vec::new(),
            link_flags: 0,
        };

        client.expect_list_link().returning(move |_| {
            let mut links = HashMap::new();
            links.insert(link1_pubkey, link1.clone());
            links.insert(link2_pubkey, link2.clone());
            Ok(links)
        });
        client
            .expect_list_topology()
            .returning(|_| Ok(HashMap::new()));

        // Test filter by side_a=device_ams (should return only link1)
        let ctx = cli_context_default_for_tests();
        let mut output = Vec::new();
        let res = block_on(
            ListLinkCliCommand {
                contributor: None,
                side_z_contributor: None,
                side_a: Some("device_ams".to_string()),
                side_z: None,
                link_type: None,
                status: None,
                health: None,
                desired_status: None,
                code: None,
                topology: None,
                wan: false,
                dzx: false,
                json: false,
                json_compact: true,
                narrow: false,
            }
            .execute(&ctx, &client, &mut output),
        );
        assert!(res.is_ok());
        let output_str = String::from_utf8(output).unwrap();
        assert!(output_str.contains("link_ams_to_nyc"));
        assert!(!output_str.contains("link_nyc_to_ams"));
    }

    #[test]
    fn test_cli_link_list_filter_by_code() {
        let mut client = create_test_client();

        let contributor_pk = Pubkey::from_str_const("HQ3UUt18uJqKaQFJhgV9zaTdQxUZjNrsKFgoEDquBkcx");
        let contributor = Contributor {
            account_type: AccountType::Contributor,
            index: 1,
            bump_seed: 2,
            reference_count: 0,
            code: "contributor1_code".to_string(),
            status: ContributorStatus::Activated,
            owner: contributor_pk,
            ops_manager_pk: Pubkey::default(),
        };

        client.expect_list_contributor().returning(move |_| {
            let mut contributors = HashMap::new();
            contributors.insert(contributor_pk, contributor.clone());
            Ok(contributors)
        });

        let device1_pubkey = Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9");
        let device1 = Device {
            account_type: AccountType::Device,
            index: 1,
            bump_seed: 2,
            reference_count: 0,
            code: "device1_code".to_string(),
            contributor_pk,
            location_pk: Pubkey::new_unique(),
            exchange_pk: Pubkey::new_unique(),
            device_type: DeviceType::Hybrid,
            public_ip: [1, 2, 3, 4].into(),
            dz_prefixes: "1.2.3.4/32".parse().unwrap(),
            status: DeviceStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9"),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "default".to_string(),
            interfaces: vec![],
            max_users: 255,
            users_count: 0,
            device_health: doublezero_serviceability::state::device::DeviceHealth::ReadyForUsers,
            desired_status:
                doublezero_serviceability::state::device::DeviceDesiredStatus::Activated,
            unicast_users_count: 0,
            multicast_subscribers_count: 0,
            max_unicast_users: 0,
            max_multicast_subscribers: 0,
            reserved_seats: 0,
            multicast_publishers_count: 0,
            max_multicast_publishers: 0,
            ..Default::default()
        };

        client.expect_list_device().returning(move |_| {
            let mut devices = HashMap::new();
            devices.insert(device1_pubkey, device1.clone());
            Ok(devices)
        });

        let link1_pubkey = Pubkey::from_str_const("1111111FVAiSujNZVgYSc27t6zUTWoKfAGxbRzzPR");
        let link1 = Link {
            account_type: AccountType::Link,
            index: 1,
            bump_seed: 2,
            code: "production-link-001".to_string(),
            contributor_pk,
            side_a_pk: device1_pubkey,
            side_z_pk: device1_pubkey,
            link_type: LinkLinkType::WAN,
            bandwidth: 10_000_000_000,
            mtu: 4500,
            delay_ns: 20_000,
            jitter_ns: 1121,
            delay_override_ns: 0,
            tunnel_id: 1234,
            tunnel_net: "1.2.3.4/32".parse().unwrap(),
            status: LinkStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9"),
            side_a_iface_name: "eth0".to_string(),
            side_z_iface_name: "eth1".to_string(),
            link_health: doublezero_serviceability::state::link::LinkHealth::ReadyForService,
            desired_status: doublezero_serviceability::state::link::LinkDesiredStatus::Activated,

            link_topologies: Vec::new(),
            link_flags: 0,
        };

        let link2_pubkey = Pubkey::from_str_const("1111111FVAiSujNZVgYSc27t6zUTWoKfAGxbRzzPS");
        let link2 = Link {
            account_type: AccountType::Link,
            index: 2,
            bump_seed: 3,
            code: "staging-link-002".to_string(),
            contributor_pk,
            side_a_pk: device1_pubkey,
            side_z_pk: device1_pubkey,
            link_type: LinkLinkType::WAN,
            bandwidth: 5_000_000_000,
            mtu: 1500,
            delay_ns: 10_000,
            jitter_ns: 500,
            delay_override_ns: 0,
            tunnel_id: 5678,
            tunnel_net: "5.6.7.8/32".parse().unwrap(),
            status: LinkStatus::Activated,
            owner: Pubkey::from_str_const("11111115q4EpJaTXAZWpCg3J2zppWGSZ46KXozzo9"),
            side_a_iface_name: "eth2".to_string(),
            side_z_iface_name: "eth3".to_string(),
            link_health: doublezero_serviceability::state::link::LinkHealth::ReadyForService,
            desired_status: doublezero_serviceability::state::link::LinkDesiredStatus::Activated,

            link_topologies: Vec::new(),
            link_flags: 0,
        };

        client.expect_list_link().returning(move |_| {
            let mut links = HashMap::new();
            links.insert(link1_pubkey, link1.clone());
            links.insert(link2_pubkey, link2.clone());
            Ok(links)
        });
        client
            .expect_list_topology()
            .returning(|_| Ok(HashMap::new()));

        // Test filter by code=production (should return only link1)
        let ctx = cli_context_default_for_tests();
        let mut output = Vec::new();
        let res = block_on(
            ListLinkCliCommand {
                contributor: None,
                side_z_contributor: None,
                side_a: None,
                side_z: None,
                link_type: None,
                status: None,
                health: None,
                desired_status: None,
                code: Some("production".to_string()),
                topology: None,
                wan: false,
                dzx: false,
                json: false,
                json_compact: true,
                narrow: false,
            }
            .execute(&ctx, &client, &mut output),
        );
        assert!(res.is_ok());
        let output_str = String::from_utf8(output).unwrap();
        assert!(output_str.contains("production-link-001"));
        assert!(!output_str.contains("staging-link-002"));
    }

    /// Payer that `create_test_client` returns from `get_payer`.
    const TEST_PAYER: Pubkey =
        Pubkey::from_str_const("DDddB7bhR9azxLAUEH7ZVtW168wRdreiDKhi4McDfKZt");

    fn empty_list_cmd() -> ListLinkCliCommand {
        ListLinkCliCommand {
            contributor: None,
            side_z_contributor: None,
            side_a: None,
            side_z: None,
            link_type: None,
            status: None,
            health: None,
            desired_status: None,
            code: None,
            topology: None,
            wan: false,
            dzx: false,
            json: false,
            json_compact: false,
            narrow: false,
        }
    }

    fn dzx_contributor(code: &str, owner: Pubkey) -> Contributor {
        Contributor {
            account_type: AccountType::Contributor,
            index: 1,
            bump_seed: 1,
            reference_count: 0,
            code: code.to_string(),
            status: ContributorStatus::Activated,
            owner,
            ops_manager_pk: Pubkey::default(),
        }
    }

    fn dzx_device(code: &str, contributor_pk: Pubkey) -> Device {
        Device {
            account_type: AccountType::Device,
            code: code.to_string(),
            contributor_pk,
            device_type: DeviceType::Hybrid,
            status: DeviceStatus::Activated,
            ..Default::default()
        }
    }

    fn dzx_link(
        code: &str,
        contributor_pk: Pubkey,
        side_a_pk: Pubkey,
        side_z_pk: Pubkey,
        link_type: LinkLinkType,
        status: LinkStatus,
    ) -> Link {
        Link {
            account_type: AccountType::Link,
            index: 1,
            bump_seed: 1,
            code: code.to_string(),
            contributor_pk,
            side_a_pk,
            side_z_pk,
            link_type,
            bandwidth: 10_000_000_000,
            mtu: 9000,
            delay_ns: 0,
            jitter_ns: 0,
            delay_override_ns: 0,
            tunnel_id: 0,
            tunnel_net: "0.0.0.0/0".parse().unwrap(),
            status,
            owner: Pubkey::new_unique(),
            side_a_iface_name: "Ethernet1".to_string(),
            side_z_iface_name: String::new(),
            link_health: doublezero_serviceability::state::link::LinkHealth::Pending,
            desired_status: doublezero_serviceability::state::link::LinkDesiredStatus::Activated,
            link_topologies: Vec::new(),
            link_flags: 0,
        }
    }

    /// Two contributors, "alpha" (owned by the payer) and "beta", one device
    /// each, and four links:
    /// - `alpha-to-beta`: DZX requested by alpha, awaiting beta's accept.
    /// - `beta-to-alpha`: DZX requested by beta, awaiting alpha's accept.
    /// - `beta-to-alpha-done`: DZX requested by beta, already accepted.
    /// - `alpha-wan`: WAN link from alpha to beta.
    fn dzx_test_client() -> crate::doublezerocommand::MockCliCommand {
        let mut client = create_test_client();

        let alpha_pk = Pubkey::new_unique();
        let beta_pk = Pubkey::new_unique();
        let alpha = dzx_contributor("alpha", TEST_PAYER);
        let beta = dzx_contributor("beta", Pubkey::new_unique());
        let contributors = HashMap::from([(alpha_pk, alpha), (beta_pk, beta.clone())]);
        client
            .expect_list_contributor()
            .returning(move |_| Ok(contributors.clone()));
        client
            .expect_get_contributor()
            .with(predicate::eq(GetContributorCommand {
                pubkey_or_code: "beta".to_string(),
            }))
            .returning(move |_| Ok((beta_pk, beta.clone())));

        let dev_a_pk = Pubkey::new_unique();
        let dev_b_pk = Pubkey::new_unique();
        let devices = HashMap::from([
            (dev_a_pk, dzx_device("dev-alpha", alpha_pk)),
            (dev_b_pk, dzx_device("dev-beta", beta_pk)),
        ]);
        client
            .expect_list_device()
            .returning(move |_| Ok(devices.clone()));

        let links = HashMap::from([
            (
                Pubkey::new_unique(),
                dzx_link(
                    "alpha-to-beta",
                    alpha_pk,
                    dev_a_pk,
                    dev_b_pk,
                    LinkLinkType::DZX,
                    LinkStatus::Requested,
                ),
            ),
            (
                Pubkey::new_unique(),
                dzx_link(
                    "beta-to-alpha",
                    beta_pk,
                    dev_b_pk,
                    dev_a_pk,
                    LinkLinkType::DZX,
                    LinkStatus::Requested,
                ),
            ),
            (
                Pubkey::new_unique(),
                dzx_link(
                    "beta-to-alpha-done",
                    beta_pk,
                    dev_b_pk,
                    dev_a_pk,
                    LinkLinkType::DZX,
                    LinkStatus::Activated,
                ),
            ),
            (
                Pubkey::new_unique(),
                dzx_link(
                    "alpha-wan",
                    alpha_pk,
                    dev_a_pk,
                    dev_b_pk,
                    LinkLinkType::WAN,
                    LinkStatus::Activated,
                ),
            ),
        ]);
        client
            .expect_list_link()
            .returning(move |_| Ok(links.clone()));
        client
            .expect_list_topology()
            .returning(|_| Ok(HashMap::new()));
        client
    }

    fn run_list(
        client: &crate::doublezerocommand::MockCliCommand,
        cmd: ListLinkCliCommand,
    ) -> String {
        let ctx = cli_context_default_for_tests();
        let mut output = Vec::new();
        block_on(cmd.execute(&ctx, client, &mut output)).unwrap();
        String::from_utf8(output).unwrap()
    }

    /// Link codes of the JSON rows, sorted.
    fn json_codes(output: &str) -> Vec<String> {
        let rows: Vec<serde_json::Value> = serde_json::from_str(output).unwrap();
        let mut codes: Vec<String> = rows
            .iter()
            .map(|r| r["code"].as_str().unwrap().to_string())
            .collect();
        codes.sort();
        codes
    }

    #[test]
    fn test_cli_link_list_dzx_pending_my_accept() {
        let client = dzx_test_client();
        let output = run_list(
            &client,
            ListLinkCliCommand {
                side_z_contributor: Some("me".to_string()),
                status: Some("requested".to_string()),
                dzx: true,
                json_compact: true,
                ..empty_list_cmd()
            },
        );
        assert_eq!(json_codes(&output), vec!["beta-to-alpha"]);
    }

    #[test]
    fn test_cli_link_list_dzx_my_unaccepted_requests() {
        let client = dzx_test_client();
        let output = run_list(
            &client,
            ListLinkCliCommand {
                contributor: Some("me".to_string()),
                status: Some("requested".to_string()),
                dzx: true,
                json_compact: true,
                ..empty_list_cmd()
            },
        );
        assert_eq!(json_codes(&output), vec!["alpha-to-beta"]);
    }

    #[test]
    fn test_cli_link_list_filter_by_side_z_contributor_code() {
        let client = dzx_test_client();
        let output = run_list(
            &client,
            ListLinkCliCommand {
                side_z_contributor: Some("beta".to_string()),
                json_compact: true,
                ..empty_list_cmd()
            },
        );
        assert_eq!(json_codes(&output), vec!["alpha-to-beta", "alpha-wan"]);
    }

    #[test]
    fn test_cli_link_list_shows_side_z_contributor() {
        let client = dzx_test_client();

        let output = run_list(
            &client,
            ListLinkCliCommand {
                code: Some("alpha-to-beta".to_string()),
                json_compact: true,
                ..empty_list_cmd()
            },
        );
        let rows: Vec<serde_json::Value> = serde_json::from_str(&output).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["contributor_code"], "alpha");
        assert_eq!(rows[0]["side_z_contributor"], "beta");
        assert_eq!(rows[0]["status"], "Requested");

        let table = run_list(
            &client,
            ListLinkCliCommand {
                code: Some("alpha-to-beta".to_string()),
                ..empty_list_cmd()
            },
        );
        let header = table.lines().next().unwrap();
        assert!(header.contains("| contributor | side_z_contributor |"));
        let row = table.lines().nth(1).unwrap();
        assert!(row.contains("| alpha       | beta               |"));
        assert!(row.contains("requested"));

        let narrow = run_list(
            &client,
            ListLinkCliCommand {
                code: Some("alpha-to-beta".to_string()),
                narrow: true,
                ..empty_list_cmd()
            },
        );
        let cells =
            |line: &str| -> Vec<String> { line.split('|').map(|c| c.trim().to_string()).collect() };
        let header = cells(narrow.lines().next().unwrap());
        let row = cells(narrow.lines().nth(1).unwrap());
        assert_eq!(header[2], "contributor");
        assert_eq!(header[3], "z_contributor");
        assert_eq!(row[1], "alpha-to-beta");
        assert_eq!(row[2], "alpha");
        assert_eq!(row[3], "beta");
    }

    #[test]
    fn test_cli_link_list_me_without_contributor_fails() {
        // A payer that owns no contributor gets a clear error.
        let mut client = create_test_client();
        client
            .expect_list_contributor()
            .returning(|_| Ok(HashMap::new()));
        client
            .expect_list_device()
            .returning(|_| Ok(HashMap::new()));
        client.expect_list_link().returning(|_| Ok(HashMap::new()));
        client
            .expect_list_topology()
            .returning(|_| Ok(HashMap::new()));

        let ctx = cli_context_default_for_tests();
        let mut output = Vec::new();
        let err = block_on(
            ListLinkCliCommand {
                side_z_contributor: Some("me".to_string()),
                ..empty_list_cmd()
            }
            .execute(&ctx, &client, &mut output),
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("No contributor is owned by {TEST_PAYER}")
        );
    }
}
