use std::net::Ipv4Addr;

use solana_program::pubkey::Pubkey;

use crate::{
    seeds::{
        SEED_ACCESS_PASS, SEED_ADMIN_GROUP_BITS, SEED_BOND_MIRROR, SEED_CONFIG, SEED_CONTRIBUTOR,
        SEED_DEVICE, SEED_DEVICE_TUNNEL_BLOCK, SEED_DZ_PREFIX_BLOCK, SEED_EXCHANGE, SEED_FEED,
        SEED_FEED_NAME, SEED_GLOBALSTATE, SEED_INDEX, SEED_LINK, SEED_LINK_IDS, SEED_LOCATION,
        SEED_MULTICASTGROUP_BLOCK, SEED_MULTICAST_GROUP, SEED_MULTICAST_PUBLISHER_BLOCK,
        SEED_PERMISSION, SEED_PREFIX, SEED_PROGRAM_CONFIG, SEED_SEGMENT_ROUTING_IDS, SEED_TENANT,
        SEED_TOPOLOGY, SEED_TUNNEL_IDS, SEED_USER, SEED_USER_TUNNEL_BLOCK, SEED_VRF_IDS,
    },
    state::user::UserType,
};

pub fn get_globalstate_pda(program_id: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[SEED_PREFIX, SEED_GLOBALSTATE], program_id)
}

pub fn get_globalconfig_pda(program_id: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[SEED_PREFIX, SEED_CONFIG], program_id)
}

pub fn get_program_config_pda(program_id: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[SEED_PREFIX, SEED_PROGRAM_CONFIG], program_id)
}

pub fn get_location_pda(program_id: &Pubkey, index: u128) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[SEED_PREFIX, SEED_LOCATION, &index.to_le_bytes()],
        program_id,
    )
}

pub fn get_exchange_pda(program_id: &Pubkey, index: u128) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[SEED_PREFIX, SEED_EXCHANGE, &index.to_le_bytes()],
        program_id,
    )
}

pub fn get_device_pda(program_id: &Pubkey, index: u128) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[SEED_PREFIX, SEED_DEVICE, &index.to_le_bytes()],
        program_id,
    )
}

pub fn get_link_pda(program_id: &Pubkey, index: u128) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[SEED_PREFIX, SEED_LINK, &index.to_le_bytes()], program_id)
}

pub fn get_user_old_pda(program_id: &Pubkey, index: u128) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[SEED_PREFIX, SEED_USER, &index.to_le_bytes()], program_id)
}

pub fn get_user_pda(program_id: &Pubkey, ip: &Ipv4Addr, user_type: UserType) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[SEED_PREFIX, SEED_USER, &ip.octets(), &[user_type as u8]],
        program_id,
    )
}

pub fn get_multicastgroup_pda(program_id: &Pubkey, index: u128) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[SEED_PREFIX, SEED_MULTICAST_GROUP, &index.to_le_bytes()],
        program_id,
    )
}

pub fn get_contributor_pda(program_id: &Pubkey, index: u128) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[SEED_PREFIX, SEED_CONTRIBUTOR, &index.to_le_bytes()],
        program_id,
    )
}

pub fn get_tenant_pda(program_id: &Pubkey, code: &str) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[SEED_PREFIX, SEED_TENANT, code.as_bytes()], program_id)
}

pub fn get_permission_pda(program_id: &Pubkey, user_payer: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[SEED_PREFIX, SEED_PERMISSION, user_payer.as_ref()],
        program_id,
    )
}

pub fn get_accesspass_pda(
    program_id: &Pubkey,
    client_ip: &Ipv4Addr,
    user_payer: &Pubkey,
) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[
            SEED_PREFIX,
            SEED_ACCESS_PASS,
            &client_ip.octets(),
            &user_payer.to_bytes(),
        ],
        program_id,
    )
}

/// A Feed PDA is seeded by its human `code` and its `exchange` (metro), so both are immutable (they
/// are the key) and `feed_key` == this PDA. One `(code, exchange)` is one feed in one metro; a
/// different metro is a different feed account. No global index is consumed.
pub fn get_feed_pda(program_id: &Pubkey, code: &str, exchange: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[SEED_PREFIX, SEED_FEED, code.as_bytes(), exchange.as_ref()],
        program_id,
    )
}

/// The Index account that claims a feed name, so no two feeds share one.
///
/// A feed name may hold spaces and up to 64 bytes, and a PDA seed holds at most 32 bytes, so the
/// seed is the SHA-256 of the name rather than the name. The name is compared without ASCII case,
/// as the Index of a group code is.
pub fn get_feed_name_index_pda(program_id: &Pubkey, name: &str) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[
            SEED_PREFIX,
            SEED_INDEX,
            SEED_FEED_NAME,
            &feed_name_seed(name),
        ],
        program_id,
    )
}

/// The seed of a feed name's Index account: the SHA-256 of the name in ASCII lowercase.
pub fn feed_name_seed(name: &str) -> [u8; 32] {
    solana_program::hash::hash(name.to_ascii_lowercase().as_bytes()).to_bytes()
}

