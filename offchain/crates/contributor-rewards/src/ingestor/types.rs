use std::{
    collections::BTreeMap,
    fmt::{Display, Formatter},
};

use anyhow::{Result, bail};
use chrono::{DateTime, Utc};
use doublezero_program_common::serializer;
use doublezero_serviceability::state::{
    accesspass::AccessPass as DZAccessPass,
    contributor::Contributor as DZContributor,
    device::Device as DZDevice,
    exchange::Exchange as DZExchange,
    interface::{CURRENT_INTERFACE_SCHEMA_VERSION, INTERFACE_MTU},
    link::Link as DZLink,
    location::Location as DZLocation,
    multicastgroup::MulticastGroup as DZMulticastGroup,
    user::User as DZUser,
};
use doublezero_telemetry::state::{
    device_latency_samples::DeviceLatencySamples, internet_latency_samples::InternetLatencySamples,
};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use solana_sdk::{account::Account, pubkey::Pubkey};

pub type KeyedAccounts = Vec<(Pubkey, Account)>;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct FetchData {
    pub dz_serviceability: DZServiceabilityData,
    pub dz_telemetry: DZDTelemetryData,
    pub dz_internet: DZInternetData,
    /// Metro (city) prices from the settings, taken when the snapshot is made.
    /// Key: exchange pubkey, Value: price in whole USDC dollars.
    #[serde(
        default,
        serialize_with = "serializer::serialize_pubkey_btreemap",
        deserialize_with = "serializer::deserialize_pubkey_btreemap"
    )]
    pub metro_prices: BTreeMap<Pubkey, u16>,
    pub start_us: u64,
    pub end_us: u64,
    pub fetched_at: DateTime<Utc>,
}

impl Display for FetchData {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "FetchData ({} to {}): locations={}, exchanges={}, devices={}, links={}, users={}, multicast_groups={}, telemetry_samples={}, internet_samples={}, metro_prices={}",
            self.start_us,
            self.end_us,
            self.dz_serviceability.locations.len(),
            self.dz_serviceability.exchanges.len(),
            self.dz_serviceability.devices.len(),
            self.dz_serviceability.links.len(),
            self.dz_serviceability.users.len(),
            self.dz_serviceability.multicast_groups.len(),
            self.dz_telemetry.device_latency_samples.len(),
            self.dz_internet.internet_latency_samples.len(),
            self.metro_prices.len(),
        )
    }
}

impl FetchData {
    pub fn get_device_location(&self, device_pubkey: &Pubkey) -> Option<&DZLocation> {
        self.dz_serviceability
            .devices
            .get(device_pubkey)
            .map(|device| device.location_pk)
            .and_then(|loc_pk| self.dz_serviceability.locations.get(&loc_pk))
    }

    pub fn get_device_by_code(&self, code: &str) -> Option<&DZDevice> {
        self.dz_serviceability
            .devices
            .values()
            .find(|d| d.code == code)
    }

    pub fn get_location_by_code(&self, code: &str) -> Option<&DZLocation> {
        self.dz_serviceability
            .locations
            .values()
            .find(|l| l.code == code)
    }

    pub fn get_link_devices(&self, link: &DZLink) -> (Option<&DZDevice>, Option<&DZDevice>) {
        let from_device = self.dz_serviceability.devices.get(&link.side_a_pk);
        let to_device = self.dz_serviceability.devices.get(&link.side_z_pk);
        (from_device, to_device)
    }
}

/// Apply compatibility migrations to snapshot/fetch-data JSON before deserializing.
///
/// This keeps snapshots produced by older binaries readable after bumping
/// `doublezero-serviceability` to account layouts with newly serialized fields.
pub fn apply_json_compat_migrations(value: &mut Value) {
    if let Some(serviceability) = value.get_mut("dz_serviceability") {
        apply_serviceability_json_compat_migrations(serviceability);
    }

    if let Some(serviceability) = value
        .get_mut("fetch_data")
        .and_then(|fetch_data| fetch_data.get_mut("dz_serviceability"))
    {
        apply_serviceability_json_compat_migrations(serviceability);
    }
}

