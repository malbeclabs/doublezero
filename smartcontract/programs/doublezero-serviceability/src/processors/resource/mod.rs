use crate::{
    error::DoubleZeroError,
    pda::{get_globalconfig_pda, get_resource_extension_pda},
    resource::{IdOrIp, ResourceType},
    seeds::SEED_PREFIX,
    state::{
        accounttype::AccountType,
        device::Device,
        globalconfig::GlobalConfig,
        resource_extension::{ResourceExtensionBorrowed, ResourceExtensionRange},
    },
};
use doublezero_program_common::{create_account::try_create_account, types::NetworkV4};
use solana_program::{
    account_info::AccountInfo, entrypoint::ProgramResult, program_error::ProgramError,
    pubkey::Pubkey,
};
use std::net::Ipv4Addr;

pub mod allocate;
pub mod closeaccount;
pub mod create;
pub mod deallocate;

pub fn get_resource_extension_range(
    program_id: &Pubkey,
    globalconfig: &GlobalConfig,
    opt_associated_account: Option<&AccountInfo>,
    resource_type: ResourceType,
) -> ResourceExtensionRange {
    let mut device = None;
    if let Some(associated_account) = opt_associated_account {
        if associated_account.key != &Pubkey::default() {
            assert_eq!(
                associated_account.owner, program_id,
                "Invalid PDA Account Owner (associated account)"
            );
            device = Some(Device::try_from(associated_account).expect(
                "Failed to deserialize associated account as Device when getting resource extension IP block",
            ));
        }
    }
    match resource_type {
        ResourceType::DeviceTunnelBlock => {
            ResourceExtensionRange::IpBlock(globalconfig.device_tunnel_block, 2)
        }
        ResourceType::UserTunnelBlock => {
            ResourceExtensionRange::IpBlock(globalconfig.user_tunnel_block, 2)
        }
        ResourceType::MulticastGroupBlock => {
            ResourceExtensionRange::IpBlock(globalconfig.multicastgroup_block, 1)
        }
        ResourceType::MulticastPublisherBlock => {
            ResourceExtensionRange::IpBlock(globalconfig.multicast_publisher_block, 1)
        }
        ResourceType::DzPrefixBlock(_, index) => {
            assert!(
                device.is_some(),
                "Associated account must be a device for DzPrefixBlock"
            );
            ResourceExtensionRange::IpBlock(device.unwrap().dz_prefixes[index], 1)
        }
        ResourceType::TunnelIds(_, _) => {
            assert!(
                device.is_some(),
                "Associated account must be a device for DzPrefixBlock"
            );
            ResourceExtensionRange::IdRange(500, 4596)
        }
        ResourceType::LinkIds => ResourceExtensionRange::IdRange(0, 65535),
        ResourceType::SegmentRoutingIds => ResourceExtensionRange::IdRange(1, 65535),
        ResourceType::VrfIds => ResourceExtensionRange::IdRange(1, 1024),
        ResourceType::AdminGroupBits => ResourceExtensionRange::IdRange(1, 127),
    }
}

pub fn create_resource(
    program_id: &Pubkey,
    resource_account: &AccountInfo,
    associated_account: Option<&AccountInfo>,
    globalconfig_account: &AccountInfo,
    payer_account: &AccountInfo,
    accounts: &[AccountInfo],
    resource_type: ResourceType,
) -> ProgramResult {
    // Check if the account is writable
    assert!(resource_account.is_writable, "PDA Account is not writable");

    let globalconfig = GlobalConfig::try_from(&globalconfig_account.data.borrow()[..])?;
    let (globalconfig_pda, _globalconfig_bump_seed) = get_globalconfig_pda(program_id);
    assert_eq!(
        globalconfig_account.key, &globalconfig_pda,
        "Invalid GlobalConfig PubKey"
    );

    let (expected_resource_pda, bump_seed, base_seed) =
        get_resource_extension_pda(program_id, resource_type);
    let resource_range =
        get_resource_extension_range(program_id, &globalconfig, associated_account, resource_type);

    assert_eq!(
        resource_account.key, &expected_resource_pda,
        "Invalid Resource Account PubKey"
    );

    let data_size: usize = ResourceExtensionBorrowed::size(&resource_range);

    // The stored owner is the account that funded the resource, and DeleteDevice refunds the
    // rent only to it. A rebuild of an existing account keeps that owner.
    let mut owner = *payer_account.key;

    if resource_account.data_is_empty() {
        match resource_type {
            ResourceType::DzPrefixBlock(_, index) | ResourceType::TunnelIds(_, index) => {
                try_create_account(
                    payer_account.key,           // Account paying for the new account
                    resource_account.key,        // Account to be created
                    resource_account.lamports(), // Current amount of lamports on the new account
                    data_size,                   // Size in bytes to allocate for the data field
                    program_id,                  // Set program owner to our program
                    accounts,
                    &[
                        SEED_PREFIX,
                        base_seed,
                        associated_account.unwrap().key.to_bytes().as_ref(),
                        index.to_le_bytes().as_ref(),
                        &[bump_seed],
                    ] as &[_],
                )?;
            }
            _ => {
                try_create_account(
                    payer_account.key,           // Account paying for the new account
                    resource_account.key,        // Account to be created
                    resource_account.lamports(), // Current amount of lamports on the new account
                    data_size,                   // Size in bytes to allocate for the data field
                    program_id,                  // Set program owner to our program
                    accounts,
                    &[SEED_PREFIX, base_seed, &[bump_seed]] as &[_],
                )?;
            }
        };
    } else {
        // The header is the account type, then the owner. Read it before the resize.
        if let Some(stored) = stored_resource_owner(&resource_account.data.borrow()) {
            owner = stored;
        }
        let current_size = resource_account.data.borrow().len();
        if current_size != data_size {
            doublezero_program_common::resize_account::resize_account_if_needed(
                resource_account,
                payer_account,
                accounts,
                data_size,
            )?;
        }

        // account exists, has been resized if needed, so clear out existing data
        let mut resource_data = resource_account.data.borrow_mut();
        resource_data.fill(0);
    }

    let default_pubkey = Pubkey::default();
    ResourceExtensionBorrowed::construct_resource(
        resource_account,
        &owner,
        bump_seed,
        match associated_account {
            Some(acc) => acc.key,
            None => &default_pubkey,
        },
        &resource_range,
    )?;

    // Reserve first IP for DzPrefixBlock (device tunnel endpoint).
    // Contributors configure the first IP of their dz_prefix on their Loopback100
    // interface for user tunnels, so we reserve index 0 to prevent user allocation conflicts.
    if let ResourceType::DzPrefixBlock(_, _) = resource_type {
        let mut buffer = resource_account.data.borrow_mut();
        let mut resource = ResourceExtensionBorrowed::inplace_from(&mut buffer[..])?;
        resource.allocate(1)?; // Allocates index 0
    }

    Ok(())
}