/// One bond mirror per bond, seeded by the `builder-bond` account it mirrors.
///
/// Not seeded by the builder. A bond backs one stream, and a second stream needs a second bond,
/// so a builder key would give one mirror per builder and let two streams pass the coverage check
/// against a single bond.
pub fn get_bond_mirror_pda(program_id: &Pubkey, bond_ref: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[SEED_PREFIX, SEED_BOND_MIRROR, bond_ref.as_ref()],
        program_id,
    )
}

/// Name of the default unicast topology that `CreateLink` auto-tags every link
/// into. This is the canonical spelling; consumers should reference this constant
/// rather than re-typing the literal.
pub const UNICAST_DEFAULT_TOPOLOGY_NAME: &str = "unicast-default";

pub fn get_topology_pda(program_id: &Pubkey, name: &str) -> (Pubkey, u8) {
    let upper = name.to_ascii_uppercase();
    Pubkey::find_program_address(&[SEED_PREFIX, SEED_TOPOLOGY, upper.as_bytes()], program_id)
}

pub fn get_index_pda(program_id: &Pubkey, entity_seed: &[u8], key: &str) -> (Pubkey, u8) {
    let lowercase_key = key.to_ascii_lowercase();
    Pubkey::find_program_address(
        &[
            SEED_PREFIX,
            SEED_INDEX,
            entity_seed,
            lowercase_key.as_bytes(),
        ],
        program_id,
    )
}

pub fn get_resource_extension_pda(
    program_id: &Pubkey,
    resource_type: crate::resource::ResourceType,
) -> (Pubkey, u8, &'static [u8]) {
    match resource_type {
        crate::resource::ResourceType::DeviceTunnelBlock => {
            let (pda, bump_seed) =
                Pubkey::find_program_address(&[SEED_PREFIX, SEED_DEVICE_TUNNEL_BLOCK], program_id);
            (pda, bump_seed, SEED_DEVICE_TUNNEL_BLOCK)
        }
        crate::resource::ResourceType::UserTunnelBlock => {
            let (pda, bump_seed) =
                Pubkey::find_program_address(&[SEED_PREFIX, SEED_USER_TUNNEL_BLOCK], program_id);
            (pda, bump_seed, SEED_USER_TUNNEL_BLOCK)
        }
        crate::resource::ResourceType::MulticastGroupBlock => {
            let (pda, bump_seed) =
                Pubkey::find_program_address(&[SEED_PREFIX, SEED_MULTICASTGROUP_BLOCK], program_id);
            (pda, bump_seed, SEED_MULTICASTGROUP_BLOCK)
        }
        crate::resource::ResourceType::MulticastPublisherBlock => {
            let (pda, bump_seed) = Pubkey::find_program_address(
                &[SEED_PREFIX, SEED_MULTICAST_PUBLISHER_BLOCK],
                program_id,
            );
            (pda, bump_seed, SEED_MULTICAST_PUBLISHER_BLOCK)
        }
        crate::resource::ResourceType::DzPrefixBlock(ref associated_pk, index) => {
            let (pda, bump_seed) = Pubkey::find_program_address(
                &[
                    SEED_PREFIX,
                    SEED_DZ_PREFIX_BLOCK,
                    &associated_pk.to_bytes(),
                    &index.to_le_bytes(),
                ],
                program_id,
            );
            (pda, bump_seed, SEED_DZ_PREFIX_BLOCK)
        }
        crate::resource::ResourceType::TunnelIds(ref associated_pk, index) => {
            let (pda, bump_seed) = Pubkey::find_program_address(
                &[
                    SEED_PREFIX,
                    SEED_TUNNEL_IDS,
                    &associated_pk.to_bytes(),
                    &index.to_le_bytes(),
                ],
                program_id,
            );
            (pda, bump_seed, SEED_TUNNEL_IDS)
        }
        crate::resource::ResourceType::LinkIds => {
            let (pda, bump_seed) =
                Pubkey::find_program_address(&[SEED_PREFIX, SEED_LINK_IDS], program_id);
            (pda, bump_seed, SEED_LINK_IDS)
        }
        crate::resource::ResourceType::SegmentRoutingIds => {
            let (pda, bump_seed) =
                Pubkey::find_program_address(&[SEED_PREFIX, SEED_SEGMENT_ROUTING_IDS], program_id);
            (pda, bump_seed, SEED_SEGMENT_ROUTING_IDS)
        }
        crate::resource::ResourceType::VrfIds => {
            let (pda, bump_seed) =
                Pubkey::find_program_address(&[SEED_PREFIX, SEED_VRF_IDS], program_id);
            (pda, bump_seed, SEED_VRF_IDS)
        }
        crate::resource::ResourceType::AdminGroupBits => {
            let (pda, bump_seed) =
                Pubkey::find_program_address(&[SEED_PREFIX, SEED_ADMIN_GROUP_BITS], program_id);
            (pda, bump_seed, SEED_ADMIN_GROUP_BITS)
        }
    }
}