fn apply_serviceability_json_compat_migrations(serviceability: &mut Value) {
    // doublezero-serviceability v0.19 added these Link fields. Historical
    // snapshots serialized before that bump do not contain them; default them to
    // the same values used by onchain/Borsh deserialization for absent tails.
    if let Some(links) = serviceability
        .get_mut("links")
        .and_then(|links| links.as_object_mut())
    {
        for link in links.values_mut().filter_map(|link| link.as_object_mut()) {
            link.entry("link_topologies")
                .or_insert_with(|| Value::Array(Vec::new()));
            link.entry("link_flags")
                .or_insert_with(|| Value::Number(0.into()));
        }
    }

    // doublezero-serviceability v0.20 added durable tunnel/BGP state to User;
    // client/v0.25.0 then appended `bgp_rtt_ns`, and #4030 (per-feed EdgeSeat
    // billing) appended `feed_pk`, which malbeclabs/infra#2114 replaced with the
    // plural `feed_pks` so one user can hold several feeds. All default to the
    // same values onchain/Borsh deserialization uses for absent tails.
    if let Some(users) = serviceability
        .get_mut("users")
        .and_then(|users| users.as_object_mut())
    {
        for user in users.values_mut().filter_map(|user| user.as_object_mut()) {
            user.entry("tunnel_endpoint")
                .or_insert_with(|| Value::String("0.0.0.0".to_string()));
            user.entry("tunnel_flags")
                .or_insert_with(|| Value::Number(0.into()));
            user.entry("bgp_status")
                .or_insert_with(|| Value::String("Unknown".to_string()));
            user.entry("last_bgp_up_at")
                .or_insert_with(|| Value::Number(0.into()));
            user.entry("last_bgp_reported_at")
                .or_insert_with(|| Value::Number(0.into()));
            user.entry("bgp_rtt_ns")
                .or_insert_with(|| Value::Number(0.into()));
            // infra#3706 appended `holds_pass_seat`. Every multicast user in an older snapshot
            // raised the pass-wide count. The onchain decoder also reads a missing value as true.
            user.entry("holds_pass_seat").or_insert(Value::Bool(true));
            // A snapshot from before infra#2114 carries the singular key, where the
            // default value meant the user held no feed. Fold it into the list so
            // both eras land on the shape the current struct reads. Like
            // `publishers` and `subscribers`, the list serializes as one
            // comma-separated string rather than a JSON array, so an absent feed
            // is the empty string.
            let legacy_feed_pk = user.remove("feed_pk");
            user.entry("feed_pks").or_insert_with(|| {
                match legacy_feed_pk.as_ref().and_then(Value::as_str) {
                    Some(key) if key != Pubkey::default().to_string() => {
                        Value::String(key.to_string())
                    }
                    _ => Value::String(String::new()),
                }
            });
        }
    }

    // doublezero-serviceability client/v0.27.1 appended per-pass EdgeSeat
    // user counters/limits to AccessPass. Historical snapshots serialized
    // before that bump do not contain them; default them to the same values used
    // by onchain/Borsh deserialization for absent tails.
    if let Some(access_passes) = serviceability
        .get_mut("access_passes")
        .and_then(|access_passes| access_passes.as_object_mut())
    {
        for access_pass in access_passes
            .values_mut()
            .filter_map(|access_pass| access_pass.as_object_mut())
        {
            access_pass
                .entry("unicast_user_count")
                .or_insert_with(|| Value::Number(0.into()));
            access_pass
                .entry("max_unicast_users")
                .or_insert_with(|| Value::Number(1.into()));
            // The Rust field is `public_multicast_user_count`, and its JSON name stays
            // `multicast_user_count`.
            access_pass
                .entry("multicast_user_count")
                .or_insert_with(|| Value::Number(0.into()));
            access_pass
                .entry("max_multicast_users")
                .or_insert_with(|| Value::Number(1.into()));

            // Snapshots captured before doublezero-serviceability#3831 carry the
            // pre-rename variant name.
            if access_pass.get("status").and_then(Value::as_str) == Some("Expired") {
                access_pass.insert(
                    "status".to_string(),
                    Value::String("ExpiredDeprecated".to_string()),
                );
            }
        }
    }

    // A8 appended `bond_ref` to MulticastGroup: the BuilderBond that created a
    // group, zero for one an admin created. Snapshots taken before the field was
    // renamed carry it as `stake_ref`. Older snapshots predate it, and every
    // group in them was created by an admin, so default it to the zero key, as
    // onchain/Borsh deserialization does for the absent tail.
    if let Some(groups) = serviceability
        .get_mut("multicast_groups")
        .and_then(|groups| groups.as_object_mut())
    {
        for group in groups
            .values_mut()
            .filter_map(|group| group.as_object_mut())
        {
            let legacy_stake_ref = group.remove("stake_ref");
            group.entry("bond_ref").or_insert_with(|| {
                legacy_stake_ref.unwrap_or_else(|| Value::String(Pubkey::default().to_string()))
            });
            group.entry("private").or_insert(Value::Bool(false));
            group
                .entry("max_publishers")
                .or_insert_with(|| Value::Number(0.into()));
            group
                .entry("max_subscribers")
                .or_insert_with(|| Value::Number(0.into()));
            group
                .entry("feed_count")
                .or_insert_with(|| Value::Number(0.into()));
            group
                .entry("autosubscribe")
                .or_insert_with(|| Value::Number(0.into()));
        }
    }

    // doublezero-serviceability client/v0.25.0 split a Device's single
    // `interfaces` vec into two: a flat `interfaces: Vec<Interface>` written at
    // the end of the on-disk layout, plus a legacy
    // `deprecated_interfaces: Vec<InterfaceDeprecated>` (the `{"V1": {...}}` /
    // `{"V2": {...}}` enum) kept at the original offset for byte-compatible
    // readers. Snapshots captured under <=v0.20 carry only the legacy enum vec
    // under `interfaces`, so seed `deprecated_interfaces` from it verbatim and
    // then project `interfaces` onto the flat form. The SDK keeps both vecs the
    // same length, so seeding from the same source preserves that invariant.
    if let Some(devices) = serviceability
        .get_mut("devices")
        .and_then(|devices| devices.as_object_mut())
    {
        for device in devices
            .values_mut()
            .filter_map(|device| device.as_object_mut())
        {
            if !device.contains_key("deprecated_interfaces") {
                let legacy = device
                    .get("interfaces")
                    .cloned()
                    .unwrap_or_else(|| Value::Array(Vec::new()));
                device.insert("deprecated_interfaces".to_string(), legacy);
            }

            if let Some(interfaces) = device
                .get_mut("interfaces")
                .and_then(|interfaces| interfaces.as_array_mut())
            {
                for interface in interfaces.iter_mut() {
                    migrate_interface_to_flat(interface);
                }
            }

            // `agent_ip` was appended after `interfaces`. A snapshot from before it reads
            // as unset, the value onchain/Borsh deserialization uses for the absent tail.
            device
                .entry("agent_ip")
                .or_insert_with(|| Value::String("0.0.0.0".to_string()));
        }
    }
}

