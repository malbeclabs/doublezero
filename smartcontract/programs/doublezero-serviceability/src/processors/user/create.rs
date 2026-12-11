use crate::{
    authorize::split_trailing_payer_permission,
    error::DoubleZeroError,
    ip_proof::split_trailing_instructions_sysvar,
    seeds::{SEED_PREFIX, SEED_USER},
    serializer::{try_acc_create, try_acc_write},
    state::{
        feature_flags::{is_feature_enabled, FeatureFlag},
        globalstate::GlobalState,
        user::*,
    },
};
use borsh::BorshSerialize;
use borsh_incremental::BorshDeserializeIncremental;
use core::fmt;
use doublezero_ip_proof::IpOwnershipProof;
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    msg,
    pubkey::Pubkey,
};
use std::net::Ipv4Addr;

use super::{
    create_core::{create_user_core, CreateUserCoreAccounts},
    resource_onchain_helpers,
};

#[derive(BorshSerialize, BorshDeserializeIncremental, PartialEq, Clone)]
pub struct UserCreateIbrlArgs {
    pub user_type: UserType,
    pub cyoa_type: UserCYOA,
    #[incremental(default = Ipv4Addr::UNSPECIFIED)]
    pub client_ip: std::net::Ipv4Addr,
    #[incremental(default = Ipv4Addr::UNSPECIFIED)]
    pub tunnel_endpoint: std::net::Ipv4Addr,
    /// Number of DzPrefixBlock accounts passed for on-chain allocation. Must be > 0:
    /// user creation always allocates resources and activates atomically.
    #[incremental(default = 0)]
    pub dz_prefix_count: u8,
    /// RFC-27 proof that the caller can originate traffic from `client_ip`. Optional on the wire:
    /// a client built before RFC-27 sends a payload that simply ends here, and
    /// `BorshDeserializeIncremental` reads that clean EOF as `None`. Whether `None` is acceptable
    /// is `FeatureFlag::RequireIpOwnershipProof`'s call, not the decoder's.
    #[incremental(default = None)]
    pub ip_proof: Option<IpOwnershipProof>,
}

impl fmt::Debug for UserCreateIbrlArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The proof renders as a bool: it is 140 bytes, and msg! formatting is charged per byte.
        write!(
            f,
            "user_type: {}, cyoa_type: {}, client_ip: {}, tunnel_endpoint: {}, dz_prefix_count: {}, ip_proof: {}",
            self.user_type,
            self.cyoa_type,
            self.client_ip,
            self.tunnel_endpoint,
            self.dz_prefix_count,
            self.ip_proof.is_some(),
        )
    }
}

pub fn process_create_ibrl_user(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    value: &UserCreateIbrlArgs,
) -> ProgramResult {
    if value.dz_prefix_count == 0 {
        msg!("dz_prefix_count must be > 0; CreateIbrlUser requires on-chain allocation");
        return Err(DoubleZeroError::InvalidArgument.into());
    }

    // Peel the optional trailing Instructions sysvar first, so the length arithmetic that detects
    // the optional tenant below counts only the accounts it has always counted.
    let (accounts, instructions_sysvar_account) = split_trailing_instructions_sysvar(accounts);
    // Peel the payer's optional Permission PDA next, for the same reason. It is recognized by
    // address, so a client that sends none keeps the layout it has always sent.
    let (accounts, permission_account) = split_trailing_payer_permission(program_id, accounts);

    let accounts_iter = &mut accounts.iter();

    let user_account = next_account_info(accounts_iter)?;
    let device_account = next_account_info(accounts_iter)?;
    let accesspass_account = next_account_info(accounts_iter)?;
    let globalstate_account = next_account_info(accounts_iter)?;

    if value.user_type == UserType::Multicast {
        let globalstate = GlobalState::load(program_id, globalstate_account)?;
        if is_feature_enabled(
            globalstate.feature_flags,
            FeatureFlag::RequireCreateSubscribeUser,
        ) {
            msg!("CreateIbrlUser does not create a multicast user");
            return Err(DoubleZeroError::MulticastUserNeedsCreateSubscribe.into());
        }
    }

    // Required ResourceExtension accounts for on-chain allocation.
    // Account layout:
    //   [user, device, accesspass, globalstate,
    //    user_tunnel_block, multicast_publisher_block, device_tunnel_ids, dz_prefix_0..N,
    //    optional_tenant, payer, system, optional_permission, optional_instructions_sysvar]
    // The sysvar and the Permission account have already been split off above, so `accounts`
    // here ends at `system`.
    let (
        user_tunnel_block_ext,
        multicast_publisher_block_ext,
        device_tunnel_ids_ext,
        dz_prefix_accounts,
    ) = resource_onchain_helpers::parse_resource_extension_accounts(
        accounts_iter,
        value.dz_prefix_count,
    )?
    .expect("dz_prefix_count > 0 guarantees Some");

    // Parse optional tenant account: present iff there is one extra account before payer+system.
    let resource_ext_accounts = 3 + value.dz_prefix_count as usize;
    let tenant_account = if accounts.len() >= 7 + resource_ext_accounts {
        Some(next_account_info(accounts_iter)?)
    } else {
        None
    };

    let payer_account = next_account_info(accounts_iter)?;
    let system_program = next_account_info(accounts_iter)?;

    msg!("process_create_ibrl_user({:?})", value);

    let core_accounts = CreateUserCoreAccounts {
        user_account,
        device_account,
        accesspass_account,
        globalstate_account,
        tenant_account,
        payer_account,
        // CreateIbrlUser never overrides the owner, but the device status and seat cap bypasses
        // read the payer's FOUNDATION and QA grants from this account.
        permission_account,
        instructions_sysvar_account,
    };

    let Some(mut result) = create_user_core(
        program_id,
        accounts,
        &core_accounts,
        value.user_type,
        value.cyoa_type,
        value.client_ip,
        value.tunnel_endpoint,
        false,
        None,
        true,
        value.ip_proof.as_ref(),
    )?
    else {
        msg!("user already exists; nothing to do");
        return Ok(());
    };

    if value.user_type == UserType::Multicast
        && result.accesspass.mgroup_sub_allowlist.is_empty()
        && result.accesspass.mgroup_pub_allowlist.is_empty()
        && result.accesspass.feed_seats().is_empty()
    {
        msg!("The access pass lists no multicast group and no feed");
        return Err(DoubleZeroError::AccessPassGrantsNoMulticast.into());
    }

    // Always allocate resources and activate atomically.
    resource_onchain_helpers::validate_and_allocate_user_resources(
        program_id,
        &mut result.user,
        user_tunnel_block_ext,
        multicast_publisher_block_ext,
        device_tunnel_ids_ext,
        &dz_prefix_accounts,
    )?;

    result.user.try_activate(&mut result.accesspass)?;

    try_acc_create(
        result.user.as_ref(),
        user_account,
        payer_account,
        system_program,
        program_id,
        &[
            SEED_PREFIX,
            SEED_USER,
            &result.user.client_ip.octets(),
            &[result.user.user_type as u8],
            &[result.bump_seed],
        ],
    )?;

    try_acc_write(&result.device, device_account, payer_account, accounts)?;
    try_acc_write(
        &result.accesspass,
        accesspass_account,
        payer_account,
        accounts,
    )?;

    Ok(())
}
