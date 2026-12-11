use crate::{
    authorize::{authorize, USER_CREATE_DEVICE_STATUS_FLAGS},
    error::DoubleZeroError,
    ip_proof::validate_ip_ownership_proof,
    pda::{get_accesspass_pda, get_user_pda},
    state::{
        accesspass::{AccessPass, AccessPassStatus, AccessPassType},
        accounttype::AccountType,
        device::{Device, DeviceStatus, DeviceType},
        feature_flags::{is_feature_enabled, FeatureFlag},
        globalstate::GlobalState,
        permission::permission_flags,
        tenant::Tenant,
        user::*,
    },
};
use doublezero_ip_proof::IpOwnershipProof;
use doublezero_program_common::types::NetworkV4;
use solana_program::{
    account_info::AccountInfo, clock::Clock, msg, program_error::ProgramError, pubkey::Pubkey,
    sysvar::Sysvar,
};
use std::net::Ipv4Addr;

use crate::{processors::validation::validate_program_account, serializer::try_acc_write};

/// Accounts needed by `create_user_core`.
pub struct CreateUserCoreAccounts<'a, 'b> {
    pub user_account: &'a AccountInfo<'b>,
    pub device_account: &'a AccountInfo<'b>,
    pub accesspass_account: &'a AccountInfo<'b>,
    pub globalstate_account: &'a AccountInfo<'b>,
    pub tenant_account: Option<&'a AccountInfo<'b>>,
    pub payer_account: &'a AccountInfo<'b>,
    // Optional trailing Permission PDA for the payer, which both processors peel by address.
    // Every privilege below that the payer can hold (custom owner, RFC-27 waiver, device status
    // and seat cap bypass) is checked through authorize() with it.
    pub permission_account: Option<&'a AccountInfo<'b>>,
    // Optional trailing Instructions sysvar, peeled by both processors via
    // `split_trailing_instructions_sysvar`. Needed to read the Ed25519 precompile instruction that
    // verifies an RFC-27 IP ownership proof; absent for callers that supply no proof.
    pub instructions_sysvar_account: Option<&'a AccountInfo<'b>>,
}

/// Result returned by `create_user_core` containing mutable state for callers to finish writing.
pub struct CreateUserCoreResult {
    pub user: Box<User>,
    pub device: Device,
    pub accesspass: AccessPass,
    pub bump_seed: u8,
}