/// Project a legacy versioned `Interface` enum element (`{"V1": {...}}` /
/// `{"V2": {...}}`) onto the flat `Interface` struct introduced in
/// doublezero-serviceability client/v0.25.0. Mirrors the defaults stamped by the
/// SDK's `TryFrom<&InterfaceV1>` / `TryFrom<&InterfaceV2> for Interface` impls:
/// a V1 body fans in through V2, gaining `interface_cyoa`/`interface_dia` =
/// `None`, `bandwidth`/`cir` = 0, `mtu` = `INTERFACE_MTU`, `routing_mode` =
/// `Static`; both versions gain `version` = `CURRENT_INTERFACE_SCHEMA_VERSION`
/// and an empty `flex_algo_node_segments`. `size` is the on-disk byte length,
/// which offchain consumers never read (only `interface_type`/`bandwidth` are
/// used), so it is defaulted to 0 rather than recomputed.
fn migrate_interface_to_flat(interface: &mut Value) {
    let Some(obj) = interface.as_object() else {
        return;
    };
    // Already in the flat v0.25 form; nothing to do.
    if obj.contains_key("size") {
        return;
    }

    // Pull out the versioned body and note whether it's V1, which predates the
    // CYOA/DIA/bandwidth/routing fields and so needs them backfilled.
    let (is_v1, body) = if let Some(body) = obj.get("V1").and_then(Value::as_object) {
        (true, body)
    } else if let Some(body) = obj.get("V2").and_then(Value::as_object) {
        (false, body)
    } else {
        return;
    };

    let mut flat = body.clone();

    // V1 predates the CYOA/DIA/bandwidth/routing fields; backfill them with the
    // same values the V1 -> V2 conversion uses.
    if is_v1 {
        flat.entry("interface_cyoa")
            .or_insert_with(|| Value::String("None".to_string()));
        flat.entry("interface_dia")
            .or_insert_with(|| Value::String("None".to_string()));
        flat.entry("bandwidth")
            .or_insert_with(|| Value::Number(0.into()));
        flat.entry("cir").or_insert_with(|| Value::Number(0.into()));
        flat.entry("mtu")
            .or_insert_with(|| Value::Number(INTERFACE_MTU.into()));
        flat.entry("routing_mode")
            .or_insert_with(|| Value::String("Static".to_string()));
    }

    flat.entry("flex_algo_node_segments")
        .or_insert_with(|| Value::Array(Vec::new()));
    flat.insert(
        "version".to_string(),
        Value::Number(CURRENT_INTERFACE_SCHEMA_VERSION.into()),
    );
    flat.insert("size".to_string(), Value::Number(0.into()));

    *interface = Value::Object(flat);
}