/// The owner stored in a ResourceExtension account, or `None` if the data holds none.
fn stored_resource_owner(data: &[u8]) -> Option<Pubkey> {
    if data.first() != Some(&(AccountType::ResourceExtension as u8)) {
        return None;
    }
    let owner = Pubkey::try_from(data.get(1..33)?).ok()?;
    (owner != Pubkey::default()).then_some(owner)
}

/// Borrow a ResourceExtension account, deserialize it, and allocate `count` IPs.
pub fn allocate_ip(account: &AccountInfo, count: usize) -> Result<NetworkV4, ProgramError> {
    let mut buffer = account.data.borrow_mut();
    let mut resource = ResourceExtensionBorrowed::inplace_from(&mut buffer[..])?;
    resource
        .allocate(count)?
        .as_ip()
        .ok_or(DoubleZeroError::InvalidArgument.into())
}

/// Borrow a ResourceExtension account, deserialize it, and allocate a single ID.
pub fn allocate_id(account: &AccountInfo) -> Result<u16, ProgramError> {
    let mut buffer = account.data.borrow_mut();
    let mut resource = ResourceExtensionBorrowed::inplace_from(&mut buffer[..])?;
    resource
        .allocate(1)?
        .as_id()
        .ok_or(DoubleZeroError::InvalidArgument.into())
}

/// Borrow a ResourceExtension account, deserialize it, and allocate a specific ID.
pub fn allocate_specific_id(account: &AccountInfo, id: u16) -> Result<(), ProgramError> {
    let mut buffer = account.data.borrow_mut();
    let mut resource = ResourceExtensionBorrowed::inplace_from(&mut buffer[..])?;
    resource.allocate_specific(&IdOrIp::Id(id))?;
    Ok(())
}

/// Borrow a ResourceExtension account, deserialize it, and allocate a specific IP.
pub fn allocate_specific_ip(account: &AccountInfo, ip: NetworkV4) -> Result<(), ProgramError> {
    let mut buffer = account.data.borrow_mut();
    let mut resource = ResourceExtensionBorrowed::inplace_from(&mut buffer[..])?;
    resource.allocate_specific(&IdOrIp::Ip(ip))?;
    Ok(())
}

/// Borrow a ResourceExtension account, deserialize it, and deallocate an IP.
pub fn deallocate_ip(account: &AccountInfo, ip: NetworkV4) -> bool {
    let mut buffer = account.data.borrow_mut();
    if let Ok(mut resource) = ResourceExtensionBorrowed::inplace_from(&mut buffer[..]) {
        return resource.deallocate(&IdOrIp::Ip(ip));
    }
    false
}

/// Borrow a ResourceExtension account, deserialize it, and deallocate a single ID.
pub fn deallocate_id(account: &AccountInfo, id: u16) -> bool {
    let mut buffer = account.data.borrow_mut();
    if let Ok(mut resource) = ResourceExtensionBorrowed::inplace_from(&mut buffer[..]) {
        return resource.deallocate(&IdOrIp::Id(id));
    }
    false
}

/// Try each account in order and return the first successful single-IP allocation.
pub fn allocate_ip_from_first_available(
    accounts: &[&AccountInfo],
) -> Result<Ipv4Addr, ProgramError> {
    for account in accounts {
        if let Ok(ip) = allocate_ip(account, 1) {
            return Ok(ip.ip());
        }
    }
    Err(DoubleZeroError::AllocationFailed.into())
}