/// Shared validation and state setup for CreateUser and CreateSubscribeUser.
///
/// Performs all common checks (payer signer, access pass validation, PDA derivation,
/// device validation, max users checks, epoch check) and sets up the initial User struct.
///
/// Returns `Ok(None)` when the user already exists and matches the requested owner, device,
/// user type, and tenant; a mismatch errors with `AccountAlreadyInitialized`, and a banned user
/// with `InvalidStatus`.
///
/// The RFC-27 IP ownership proof is validated *before* that idempotent early return, so a rerun
/// against an existing user needs a proof just as much as the creation did. Skipping it there
/// would let an account squatted before the flag was set absorb every later call without its owner
/// ever demonstrating control of the address.
///
/// Callers are responsible for:
/// - Parsing the required resource extension accounts
/// - Onchain allocation + try_activate
/// - Account creation (try_acc_create) and write-back
/// - Multicast subscription logic and the EdgeSeat feed gate (CreateSubscribeUser only)
#[allow(clippy::too_many_arguments)]
pub fn create_user_core(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    core: &CreateUserCoreAccounts,
    user_type: UserType,
    cyoa_type: UserCYOA,
    client_ip: Ipv4Addr,
    tunnel_endpoint: Ipv4Addr,
    is_publisher: bool,
    owner_override: Option<Pubkey>,
    take_pass_seat: bool,
    ip_proof: Option<&IpOwnershipProof>,
) -> Result<Option<CreateUserCoreResult>, ProgramError> {
    // Check if the payer is a signer
    assert!(core.payer_account.is_signer, "Payer must be a signer");

    let already_exists = !core.user_account.data_is_empty();
    if core.accesspass_account.data_is_empty() {
        return Err(DoubleZeroError::AccessPassNotFound.into());
    }
    validate_program_account!(
        core.accesspass_account,
        program_id,
        writable = false,
        "AccessPass"
    );

    // Validate tenant account if provided
    if let Some(tenant_account) = core.tenant_account {
        if tenant_account.data_is_empty() {
            return Err(DoubleZeroError::InvalidTenantPubkey.into());
        }

        validate_program_account!(tenant_account, program_id, writable = true, "Tenant");

        if tenant_account.data.borrow()[0] != AccountType::Tenant as u8 {
            return Err(DoubleZeroError::InvalidAccountType.into());
        }
    }

    let globalstate = GlobalState::load(program_id, core.globalstate_account)?;

    // Whether the payer holds one of `flags`, through its Permission account or, while strict
    // mode is off, through the legacy GlobalState key that authorize() maps the flag to. Called
    // only where the answer matters, because each call with a Permission account derives its PDA.
    let payer_holds = |flags: u128| {
        authorize(
            program_id,
            &mut core.permission_account.into_iter(),
            core.payer_account.key,
            &globalstate,
            flags,
        )
        .is_ok()
    };

    // Determine effective owner: a SENTINEL or USER_ADMIN holder can set a custom owner. The
    // legacy mapping keeps the sentinel authority and the foundation allowlist authorized. This is
    // what lets the oracle provision validator-owned subscribe-users (owner = validator) via its
    // USER_ADMIN grant, without foundation membership.
    let effective_owner = match owner_override {
        Some(pk) if pk != Pubkey::default() => {
            if !payer_holds(permission_flags::USER_ADMIN | permission_flags::SENTINEL) {
                msg!(
                    "Only a SENTINEL or USER_ADMIN holder can set a custom owner, payer: {}",
                    core.payer_account.key
                );
                return Err(DoubleZeroError::NotAllowed.into());
            }
            pk
        }
        _ => *core.payer_account.key,
    };

    let (expected_pda_account, bump_seed) = get_user_pda(program_id, &client_ip, user_type);
    if core.user_account.key != &expected_pda_account {
        msg!(
            "Invalid User PDA. expected: {}, found: {}",
            expected_pda_account,
            core.user_account.key
        );
        return Err(DoubleZeroError::InvalidUserPubkey.into());
    }

    // Read once and reuse for the epoch gate further down; Clock::get() is a syscall.
    let clock = Clock::get()?;

    // Check account Types
    if core.device_account.data_is_empty()
        || core.device_account.data.borrow()[0] != AccountType::Device as u8
    {
        return Err(DoubleZeroError::InvalidDevicePubkey.into());
    }
    if core.device_account.owner != program_id {
        return Err(ProgramError::IncorrectProgramId);
    }

    let (accesspass_pda, _) = get_accesspass_pda(program_id, &client_ip, &effective_owner);
    let (accesspass_dynamic_pda, _) =
        get_accesspass_pda(program_id, &Ipv4Addr::UNSPECIFIED, &effective_owner);
    assert!(
        core.accesspass_account.key == &accesspass_pda
            || core.accesspass_account.key == &accesspass_dynamic_pda,
        "Invalid AccessPass PDA",
    );

    // Read Access Pass
    let mut accesspass = AccessPass::try_from(core.accesspass_account)?;
    if accesspass.user_payer != effective_owner {
        msg!(
            "Invalid user_payer accesspass.{{user_payer: {}}} = {{ user_payer: {} }}",
            accesspass.user_payer,
            core.payer_account.key
        );
        return Err(DoubleZeroError::Unauthorized.into());
    }
    // A pass stored at the UNSPECIFIED PDA (0.0.0.0) is valid for any client IP by construction;
    // it is no longer locked to the first connecting IP. Specific-IP passes must match unless the
    // pass allows multiple IPs. Mirrors the validation in delete.rs.
    if accesspass.client_ip != Ipv4Addr::UNSPECIFIED
        && accesspass.client_ip != client_ip
        && !accesspass.allow_multiple_ip()
    {
        msg!(
            "Invalid client_ip accesspass.{{client_ip: {}}} = {{ client_ip: {} }}",
            accesspass.client_ip,
            client_ip
        );
        return Err(DoubleZeroError::Unauthorized.into());
    }

    // RFC-27. The PDA check further up established that user_account.key is derived from the
    // (client_ip, user_type) pair the proof binds. Placed after the access-pass checks directly
    // above, because whether a proof is *required* depends on the pass: an authority that pinned
    // this exact address has already attested it, and the checks above are what establish that
    // this pass names this address and this owner. Still before the already_exists return below,
    // so a rerun is covered too.
    //
    // Bound to `effective_owner`, not the transaction payer: the owner-override path lets the
    // sentinel or a USER_ADMIN holder create a user owned by somebody else, and it is that owner
    // who must have demonstrated control of `client_ip` — which is also the identity the AccessPass
    // is keyed on (`accesspass.user_payer` above). On the ordinary path the two are the same
    // account.
    //
    // A pass at the UNSPECIFIED PDA authorizes any address, so it attests none and waives nothing.
    //
    // `allow_multiple_ip` is a weaker case than that, not the same one: the assert above admits
    // only PDA(client_ip) or PDA(0.0.0.0), so a pass presented at the former is seeded on the
    // address being claimed whatever the flag says, and the flag cannot make it authorize a
    // different one. It is read here as an issuer opt-out — a pass marked reusable across
    // addresses is a weaker statement about any one of them than a pass pinned to a single
    // address, and the waiver takes only the stronger. Clearing the flag on the pass is what
    // restores it.
    //
    // The seed is what an issuing authority chose, so the PDA is the attestation; the stored
    // `client_ip` field is not, on its own. Between #1608 and #3859 `create_user` wrote the first
    // address a dynamic pass connected from into that field and serialized it back, and #3859
    // removed the lock-in without migrating those accounts. Such a pass still sits at the
    // UNSPECIFIED PDA while its field names an address the *user* picked, which no authority ever
    // vouched for — precisely the squatting RFC-27 exists to close. Requiring the exact PDA keeps
    // the waiver keyed on the seed, so a legacy self-bound field cannot buy it.
    let accesspass_is_ip_bound = core.accesspass_account.key == &accesspass_pda
        && accesspass.client_ip != Ipv4Addr::UNSPECIFIED
        && !accesspass.allow_multiple_ip();
    // The sentinel waives the proof requirement, so the waiver is read only when a proof is both
    // required and missing.
    let payer_is_sentinel = ip_proof.is_none()
        && is_feature_enabled(
            globalstate.feature_flags,
            FeatureFlag::RequireIpOwnershipProof,
        )
        && payer_holds(permission_flags::SENTINEL);
    validate_ip_ownership_proof(
        core.instructions_sysvar_account,
        ip_proof,
        &globalstate,
        &effective_owner,
        &client_ip,
        user_type as u8,
        clock.epoch,
        payer_is_sentinel,
        accesspass_is_ip_bound,
    )?;

    // Idempotent create: an existing user matching the request is a no-op, so a caller can retry
    // safely. Checked after the pass identity checks (PDA, user_payer, client_ip) so a no-op still
    // needs the caller's own pass, and before the tenant-allowlist, epoch, device-status, and
    // capacity gates: those apply to adding a user, not to retrying one.
    if already_exists {
        if core.user_account.owner != program_id {
            return Err(ProgramError::IncorrectProgramId);
        }
        let existing = User::try_from(core.user_account)?;
        let requested_tenant = core.tenant_account.map(|a| *a.key).unwrap_or_default();
        if existing.owner != effective_owner
            || existing.device_pk != *core.device_account.key
            || existing.user_type != user_type
            || existing.tenant_pk != requested_tenant
        {
            msg!(
                "user exists with owner {} device {} type {} tenant {}; requested owner {} device {} type {} tenant {}",
                existing.owner,
                existing.device_pk,
                existing.user_type,
                existing.tenant_pk,
                effective_owner,
                core.device_account.key,
                user_type,
                requested_tenant
            );
            return Err(ProgramError::AccountAlreadyInitialized);
        }
        // A ban is terminal; fail fast instead of leaving the caller polling a user that will
        // never activate.
        if existing.status == UserStatus::Banned {
            msg!("user {} is banned", core.user_account.key);
            return Err(DoubleZeroError::InvalidStatus.into());
        }
        return Ok(None);
    }

    // Enforce tenant_allowlist for unicast users only. Multicast connections are not
    // tenant-scoped, so the access-pass tenant_allowlist does not apply to them.
    if user_type != UserType::Multicast {
        if accesspass
            .tenant_allowlist
            .iter()
            .any(|pk| *pk != Pubkey::default())
        {
            let user_tenant_pk = core.tenant_account.map(|a| *a.key).unwrap_or_default();
            if !accesspass.tenant_allowlist.contains(&user_tenant_pk) {
                msg!(
                    "Tenant {} not in access-pass tenant_allowlist {:?}",
                    user_tenant_pk,
                    accesspass.tenant_allowlist
                );
                return Err(DoubleZeroError::TenantNotInAccessPassAllowlist.into());
            }
        } else if let Some(tenant_account) = core.tenant_account {
            let tenant = Tenant::try_from(tenant_account)?;
            msg!(
                "Access-pass has no tenant_allowlist, but user creation specifies tenant {}",
                tenant.code
            );
            return Err(DoubleZeroError::TenantNotInAccessPassAllowlist.into());
        }
    }

    // Enforce epoch validity for unicast users only. Multicast access (publisher or
    // subscriber) is governed by mgroup_*_allowlist on the access pass, not by epoch.
    if user_type.is_epoch_gated()
        && !epoch_allows_connection(user_type, accesspass.last_access_epoch, clock.epoch)
    {
        msg!(
            "Invalid epoch last_access_epoch: {} < current_epoch: {}",
            accesspass.last_access_epoch,
            clock.epoch
        );
        return Err(DoubleZeroError::AccessPassUnauthorized.into());
    }

    // Read validator_pubkey from AccessPass
    let validator_pubkey = match &accesspass.accesspass_type {
        AccessPassType::SolanaValidator(pk) => *pk,
        _ => Pubkey::default(),
    };

    let mut device = Device::try_from(core.device_account)?;

    // A transit device carries no users, and it may have no public IP for a tunnel to end
    // on. No payer can bypass this, QA and foundation holders included.
    if device.device_type == DeviceType::Transit {
        msg!(
            "Device {} is a transit device; a user must connect to a hybrid or edge device",
            device.code
        );
        return Err(DoubleZeroError::UserOnTransitDevice.into());
    }

    // A QA holder skips the device and seat caps below. Each check reads it last, so it is
    // evaluated only for a request that hits a cap.
    let is_qa = || payer_holds(permission_flags::QA);

    // Only activated devices can have users, unless the payer holds FOUNDATION or QA.
    if device.status != DeviceStatus::Activated && !payer_holds(USER_CREATE_DEVICE_STATUS_FLAGS) {
        msg!("{:?}", device);
        return Err(DoubleZeroError::InvalidStatus.into());
    }

    if device.users_count + device.reserved_seats >= device.max_users && !is_qa() {
        msg!("{:?}", device);
        return Err(DoubleZeroError::MaxUsersExceeded.into());
    }

    // Check per-type limits (when max > 0, the limit is enforced)
    match user_type {
        UserType::Multicast => {
            if is_publisher {
                if device.max_multicast_publishers > 0
                    && device.multicast_publishers_count >= device.max_multicast_publishers
                    && !is_qa()
                {
                    msg!(
                        "Max multicast publishers exceeded: count={}, max={}",
                        device.multicast_publishers_count,
                        device.max_multicast_publishers
                    );
                    return Err(DoubleZeroError::MaxMulticastPublishersExceeded.into());
                }
            } else if device.max_multicast_subscribers > 0
                && device.multicast_subscribers_count >= device.max_multicast_subscribers
                && !is_qa()
            {
                msg!(
                    "Max multicast subscribers exceeded: count={}, max={}",
                    device.multicast_subscribers_count,
                    device.max_multicast_subscribers
                );
                return Err(DoubleZeroError::MaxMulticastSubscribersExceeded.into());
            }
        }
        _ => {
            if device.max_unicast_users > 0
                && device.unicast_users_count >= device.max_unicast_users
                && !is_qa()
            {
                msg!(
                    "Max unicast users exceeded: count={}, max={}",
                    device.unicast_users_count,
                    device.max_unicast_users
                );
                return Err(DoubleZeroError::MaxUnicastUsersExceeded.into());
            }
        }
    }

    // Count the user on the pass by category, and enforce the per-category caps on an EdgeSeat
    // pass. On error the processor returns before any account is written, so no state is persisted.
    if take_pass_seat {
        accesspass.try_take_pass_seat(user_type)?;
    }

    // All validations passed - now update counters
    accesspass.connection_count += 1;
    accesspass.status = AccessPassStatus::Connected;

    device.reference_count += 1;
    device.users_count += 1;
    match user_type {
        UserType::Multicast => {
            if is_publisher {
                device.multicast_publishers_count += 1;
            } else {
                device.multicast_subscribers_count += 1;
            }
        }
        _ => {
            device.unicast_users_count += 1;
        }
    }

    // Handle tenant reference counting and get tenant_pk
    let tenant_pk = if let Some(tenant_account) = core.tenant_account {
        let mut tenant = Tenant::try_from(tenant_account)?;

        tenant.reference_count = tenant
            .reference_count
            .checked_add(1)
            .ok_or(DoubleZeroError::InvalidIndex)?;

        try_acc_write(&tenant, tenant_account, core.payer_account, accounts)?;

        *tenant_account.key
    } else {
        Pubkey::default()
    };

    let user = User {
        account_type: AccountType::User,
        owner: effective_owner,
        bump_seed,
        index: 0,
        tenant_pk,
        user_type,
        device_pk: *core.device_account.key,
        cyoa_type,
        client_ip,
        dz_ip: Ipv4Addr::UNSPECIFIED,
        tunnel_id: 0,
        tunnel_net: NetworkV4::default(),
        status: UserStatus::Activated,
        publishers: vec![],
        subscribers: vec![],
        validator_pubkey,
        tunnel_endpoint,
        tunnel_flags: if is_publisher {
            TunnelFlags::CreatedAsPublisher as u8
        } else {
            0
        },
        bgp_status: BGPStatus::Unknown,
        last_bgp_up_at: 0,
        last_bgp_reported_at: 0,
        bgp_rtt_ns: 0,
        // Feeds are joined post-creation via SubscribeFeed, or by CreateSubscribeUser's gate.
        feed_pks: vec![],
        accesspass_pk: *core.accesspass_account.key,
        holds_pass_seat: take_pass_seat,
    };

    Ok(Some(CreateUserCoreResult {
        user: Box::new(user),
        device,
        accesspass,
        bump_seed,
    }))
}