/// Struct for all network data
///
/// Note: Use IndexMap to preserve insertion order during serialization/deserialization. This
/// ensures deterministic JSON output and consistent iteration order, which is critical for
/// snapshot-based reward calculations that must match R implementation exactly.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct DZServiceabilityData {
    #[serde(
        serialize_with = "serialize_pubkey_indexmap",
        deserialize_with = "deserialize_pubkey_indexmap"
    )]
    pub locations: IndexMap<Pubkey, DZLocation>,
    #[serde(
        serialize_with = "serialize_pubkey_indexmap",
        deserialize_with = "deserialize_pubkey_indexmap"
    )]
    pub exchanges: IndexMap<Pubkey, DZExchange>,
    #[serde(
        serialize_with = "serialize_pubkey_indexmap",
        deserialize_with = "deserialize_pubkey_indexmap"
    )]
    pub devices: IndexMap<Pubkey, DZDevice>,
    #[serde(
        serialize_with = "serialize_pubkey_indexmap",
        deserialize_with = "deserialize_pubkey_indexmap"
    )]
    pub links: IndexMap<Pubkey, DZLink>,
    #[serde(
        serialize_with = "serialize_pubkey_indexmap",
        deserialize_with = "deserialize_pubkey_indexmap"
    )]
    pub users: IndexMap<Pubkey, DZUser>,
    #[serde(
        serialize_with = "serialize_pubkey_indexmap",
        deserialize_with = "deserialize_pubkey_indexmap"
    )]
    pub multicast_groups: IndexMap<Pubkey, DZMulticastGroup>,
    #[serde(
        serialize_with = "serialize_pubkey_indexmap",
        deserialize_with = "deserialize_pubkey_indexmap"
    )]
    pub contributors: IndexMap<Pubkey, DZContributor>,
    #[serde(
        serialize_with = "serializer::serialize_pubkey_btreemap",
        deserialize_with = "serializer::deserialize_pubkey_btreemap"
    )]
    pub access_passes: BTreeMap<Pubkey, DZAccessPass>,
}

/// DB representation of DeviceLatencySamples
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DZDeviceLatencySamples {
    #[serde(
        serialize_with = "serializer::serialize_pubkey_as_string",
        deserialize_with = "serializer::deserialize_pubkey_from_string"
    )]
    pub pubkey: Pubkey,
    pub epoch: u64,
    #[serde(
        serialize_with = "serializer::serialize_pubkey_as_string",
        deserialize_with = "serializer::deserialize_pubkey_from_string"
    )]
    pub origin_device_pk: Pubkey,
    #[serde(
        serialize_with = "serializer::serialize_pubkey_as_string",
        deserialize_with = "serializer::deserialize_pubkey_from_string"
    )]
    pub target_device_pk: Pubkey,
    #[serde(
        serialize_with = "serializer::serialize_pubkey_as_string",
        deserialize_with = "serializer::deserialize_pubkey_from_string"
    )]
    pub link_pk: Pubkey,
    #[serde(
        serialize_with = "serializer::serialize_pubkey_as_string",
        deserialize_with = "serializer::deserialize_pubkey_from_string"
    )]
    pub origin_device_location_pk: Pubkey,
    #[serde(
        serialize_with = "serializer::serialize_pubkey_as_string",
        deserialize_with = "serializer::deserialize_pubkey_from_string"
    )]
    pub target_device_location_pk: Pubkey,
    #[serde(
        serialize_with = "serializer::serialize_pubkey_as_string",
        deserialize_with = "serializer::deserialize_pubkey_from_string"
    )]
    pub origin_device_agent_pk: Pubkey,
    pub sampling_interval_us: u64,
    pub start_timestamp_us: u64,
    pub samples: Vec<u32>,
    pub sample_count: u32,
}

impl DZDeviceLatencySamples {
    pub fn from_raw(pubkey: Pubkey, samples: &DeviceLatencySamples) -> Self {
        Self {
            pubkey,
            epoch: samples.header.epoch,
            origin_device_pk: samples.header.origin_device_pk,
            target_device_pk: samples.header.target_device_pk,
            link_pk: samples.header.link_pk,
            origin_device_location_pk: samples.header.origin_device_location_pk,
            target_device_location_pk: samples.header.target_device_location_pk,
            origin_device_agent_pk: samples.header.origin_device_agent_pk,
            sampling_interval_us: samples.header.sampling_interval_microseconds,
            start_timestamp_us: samples.header.start_timestamp_microseconds,
            samples: samples.samples.clone(),
            sample_count: samples.header.next_sample_index,
        }
    }

    pub fn end_timestamp_us(&self) -> u64 {
        self.start_timestamp_us + (self.sample_count as u64 * self.sampling_interval_us)
    }
}

/// Telemetry data container
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct DZDTelemetryData {
    pub device_latency_samples: Vec<DZDeviceLatencySamples>,
    #[serde(skip)]
    pub accounts: KeyedAccounts,
}

impl DZDTelemetryData {
    pub fn start_end_us(&self, max_window_end_us: u64) -> Result<(u64, u64)> {
        let mut min_timestamp = u64::MAX;
        let mut max_timestamp = 0u64;
        for device_latency_account in &self.device_latency_samples {
            min_timestamp = min_timestamp.min(device_latency_account.start_timestamp_us);
            let end_timestamp = device_latency_account.end_timestamp_us();
            if end_timestamp <= max_window_end_us {
                max_timestamp = max_timestamp.max(end_timestamp);
            }
        }

        if min_timestamp == u64::MAX {
            bail!("Incorrect start_us (min_timestamp) for telemetry data!")
        }
        if max_timestamp == 0u64 {
            bail!("Incorrect end_us (max_timestamp) for telemetry data!")
        }

        Ok((min_timestamp, max_timestamp))
    }
}

/// Representation of InternetLatencySamples
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DZInternetLatencySamples {
    #[serde(
        serialize_with = "serializer::serialize_pubkey_as_string",
        deserialize_with = "serializer::deserialize_pubkey_from_string"
    )]
    pub pubkey: Pubkey,
    pub epoch: u64,
    pub data_provider_name: String,
    #[serde(
        serialize_with = "serializer::serialize_pubkey_as_string",
        deserialize_with = "serializer::deserialize_pubkey_from_string"
    )]
    pub oracle_agent_pk: Pubkey,
    #[serde(
        serialize_with = "serializer::serialize_pubkey_as_string",
        deserialize_with = "serializer::deserialize_pubkey_from_string"
    )]
    pub origin_exchange_pk: Pubkey,
    #[serde(
        serialize_with = "serializer::serialize_pubkey_as_string",
        deserialize_with = "serializer::deserialize_pubkey_from_string"
    )]
    pub target_exchange_pk: Pubkey,
    pub sampling_interval_us: u64,
    pub start_timestamp_us: u64,
    pub samples: Vec<u32>,
    pub sample_count: u32,
}

impl DZInternetLatencySamples {
    pub fn from_raw(pubkey: Pubkey, samples: &InternetLatencySamples) -> Self {
        Self {
            pubkey,
            epoch: samples.header.epoch,
            data_provider_name: samples.header.data_provider_name.to_string(),
            oracle_agent_pk: samples.header.oracle_agent_pk,
            origin_exchange_pk: samples.header.origin_exchange_pk,
            target_exchange_pk: samples.header.target_exchange_pk,
            sampling_interval_us: samples.header.sampling_interval_microseconds,
            start_timestamp_us: samples.header.start_timestamp_microseconds,
            samples: samples.samples.clone(),
            sample_count: samples.header.next_sample_index,
        }
    }
}

/// Telemetry data container
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct DZInternetData {
    pub internet_latency_samples: Vec<DZInternetLatencySamples>,
    #[serde(skip)]
    pub accounts: KeyedAccounts,
}

/// Custom serializer for IndexMap<Pubkey, T> that preserves insertion order
/// Serializes Pubkey as string keys in JSON
pub fn serialize_pubkey_indexmap<S, T>(
    map: &IndexMap<Pubkey, T>,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
    T: Serialize,
{
    use serde::ser::SerializeMap;
    let mut map_ser = serializer.serialize_map(Some(map.len()))?;
    for (k, v) in map {
        map_ser.serialize_entry(&k.to_string(), v)?;
    }
    map_ser.end()
}

/// Custom deserializer for IndexMap<Pubkey, T> that preserves insertion order
/// Deserializes from JSON object with string keys
pub fn deserialize_pubkey_indexmap<'de, D, T>(
    deserializer: D,
) -> Result<IndexMap<Pubkey, T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    use std::marker::PhantomData;

    use serde::de::{Error, MapAccess, Visitor};

    struct IndexMapVisitor<T>(PhantomData<T>);

    impl<'de, T> Visitor<'de> for IndexMapVisitor<T>
    where
        T: Deserialize<'de>,
    {
        type Value = IndexMap<Pubkey, T>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("a map with Pubkey string keys")
        }

        fn visit_map<M>(self, mut access: M) -> Result<Self::Value, M::Error>
        where
            M: MapAccess<'de>,
        {
            let mut map = IndexMap::with_capacity(access.size_hint().unwrap_or(0));
            while let Some((key_str, value)) = access.next_entry::<String, T>()? {
                let key = key_str
                    .parse::<Pubkey>()
                    .map_err(|e| Error::custom(format!("Invalid Pubkey: {}", e)))?;
                map.insert(key, value);
            }
            Ok(map)
        }
    }

    deserializer.deserialize_map(IndexMapVisitor(PhantomData))
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;
    use crate::processor::stats::extract_device_samples_in_range;

    #[test]
    fn test_user_holds_pass_seat_migration() {
        let mut snapshot = json!({
            "dz_serviceability": {
                "users": {
                    "legacy": {},
                    "current": { "holds_pass_seat": false },
                }
            }
        });

        apply_json_compat_migrations(&mut snapshot);

        let users = &snapshot["dz_serviceability"]["users"];
        assert_eq!(users["legacy"]["holds_pass_seat"], json!(true));
        assert_eq!(users["current"]["holds_pass_seat"], json!(false));
    }

    #[test]
    fn test_multicast_group_bond_ref_migration() {
        let bond_key = Pubkey::new_unique().to_string();
        let mut snapshot = json!({
            "dz_serviceability": {
                "multicast_groups": {
                    "legacy": { "stake_ref": bond_key },
                    "absent": {},
                }
            }
        });

        apply_json_compat_migrations(&mut snapshot);

        let groups = &snapshot["dz_serviceability"]["multicast_groups"];
        assert_eq!(
            groups["legacy"],
            json!({
                "bond_ref": bond_key,
                "private": false,
                "max_publishers": 0,
                "max_subscribers": 0,
                "feed_count": 0,
                "autosubscribe": 0,
            })
        );
        assert_eq!(
            groups["absent"],
            json!({
                "bond_ref": Pubkey::default().to_string(),
                "private": false,
                "max_publishers": 0,
                "max_subscribers": 0,
                "feed_count": 0,
                "autosubscribe": 0,
            })
        );
    }

    pub(crate) fn device_latency_samples(
        account_key: &str,
        start_timestamp_us: u64,
        sample_count: u32,
    ) -> DZDeviceLatencySamples {
        DZDeviceLatencySamples {
            pubkey: account_key.parse().unwrap(),
            epoch: 254,
            origin_device_pk: Pubkey::new_unique(),
            target_device_pk: Pubkey::new_unique(),
            link_pk: Pubkey::new_unique(),
            origin_device_location_pk: Pubkey::new_unique(),
            target_device_location_pk: Pubkey::new_unique(),
            origin_device_agent_pk: Pubkey::new_unique(),
            sampling_interval_us: 10_000_000,
            start_timestamp_us,
            samples: vec![1; sample_count as usize],
            sample_count,
        }
    }

    #[test]
    fn test_start_end_us_leaves_out_the_end_of_late_accounts() {
        let late_samples = device_latency_samples(
            "Efgv3GR4Cy8MHiqTM1a6vCbqFDEBEP8vuFTToSf66zXe",
            1_794_917_221_707_348,
            17_357,
        );
        let good_samples = device_latency_samples(
            "EnbH5eeQPzZfEV3bV7fua61NN8ijNT4WRwiZzXASyQf9",
            1_794_917_218_649_066,
            15_846,
        );
        let telemetry_data = DZDTelemetryData {
            device_latency_samples: vec![late_samples.clone(), good_samples],
            accounts: Vec::new(),
        };

        assert_eq!(
            telemetry_data.start_end_us(u64::MAX).unwrap(),
            (1_794_917_218_649_066, 1_795_090_791_707_348)
        );

        // DZ epoch 254 ended at 08:03:41 UTC on Nov 19 2026, and the limit is 15 minutes later.
        let max_window_end_us = 1_795_075_421_000_000 + 15 * 60 * 1_000_000;
        let (start_us, end_us) = telemetry_data.start_end_us(max_window_end_us).unwrap();
        assert_eq!(
            (start_us, end_us),
            (1_794_917_218_649_066, 1_795_075_678_649_066)
        );

        let (values, start_index, end_index) =
            extract_device_samples_in_range(&late_samples, start_us, end_us);
        assert_eq!((start_index, end_index), (0, 15_845));
        assert_eq!(values.len(), 15_845);
    }
}
