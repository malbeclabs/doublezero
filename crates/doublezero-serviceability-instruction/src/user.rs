//! User-domain instruction builders.

use crate::common;
use doublezero_serviceability::{
    instructions::DoubleZeroInstruction,
    pda::{get_globalstate_pda, get_resource_extension_pda, get_user_pda},
    processors::user::{
        check_access_pass::CheckUserAccessPassArgs, create::UserCreateIbrlArgs,
        create_subscribe::UserCreateSubscribeArgs, delete::UserDeleteArgs,
        requestban::UserRequestBanArgs, set_bgp_status::SetUserBGPStatusArgs,
        update::UserUpdateArgs,
    },
    resource::ResourceType,
    state::accesspass::AccessPassKind,
};
use solana_program::{
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
};

/// `CreateSubscribeUser` (variant 59).
///
/// Account layout (processor `next_account_info` order), before the trailing
/// `[payer, system]` appended by `common::build_with_permission`:
///
/// ```text
/// user                        (writable)  — get_user_pda(client_ip, user_type)
/// device                      (writable)
/// mgroup                      (writable)
/// accesspass                  (writable)
/// globalstate                 (writable)
/// user_tunnel_block           (writable)  — ResourceType::UserTunnelBlock
/// multicast_publisher_block   (writable)  — ResourceType::MulticastPublisherBlock
/// device_tunnel_ids           (writable)  — ResourceType::TunnelIds(device, 0)
/// dz_prefix_block[i]          (writable)  — one per dz_prefix_count
/// extra_mgroup[i]             (writable)  — one per extra_groups entry
/// feed[i]                     (readonly)  — one per feeds entry
/// ```
///
/// A further optional account, the **Instructions sysvar**, is appended *after*
/// everything — after `[payer, system]` and after any Permission account — whenever the
/// args carry an RFC-27 `ip_proof`. The processor peels it off the tail by its fixed
/// key (`split_trailing_instructions_sysvar`) before any other parsing runs, so it
/// cannot be confused with the Permission slot below. The builder appends it itself:
/// the proof cannot be validated without it, so a caller supplying one must not be
/// able to build a transaction that is certain to fail.
///
/// `CreateSubscribeUser` is in the **`split_trailing_permission`** family (it
/// routes through `authorize()` for the USER_ADMIN owner-override), NOT the
/// length-detected family. The `feeds` sit in the leading slice (before
/// `[payer, system]`); the payer's Permission PDA is appended *after*
/// `[payer, system]` and the processor peels it by PDA match — so the two never
/// collide. This builder is therefore assigned to `common::build_with_permission`.
/// `dz_prefix_count` is written back into the args
/// so it always matches the number of `dz_prefix_block` accounts produced, and
/// `extra_group_count` is likewise DERIVED from `extra_groups.len()`.
#[allow(clippy::too_many_arguments)]
pub fn create_subscribe_user(
    program_id: &Pubkey,
    payer: &Pubkey,
    device: &Pubkey,
    mgroup: &Pubkey,
    accesspass: &Pubkey,
    dz_prefix_count: u8,
    extra_groups: &[Pubkey],
    feeds: &[Pubkey],
    mut args: UserCreateSubscribeArgs,
) -> Instruction {
    // The processor rejects `dz_prefix_count == 0` as its first statement
    // (create_subscribe.rs) — CreateSubscribeUser requires on-chain allocation — so a
    // zero here can only ever fail. Catch it cheaply in debug builds.
    debug_assert!(
        dz_prefix_count > 0,
        "dz_prefix_count must be > 0; CreateSubscribeUser requires on-chain allocation"
    );
    // The write-back overwrites any caller-set `dz_prefix_count`; assert they agree
    // (or the caller left it zero) to catch confusion cheaply in debug builds.
    debug_assert!(
        args.dz_prefix_count == 0 || args.dz_prefix_count == dz_prefix_count,
        "caller-set dz_prefix_count {} disagrees with {dz_prefix_count}",
        args.dz_prefix_count
    );
    args.dz_prefix_count = dz_prefix_count;
    args.extra_group_count = u8::try_from(extra_groups.len())
        .expect("extra_groups cannot exceed the transaction account limit");

    let (user, _) = get_user_pda(program_id, &args.client_ip, args.user_type);
    let (globalstate, _) = get_globalstate_pda(program_id);
    let (user_tunnel_block, _, _) =
        get_resource_extension_pda(program_id, ResourceType::UserTunnelBlock);
    let (multicast_publisher_block, _, _) =
        get_resource_extension_pda(program_id, ResourceType::MulticastPublisherBlock);
    let (device_tunnel_ids, _, _) =
        get_resource_extension_pda(program_id, ResourceType::TunnelIds(*device, 0));

    let mut accounts = vec![
        AccountMeta::new(user, false),
        AccountMeta::new(*device, false),
        AccountMeta::new(*mgroup, false),
        AccountMeta::new(*accesspass, false),
        AccountMeta::new(globalstate, false),
        AccountMeta::new(user_tunnel_block, false),
        AccountMeta::new(multicast_publisher_block, false),
        AccountMeta::new(device_tunnel_ids, false),
    ];

    for idx in 0..dz_prefix_count as usize {
        let (dz_prefix, _, _) =
            get_resource_extension_pda(program_id, ResourceType::DzPrefixBlock(*device, idx));
        accounts.push(AccountMeta::new(dz_prefix, false));
    }

    // Extra multicast groups (batch subscription), after the dz_prefix blocks and
    // before the feeds — matching the processor's trailing-region layout.
    accounts.extend(extra_groups.iter().map(|g| AccountMeta::new(*g, false)));

    // The feed accounts go BEFORE payer/system. The Permission PDA goes AFTER payer/system,
    // and the processor finds it by PDA match, so the feeds and the Permission never collide.
    accounts.extend(feeds.iter().map(|f| AccountMeta::new_readonly(*f, false)));

    // The proof cannot be verified without the sysvar, so a caller that supplies one gets it
    // appended here rather than a transaction that is certain to fail with
    // `IpProofInstructionsSysvarMissing`.
    let needs_instructions_sysvar = args.ip_proof.is_some();
    let instruction = common::build_with_permission(
        program_id,
        DoubleZeroInstruction::CreateSubscribeUser(args),
        accounts,
        payer,
    );
    if needs_instructions_sysvar {
        common::append_instructions_sysvar(instruction)
    } else {
        instruction
    }
}

/// `CreateIbrlUser` (variant 36).
///
/// Account layout (processor `next_account_info` order), before the trailing
/// `[payer, system]` appended by [`common::build`]:
///
/// ```text
/// user                        (writable)  — get_user_pda(client_ip, user_type)
/// device                      (writable)
/// accesspass                  (writable)
/// globalstate                 (writable)
/// user_tunnel_block           (writable)  — ResourceType::UserTunnelBlock
/// multicast_publisher_block   (writable)  — ResourceType::MulticastPublisherBlock
/// device_tunnel_ids           (writable)  — ResourceType::TunnelIds(device, 0)
/// dz_prefix_block[i]          (writable)  — one per dz_prefix_count
/// tenant                      (writable)  — OPTIONAL, only when Some and non-default
/// ```
///
/// A further optional account, the **Instructions sysvar**, is appended *after*
/// `[payer, system]` whenever the args carry an RFC-27 `ip_proof`. It is the one account
/// that may follow them, and it is safe there precisely because the processor peels it
/// off the tail by its fixed key (`split_trailing_instructions_sysvar`) *before* the
/// length arithmetic below runs — so the tenant detection still counts the same
/// accounts it always did. The builder appends it itself; see `create_subscribe_user`.
///
/// `CreateIbrlUser` is the genuine **length-detected** instruction: its processor
/// identifies the optional trailing `tenant` account via `accounts.len()` and
/// never calls `authorize()`. It is therefore assigned to [`common::build`] — a
/// Permission account must never be appended, or the count is corrupted.
pub fn create_ibrl_user(
    program_id: &Pubkey,
    payer: &Pubkey,
    device: &Pubkey,
    accesspass: &Pubkey,
    dz_prefix_count: u8,
    tenant: Option<Pubkey>,
    mut args: UserCreateIbrlArgs,
) -> Instruction {
    // The processor rejects `dz_prefix_count == 0` as its first statement (create.rs)
    // — CreateIbrlUser requires on-chain allocation — so a zero here can only ever fail.
    // Catch it cheaply in debug builds.
    debug_assert!(
        dz_prefix_count > 0,
        "dz_prefix_count must be > 0; CreateIbrlUser requires on-chain allocation"
    );
    args.dz_prefix_count = dz_prefix_count;

    let (user, _) = get_user_pda(program_id, &args.client_ip, args.user_type);
    let (globalstate, _) = get_globalstate_pda(program_id);
    let (user_tunnel_block, _, _) =
        get_resource_extension_pda(program_id, ResourceType::UserTunnelBlock);
    let (multicast_publisher_block, _, _) =
        get_resource_extension_pda(program_id, ResourceType::MulticastPublisherBlock);
    let (device_tunnel_ids, _, _) =
        get_resource_extension_pda(program_id, ResourceType::TunnelIds(*device, 0));

    let mut accounts = vec![
        AccountMeta::new(user, false),
        AccountMeta::new(*device, false),
        AccountMeta::new(*accesspass, false),
        AccountMeta::new(globalstate, false),
        AccountMeta::new(user_tunnel_block, false),
        AccountMeta::new(multicast_publisher_block, false),
        AccountMeta::new(device_tunnel_ids, false),
    ];
    for idx in 0..dz_prefix_count as usize {
        let (dz_prefix, _, _) =
            get_resource_extension_pda(program_id, ResourceType::DzPrefixBlock(*device, idx));
        accounts.push(AccountMeta::new(dz_prefix, false));
    }
    if let Some(tenant) = tenant {
        if tenant != Pubkey::default() {
            accounts.push(AccountMeta::new(tenant, false));
        }
    }

    // See `create_subscribe_user`: a supplied proof brings its own sysvar account.
    let needs_instructions_sysvar = args.ip_proof.is_some();
    let instruction = common::build(
        program_id,
        DoubleZeroInstruction::CreateIbrlUser(args),
        accounts,
        payer,
    );
    if needs_instructions_sysvar {
        common::append_instructions_sysvar(instruction)
    } else {
        instruction
    }
}

/// `UpdateUser` (variant 39).
///
/// Account layout, before the trailing accounts:
///
/// ```text
/// user                        (writable)
/// globalstate                 (writable)
/// user_tunnel_block           (writable)  — ResourceType::UserTunnelBlock
/// multicast_publisher_block   (writable)  — ResourceType::MulticastPublisherBlock
/// device_tunnel_ids           (writable)  — ResourceType::TunnelIds(device, 0)
/// dz_prefix_block[i]          (writable)  — one per dz_prefix_count
/// // only when args.tenant_pk.is_some():
/// old_tenant                  (readonly when default, else writable) — user.tenant_pk
/// new_tenant                  (writable)  — args.tenant_pk
/// ```
///
/// `args.dz_prefix_count` is written from `dz_prefix_count`. Routes through
/// `authorize()` via `split_trailing_permission` -> [`common::build_with_permission`].
pub fn update_user(
    program_id: &Pubkey,
    payer: &Pubkey,
    user: &Pubkey,
    device: &Pubkey,
    dz_prefix_count: u8,
    old_tenant: &Pubkey,
    mut args: UserUpdateArgs,
) -> Instruction {
    // The processor rejects `dz_prefix_count == 0` as its first statement
    // (update.rs) — UpdateUser requires on-chain allocation — so a zero here can only
    // ever fail. Catch it cheaply in debug builds.
    debug_assert!(
        dz_prefix_count > 0,
        "dz_prefix_count must be > 0; UpdateUser requires on-chain allocation"
    );
    args.dz_prefix_count = dz_prefix_count;
    // This builder always emits the `multicast_publisher_block` account, so the
    // declared count MUST be > 0 or the processor (which reads that account only
    // when `multicast_publisher_count > 0`) would skip it and misread every
    // following account. Written back here for the same reason as
    // `dz_prefix_count`: keep the declared count and the account list in lockstep.
    args.multicast_publisher_count = 1;

    let (globalstate, _) = get_globalstate_pda(program_id);
    let (user_tunnel_block, _, _) =
        get_resource_extension_pda(program_id, ResourceType::UserTunnelBlock);
    let (multicast_publisher_block, _, _) =
        get_resource_extension_pda(program_id, ResourceType::MulticastPublisherBlock);
    let (device_tunnel_ids, _, _) =
        get_resource_extension_pda(program_id, ResourceType::TunnelIds(*device, 0));

    let mut accounts = vec![
        AccountMeta::new(*user, false),
        AccountMeta::new(globalstate, false),
        AccountMeta::new(user_tunnel_block, false),
        AccountMeta::new(multicast_publisher_block, false),
        AccountMeta::new(device_tunnel_ids, false),
    ];
    for idx in 0..dz_prefix_count as usize {
        let (dz_prefix, _, _) =
            get_resource_extension_pda(program_id, ResourceType::DzPrefixBlock(*device, idx));
        accounts.push(AccountMeta::new(dz_prefix, false));
    }
    // Reference-count adjustment on tenant change: old (readonly when default so the
    // runtime accepts it; the processor skips a default key) then new.
    if let Some(new_tenant) = args.tenant_pk {
        if *old_tenant == Pubkey::default() {
            accounts.push(AccountMeta::new_readonly(*old_tenant, false));
        } else {
            accounts.push(AccountMeta::new(*old_tenant, false));
        }
        accounts.push(AccountMeta::new(new_tenant, false));
    }

    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::UpdateUser(args),
        accounts,
        payer,
    )
}

/// `Delete<Kind>User` (variants 130-134), chosen by `kind`. The program refuses the call when
/// the stored access pass is a different kind, so `kind` must be what the caller intends to
/// delete, not a value read back from the pass.
///
/// Account layout, before the trailing accounts:
///
/// ```text
/// user                        (writable)
/// accesspass                  (writable)
/// globalstate                 (writable)
/// device                      (writable)
/// user_tunnel_block           (writable)  — ResourceType::UserTunnelBlock
/// multicast_publisher_block   (writable)  — ResourceType::MulticastPublisherBlock
/// device_tunnel_ids           (writable)  — ResourceType::TunnelIds(device, 0)
/// dz_prefix_block[i]          (writable)  — one per dz_prefix_count
/// tenant                      (writable)  — OPTIONAL, only when non-default
/// owner                       (writable)  — user.owner
/// ```
///
/// The processor detects the optional tenant from onchain state (not `accounts.len()`)
/// and calls `authorize()` positionally, so this builder routes to
/// [`common::build_with_permission`].
#[allow(clippy::too_many_arguments)]
pub fn delete_user(
    program_id: &Pubkey,
    payer: &Pubkey,
    user: &Pubkey,
    accesspass: &Pubkey,
    device: &Pubkey,
    dz_prefix_count: u8,
    tenant: Option<Pubkey>,
    owner: &Pubkey,
    kind: AccessPassKind,
    mut args: UserDeleteArgs,
) -> Instruction {
    // The processor rejects `dz_prefix_count == 0` as its first statement
    // (delete.rs) — DeleteUser requires on-chain deallocation — so a zero here can
    // only ever fail. Catch it cheaply in debug builds.
    debug_assert!(
        dz_prefix_count > 0,
        "dz_prefix_count must be > 0; DeleteUser requires on-chain deallocation"
    );

    args.dz_prefix_count = dz_prefix_count;
    // This builder always emits the `multicast_publisher_block` account, so the
    // declared count MUST be > 0 or the processor (which reads that account only
    // when `multicast_publisher_count > 0`) would skip it and misread every
    // following account. Written back here for the same reason as
    // `dz_prefix_count`: keep the declared count and the account list in lockstep.
    args.multicast_publisher_count = 1;

    let (globalstate, _) = get_globalstate_pda(program_id);
    let (user_tunnel_block, _, _) =
        get_resource_extension_pda(program_id, ResourceType::UserTunnelBlock);
    let (multicast_publisher_block, _, _) =
        get_resource_extension_pda(program_id, ResourceType::MulticastPublisherBlock);
    let (device_tunnel_ids, _, _) =
        get_resource_extension_pda(program_id, ResourceType::TunnelIds(*device, 0));

    let mut accounts = vec![
        AccountMeta::new(*user, false),
        AccountMeta::new(*accesspass, false),
        AccountMeta::new(globalstate, false),
        AccountMeta::new(*device, false),
        AccountMeta::new(user_tunnel_block, false),
        AccountMeta::new(multicast_publisher_block, false),
        AccountMeta::new(device_tunnel_ids, false),
    ];
    for idx in 0..dz_prefix_count as usize {
        let (dz_prefix, _, _) =
            get_resource_extension_pda(program_id, ResourceType::DzPrefixBlock(*device, idx));
        accounts.push(AccountMeta::new(dz_prefix, false));
    }
    if let Some(tenant) = tenant {
        if tenant != Pubkey::default() {
            accounts.push(AccountMeta::new(tenant, false));
        }
    }
    accounts.push(AccountMeta::new(*owner, false));

    let instruction = match kind {
        AccessPassKind::Prepaid => DoubleZeroInstruction::DeletePrepaidUser(args),
        AccessPassKind::SolanaValidator => DoubleZeroInstruction::DeleteSolanaValidatorUser(args),
        AccessPassKind::SolanaRPC => DoubleZeroInstruction::DeleteSolanaRPCUser(args),
        AccessPassKind::Others => DoubleZeroInstruction::DeleteOthersUser(args),
        AccessPassKind::EdgeSeat => DoubleZeroInstruction::DeleteEdgeSeatUser(args),
    };

    common::build_with_permission(program_id, instruction, accounts, payer)
}

/// `RequestBanUser` (variant 44).
///
/// Account layout, before the trailing accounts:
///
/// ```text
/// user                        (writable)
/// globalstate                 (writable)
/// user_tunnel_block           (writable)  — ResourceType::UserTunnelBlock
/// multicast_publisher_block   (writable)  — ResourceType::MulticastPublisherBlock
/// device_tunnel_ids           (writable)  — ResourceType::TunnelIds(device, 0)
/// dz_prefix_block[i]          (writable)  — one per dz_prefix_count
/// ```
pub fn request_ban_user(
    program_id: &Pubkey,
    payer: &Pubkey,
    user: &Pubkey,
    device: &Pubkey,
    dz_prefix_count: u8,
    mut args: UserRequestBanArgs,
) -> Instruction {
    // The processor rejects `dz_prefix_count == 0` as its first statement
    // (requestban.rs) — RequestBanUser requires on-chain deallocation — so a zero here
    // can only ever fail. Catch it cheaply in debug builds.
    debug_assert!(
        dz_prefix_count > 0,
        "dz_prefix_count must be > 0; RequestBanUser requires on-chain deallocation"
    );
    args.dz_prefix_count = dz_prefix_count;
    // This builder always emits the `multicast_publisher_block` account, so the
    // declared count MUST be > 0 or the processor (which reads that account only
    // when `multicast_publisher_count > 0`) would skip it and misread every
    // following account. Written back here for the same reason as
    // `dz_prefix_count`: keep the declared count and the account list in lockstep.
    args.multicast_publisher_count = 1;

    let (globalstate, _) = get_globalstate_pda(program_id);
    let (user_tunnel_block, _, _) =
        get_resource_extension_pda(program_id, ResourceType::UserTunnelBlock);
    let (multicast_publisher_block, _, _) =
        get_resource_extension_pda(program_id, ResourceType::MulticastPublisherBlock);
    let (device_tunnel_ids, _, _) =
        get_resource_extension_pda(program_id, ResourceType::TunnelIds(*device, 0));

    let mut accounts = vec![
        AccountMeta::new(*user, false),
        AccountMeta::new(globalstate, false),
        AccountMeta::new(user_tunnel_block, false),
        AccountMeta::new(multicast_publisher_block, false),
        AccountMeta::new(device_tunnel_ids, false),
    ];
    for idx in 0..dz_prefix_count as usize {
        let (dz_prefix, _, _) =
            get_resource_extension_pda(program_id, ResourceType::DzPrefixBlock(*device, idx));
        accounts.push(AccountMeta::new(dz_prefix, false));
    }

    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::RequestBanUser(args),
        accounts,
        payer,
    )
}

/// `CheckUserAccessPass` (variant 71).
///
/// Account layout, before the trailing accounts:
///
/// ```text
/// user         (writable)
/// accesspass   (writable)  — get_accesspass_pda(user.client_ip, user.owner)
/// globalstate  (writable)
/// ```
pub fn check_user_access_pass(
    program_id: &Pubkey,
    payer: &Pubkey,
    user: &Pubkey,
    accesspass: &Pubkey,
    args: CheckUserAccessPassArgs,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    let accounts = vec![
        AccountMeta::new(*user, false),
        AccountMeta::new(*accesspass, false),
        AccountMeta::new(globalstate, false),
    ];
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::CheckUserAccessPass(args),
        accounts,
        payer,
    )
}

/// `SetUserBGPStatus` (variant 106).
///
/// Account layout, before the trailing accounts:
///
/// ```text
/// user    (writable)
/// device  (readonly)
/// ```
///
/// The processor authorizes by checking that the payer equals the device's
/// `metrics_publisher_pk` — it does NOT call `authorize()`, so this is assigned to
/// [`common::build`] (no Permission account). Note there is no globalstate account.
pub fn set_user_bgp_status(
    program_id: &Pubkey,
    payer: &Pubkey,
    user: &Pubkey,
    device: &Pubkey,
    args: SetUserBGPStatusArgs,
) -> Instruction {
    let accounts = vec![
        AccountMeta::new(*user, false),
        AccountMeta::new_readonly(*device, false),
    ];
    common::build(
        program_id,
        DoubleZeroInstruction::SetUserBGPStatus(args),
        accounts,
        payer,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use doublezero_ip_proof::IpOwnershipProof;
    use doublezero_serviceability::state::user::{BGPStatus, UserCYOA, UserType};
    use solana_system_interface::program as system_program;
    use std::net::Ipv4Addr;

    /// Contents are irrelevant here — only whether the field is `Some` drives the account list.
    fn dummy_proof(client_ip: Ipv4Addr) -> IpOwnershipProof {
        IpOwnershipProof {
            version: 1,
            payer: Pubkey::new_unique(),
            client_ip,
            epoch: 7,
            user_type: UserType::IBRLWithAllocatedIP as u8,
            signature: [0u8; 64],
        }
    }

    fn base_args(client_ip: Ipv4Addr) -> UserCreateSubscribeArgs {
        UserCreateSubscribeArgs {
            user_type: UserType::IBRLWithAllocatedIP,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip,
            publisher: true,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 0,
            owner: Pubkey::default(),
            ip_proof: None,
            extra_group_count: 0,
        }
    }

    #[test]
    fn test_create_subscribe_user_no_feed() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let device = Pubkey::new_unique();
        let mgroup = Pubkey::new_unique();
        let accesspass = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        let args = base_args(client_ip);
        let ix = create_subscribe_user(
            &pid,
            &payer,
            &device,
            &mgroup,
            &accesspass,
            1,
            &[],
            &[],
            args.clone(),
        );

        assert_eq!(ix.data[0], 59);
        // Assert the full args round-trips: the builder's `mut args` write-back
        // must touch ONLY `dz_prefix_count`, and future fields are pinned too.
        let expected = UserCreateSubscribeArgs {
            dz_prefix_count: 1,
            ..args
        };
        let decoded = DoubleZeroInstruction::unpack(&ix.data).unwrap();
        match decoded {
            DoubleZeroInstruction::CreateSubscribeUser(a) => assert_eq!(a, expected),
            other => panic!("unexpected variant: {other:?}"),
        }

        let (user, _) = get_user_pda(&pid, &client_ip, UserType::IBRLWithAllocatedIP);
        let (globalstate, _) = get_globalstate_pda(&pid);
        let (user_tunnel_block, _, _) =
            get_resource_extension_pda(&pid, ResourceType::UserTunnelBlock);
        let (multicast_publisher_block, _, _) =
            get_resource_extension_pda(&pid, ResourceType::MulticastPublisherBlock);
        let (device_tunnel_ids, _, _) =
            get_resource_extension_pda(&pid, ResourceType::TunnelIds(device, 0));
        let (dz_prefix0, _, _) =
            get_resource_extension_pda(&pid, ResourceType::DzPrefixBlock(device, 0));

        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(user, false),
                AccountMeta::new(device, false),
                AccountMeta::new(mgroup, false),
                AccountMeta::new(accesspass, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(user_tunnel_block, false),
                AccountMeta::new(multicast_publisher_block, false),
                AccountMeta::new(device_tunnel_ids, false),
                AccountMeta::new(dz_prefix0, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_create_subscribe_user_with_feed_is_readonly_and_last_before_trailing() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let device = Pubkey::new_unique();
        let feed = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        let ix = create_subscribe_user(
            &pid,
            &payer,
            &device,
            &Pubkey::new_unique(),
            &Pubkey::new_unique(),
            1,
            &[],
            &[feed],
            base_args(client_ip),
        );

        // 8 fixed + 1 dz_prefix + feed + payer + system + permission = 13.
        assert_eq!(ix.accounts.len(), 13);
        // Feed sits right before the payer/system trailing pair, read-only.
        let feed_meta = &ix.accounts[ix.accounts.len() - 4];
        assert_eq!(feed_meta.pubkey, feed);
        assert!(!feed_meta.is_writable);
        assert!(!feed_meta.is_signer);
        // The payer's Permission PDA is last, read-only.
        assert_eq!(
            ix.accounts.last().unwrap(),
            &common::permission_meta(&pid, &payer)
        );
    }

    #[test]
    fn test_create_subscribe_user_appends_the_instructions_sysvar_for_a_proof() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        let device = Pubkey::new_unique();
        let mgroup = Pubkey::new_unique();
        let accesspass = Pubkey::new_unique();

        let build = |ip_proof| {
            create_subscribe_user(
                &pid,
                &payer,
                &device,
                &mgroup,
                &accesspass,
                1,
                &[],
                &[],
                UserCreateSubscribeArgs {
                    ip_proof,
                    ..base_args(client_ip)
                },
            )
        };

        // Without a proof the account list is untouched: 8 fixed + 1 dz_prefix + payer + system
        // + permission.
        let without = build(None);
        assert_eq!(without.accounts.len(), 12);
        assert_eq!(
            without.accounts.last().unwrap(),
            &common::permission_meta(&pid, &payer)
        );

        // With one, the sysvar is appended last and read-only. The processor cannot verify the
        // proof without it, so building a transaction that is certain to fail with
        // `IpProofInstructionsSysvarMissing` must not be reachable through the builder.
        let with = build(Some(dummy_proof(client_ip)));
        assert_eq!(with.accounts.len(), 13);
        let sysvar = with.accounts.last().unwrap();
        assert_eq!(sysvar.pubkey, solana_program::sysvar::instructions::ID);
        assert!(!sysvar.is_writable);
        assert!(!sysvar.is_signer);
        // Everything ahead of it is exactly the no-proof layout, Permission included.
        assert_eq!(with.accounts[..12], without.accounts[..]);
    }

    #[test]
    fn test_create_user_appends_the_instructions_sysvar_after_payer_and_system() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let device = Pubkey::new_unique();
        let tenant = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        // With the optional tenant present too, so the ordering that the processor's length
        // arithmetic depends on is pinned: [.., tenant, payer, system, sysvar].
        let ix = create_ibrl_user(
            &pid,
            &payer,
            &device,
            &Pubkey::new_unique(),
            1,
            Some(tenant),
            UserCreateIbrlArgs {
                ip_proof: Some(dummy_proof(client_ip)),
                ..create_args(client_ip)
            },
        );

        // 7 fixed + 1 dz_prefix + tenant + payer + system + sysvar = 12.
        assert_eq!(ix.accounts.len(), 12);
        assert_eq!(ix.accounts[8].pubkey, tenant);
        assert_eq!(ix.accounts[9].pubkey, payer);
        assert_eq!(ix.accounts[10].pubkey, system_program::ID);
        assert_eq!(
            ix.accounts[11].pubkey,
            solana_program::sysvar::instructions::ID
        );
        assert!(!ix.accounts[11].is_writable);
    }

    /// Extra groups sit between the dz_prefix blocks and the feeds, writable, and
    /// `extra_group_count` is derived from the slice length. Each feed is readonly.
    #[test]
    fn test_create_subscribe_user_extra_groups_between_dz_prefix_and_feeds() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let device = Pubkey::new_unique();
        let feed1 = Pubkey::new_unique();
        let feed2 = Pubkey::new_unique();
        let extra1 = Pubkey::new_unique();
        let extra2 = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        let ix = create_subscribe_user(
            &pid,
            &payer,
            &device,
            &Pubkey::new_unique(),
            &Pubkey::new_unique(),
            1,
            &[extra1, extra2],
            &[feed1, feed2],
            base_args(client_ip),
        );

        match DoubleZeroInstruction::unpack(&ix.data).unwrap() {
            DoubleZeroInstruction::CreateSubscribeUser(a) => assert_eq!(a.extra_group_count, 2),
            other => panic!("unexpected variant: {other:?}"),
        }

        // 8 fixed + 1 dz_prefix + 2 extras + 2 feeds + payer + system + permission = 16.
        assert_eq!(ix.accounts.len(), 16);
        let (dz_prefix0, _, _) =
            get_resource_extension_pda(&pid, ResourceType::DzPrefixBlock(device, 0));
        assert_eq!(ix.accounts[8].pubkey, dz_prefix0);
        assert_eq!(ix.accounts[9], AccountMeta::new(extra1, false));
        assert_eq!(ix.accounts[10], AccountMeta::new(extra2, false));
        assert_eq!(ix.accounts[11], AccountMeta::new_readonly(feed1, false));
        assert_eq!(ix.accounts[12], AccountMeta::new_readonly(feed2, false));
    }

    /// Legacy-transaction packet limit. A serviceability transaction has no address lookup
    /// tables, so this is the hard ceiling on `dz_prefix_count`.
    const MAX_TRANSACTION_SIZE: usize = 1232;

    /// Serialized size of the transaction the SDK actually sends: the compute-budget prelude,
    /// then these instructions, signed by the payer alone.
    fn transaction_size(payer: &Pubkey, instructions: &[Instruction]) -> usize {
        let mut all = common::compute_budget_prelude().to_vec();
        all.extend_from_slice(instructions);
        let message = solana_sdk::message::Message::new(&all, Some(payer));
        // One byte of signature count plus one 64-byte signature plus the message.
        1 + 64 + message.serialize().len()
    }

    /// The largest `dz_prefix_count` for which `build` still fits one transaction.
    fn max_dz_prefix_count(build: impl Fn(u8) -> (Pubkey, Vec<Instruction>)) -> u8 {
        (1..=u8::MAX)
            .take_while(|&count| {
                let (payer, instructions) = build(count);
                transaction_size(&payer, &instructions) <= MAX_TRANSACTION_SIZE
            })
            .last()
            .expect("a single dz_prefix must always fit")
    }

    /// RFC-27 costs ~300 bytes of packet: the 111-byte `Option<IpOwnershipProof>` in the args, a
    /// 169-byte Ed25519 instruction, and two more account keys (the Instructions sysvar and the
    /// Ed25519 program). That is worth about eleven `dz_prefix_block` slots, and these numbers pin
    /// the remaining headroom so a future field cannot quietly eat the rest of it. Real devices
    /// carry one or two prefixes, so the margin is large either way.
    #[test]
    fn test_create_user_with_a_proof_leaves_dz_prefix_headroom() {
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);
        let build = |ip_proof: Option<IpOwnershipProof>| {
            move |dz_prefix_count: u8| {
                let pid = Pubkey::new_unique();
                let payer = Pubkey::new_unique();
                let ix = create_ibrl_user(
                    &pid,
                    &payer,
                    &Pubkey::new_unique(),
                    &Pubkey::new_unique(),
                    dz_prefix_count,
                    Some(Pubkey::new_unique()),
                    UserCreateIbrlArgs {
                        ip_proof,
                        ..create_args(client_ip)
                    },
                );
                let instructions = match ip_proof {
                    Some(proof) => crate::ip_proof::with_ed25519_verification(
                        &Pubkey::new_unique(),
                        &proof,
                        ix,
                    )
                    .to_vec(),
                    None => vec![ix],
                };
                (payer, instructions)
            }
        };

        assert_eq!(max_dz_prefix_count(build(None)), 21);
        assert_eq!(
            max_dz_prefix_count(build(Some(dummy_proof(client_ip)))),
            10,
            "RFC-27 must leave room for a realistic dz_prefix_count"
        );
    }

    #[test]
    fn test_create_subscribe_user_with_a_proof_leaves_dz_prefix_headroom() {
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);
        let build = |ip_proof: Option<IpOwnershipProof>| {
            move |dz_prefix_count: u8| {
                let pid = Pubkey::new_unique();
                let payer = Pubkey::new_unique();
                let feed = Pubkey::new_unique();
                let ix = create_subscribe_user(
                    &pid,
                    &payer,
                    &Pubkey::new_unique(),
                    &Pubkey::new_unique(),
                    &Pubkey::new_unique(),
                    dz_prefix_count,
                    &[],
                    &[feed],
                    UserCreateSubscribeArgs {
                        ip_proof,
                        owner: Pubkey::new_unique(),
                        ..base_args(client_ip)
                    },
                );
                let instructions = match ip_proof {
                    Some(proof) => crate::ip_proof::with_ed25519_verification(
                        &Pubkey::new_unique(),
                        &proof,
                        ix,
                    )
                    .to_vec(),
                    None => vec![ix],
                };
                (payer, instructions)
            }
        };

        // One slot fewer than before the Permission PDA was appended (19 / 8).
        assert_eq!(max_dz_prefix_count(build(None)), 18);
        assert_eq!(
            max_dz_prefix_count(build(Some(dummy_proof(client_ip)))),
            7,
            "RFC-27 must leave room for a realistic dz_prefix_count"
        );
    }

    fn create_args(client_ip: Ipv4Addr) -> UserCreateIbrlArgs {
        UserCreateIbrlArgs {
            user_type: UserType::IBRLWithAllocatedIP,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 0,
            ip_proof: None,
        }
    }

    #[test]
    fn test_create_user_length_detected_no_permission() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let device = Pubkey::new_unique();
        let accesspass = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        let ix = create_ibrl_user(
            &pid,
            &payer,
            &device,
            &accesspass,
            1,
            None,
            create_args(client_ip),
        );
        assert_eq!(ix.data[0], 36);
        let (user, _) = get_user_pda(&pid, &client_ip, UserType::IBRLWithAllocatedIP);
        let (globalstate, _) = get_globalstate_pda(&pid);
        let (utb, _, _) = get_resource_extension_pda(&pid, ResourceType::UserTunnelBlock);
        let (mpb, _, _) = get_resource_extension_pda(&pid, ResourceType::MulticastPublisherBlock);
        let (dti, _, _) = get_resource_extension_pda(&pid, ResourceType::TunnelIds(device, 0));
        let (dz0, _, _) = get_resource_extension_pda(&pid, ResourceType::DzPrefixBlock(device, 0));
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(user, false),
                AccountMeta::new(device, false),
                AccountMeta::new(accesspass, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(utb, false),
                AccountMeta::new(mpb, false),
                AccountMeta::new(dti, false),
                AccountMeta::new(dz0, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
            ]
        );
        // build() path: no Permission account, ever.
        assert_eq!(ix.accounts.last().unwrap().pubkey, system_program::ID);
    }

    #[test]
    fn test_create_user_appends_non_default_tenant_before_trailing() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let device = Pubkey::new_unique();
        let tenant = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        let ix = create_ibrl_user(
            &pid,
            &payer,
            &device,
            &Pubkey::new_unique(),
            1,
            Some(tenant),
            create_args(client_ip),
        );
        // 7 fixed + 1 dz_prefix + tenant + payer + system = 11; tenant precedes payer.
        assert_eq!(ix.accounts.len(), 11);
        assert_eq!(ix.accounts[ix.accounts.len() - 3].pubkey, tenant);
        assert!(ix.accounts[ix.accounts.len() - 3].is_writable);

        // A default tenant is never appended.
        let ix2 = create_ibrl_user(
            &pid,
            &payer,
            &device,
            &Pubkey::new_unique(),
            1,
            Some(Pubkey::default()),
            create_args(client_ip),
        );
        assert_eq!(ix2.accounts.len(), 10);
    }

    #[test]
    fn test_update_user_with_tenant_change() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user = Pubkey::new_unique();
        let device = Pubkey::new_unique();
        let new_tenant = Pubkey::new_unique();

        let args = UserUpdateArgs {
            tenant_pk: Some(new_tenant),
            ..Default::default()
        };
        // old_tenant default -> appended read-only before new_tenant.
        let ix = update_user(&pid, &payer, &user, &device, 1, &Pubkey::default(), args);
        assert_eq!(ix.data[0], 39);
        // The builder always emits the mpb account, so it MUST pin
        // multicast_publisher_count > 0 to keep the declared count and the
        // account list in lockstep (else the processor skips the mpb slot and
        // misreads every following account).
        match DoubleZeroInstruction::unpack(&ix.data).unwrap() {
            DoubleZeroInstruction::UpdateUser(a) => assert_eq!(a.multicast_publisher_count, 1),
            other => panic!("unexpected variant: {other:?}"),
        }
        let (globalstate, _) = get_globalstate_pda(&pid);
        let (utb, _, _) = get_resource_extension_pda(&pid, ResourceType::UserTunnelBlock);
        let (mpb, _, _) = get_resource_extension_pda(&pid, ResourceType::MulticastPublisherBlock);
        let (dti, _, _) = get_resource_extension_pda(&pid, ResourceType::TunnelIds(device, 0));
        let (dz0, _, _) = get_resource_extension_pda(&pid, ResourceType::DzPrefixBlock(device, 0));
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(user, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(utb, false),
                AccountMeta::new(mpb, false),
                AccountMeta::new(dti, false),
                AccountMeta::new(dz0, false),
                AccountMeta::new_readonly(Pubkey::default(), false),
                AccountMeta::new(new_tenant, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_update_user_with_non_default_old_tenant_is_writable() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user = Pubkey::new_unique();
        let device = Pubkey::new_unique();
        let old_tenant = Pubkey::new_unique();
        let new_tenant = Pubkey::new_unique();

        let args = UserUpdateArgs {
            tenant_pk: Some(new_tenant),
            ..Default::default()
        };
        // old_tenant non-default -> appended WRITABLE (ref-count decrement) before new_tenant.
        let ix = update_user(&pid, &payer, &user, &device, 1, &old_tenant, args);
        assert_eq!(ix.data[0], 39);
        let (globalstate, _) = get_globalstate_pda(&pid);
        let (utb, _, _) = get_resource_extension_pda(&pid, ResourceType::UserTunnelBlock);
        let (mpb, _, _) = get_resource_extension_pda(&pid, ResourceType::MulticastPublisherBlock);
        let (dti, _, _) = get_resource_extension_pda(&pid, ResourceType::TunnelIds(device, 0));
        let (dz0, _, _) = get_resource_extension_pda(&pid, ResourceType::DzPrefixBlock(device, 0));
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(user, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(utb, false),
                AccountMeta::new(mpb, false),
                AccountMeta::new(dti, false),
                AccountMeta::new(dz0, false),
                AccountMeta::new(old_tenant, false),
                AccountMeta::new(new_tenant, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_update_user_no_tenant_change() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user = Pubkey::new_unique();
        let device = Pubkey::new_unique();

        let ix = update_user(
            &pid,
            &payer,
            &user,
            &device,
            1,
            &Pubkey::new_unique(),
            UserUpdateArgs::default(),
        );
        // 5 fixed + 1 dz_prefix + payer + system + permission = 9 (no tenant accounts).
        assert_eq!(ix.accounts.len(), 9);
    }

    #[test]
    fn test_delete_user_picks_variant_per_kind() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user = Pubkey::new_unique();
        let accesspass = Pubkey::new_unique();
        let device = Pubkey::new_unique();
        let owner = Pubkey::new_unique();

        let cases = [
            (AccessPassKind::Prepaid, 130u8),
            (AccessPassKind::SolanaValidator, 131),
            (AccessPassKind::SolanaRPC, 132),
            (AccessPassKind::Others, 133),
            (AccessPassKind::EdgeSeat, 134),
        ];

        for (kind, want) in cases {
            let ix = delete_user(
                &pid,
                &payer,
                &user,
                &accesspass,
                &device,
                1,
                None,
                &owner,
                kind,
                UserDeleteArgs {
                    dz_prefix_count: 1,
                    multicast_publisher_count: 1,
                },
            );
            assert_eq!(ix.data[0], want, "{kind}");
        }
    }

    #[test]
    fn test_delete_user() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user = Pubkey::new_unique();
        let accesspass = Pubkey::new_unique();
        let device = Pubkey::new_unique();
        let owner = Pubkey::new_unique();

        let ix = delete_user(
            &pid,
            &payer,
            &user,
            &accesspass,
            &device,
            1,
            None,
            &owner,
            AccessPassKind::Prepaid,
            UserDeleteArgs::default(),
        );
        assert_eq!(ix.data[0], 130);
        // The builder always emits the mpb account, so it MUST pin
        // multicast_publisher_count > 0 to keep the declared count and the
        // account list in lockstep (else the processor skips the mpb slot and
        // misreads every following account).
        match DoubleZeroInstruction::unpack(&ix.data).unwrap() {
            DoubleZeroInstruction::DeletePrepaidUser(a) => {
                assert_eq!(a.multicast_publisher_count, 1)
            }
            other => panic!("unexpected variant: {other:?}"),
        }
        let (globalstate, _) = get_globalstate_pda(&pid);
        let (utb, _, _) = get_resource_extension_pda(&pid, ResourceType::UserTunnelBlock);
        let (mpb, _, _) = get_resource_extension_pda(&pid, ResourceType::MulticastPublisherBlock);
        let (dti, _, _) = get_resource_extension_pda(&pid, ResourceType::TunnelIds(device, 0));
        let (dz0, _, _) = get_resource_extension_pda(&pid, ResourceType::DzPrefixBlock(device, 0));
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(user, false),
                AccountMeta::new(accesspass, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(device, false),
                AccountMeta::new(utb, false),
                AccountMeta::new(mpb, false),
                AccountMeta::new(dti, false),
                AccountMeta::new(dz0, false),
                AccountMeta::new(owner, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_delete_user_with_non_default_tenant() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user = Pubkey::new_unique();
        let accesspass = Pubkey::new_unique();
        let device = Pubkey::new_unique();
        let tenant = Pubkey::new_unique();
        let owner = Pubkey::new_unique();

        // Non-default tenant -> a writable tenant account is inserted between the
        // dz_prefix accounts and owner.
        let ix = delete_user(
            &pid,
            &payer,
            &user,
            &accesspass,
            &device,
            1,
            Some(tenant),
            &owner,
            AccessPassKind::Prepaid,
            UserDeleteArgs::default(),
        );
        assert_eq!(ix.data[0], 130);
        let (globalstate, _) = get_globalstate_pda(&pid);
        let (utb, _, _) = get_resource_extension_pda(&pid, ResourceType::UserTunnelBlock);
        let (mpb, _, _) = get_resource_extension_pda(&pid, ResourceType::MulticastPublisherBlock);
        let (dti, _, _) = get_resource_extension_pda(&pid, ResourceType::TunnelIds(device, 0));
        let (dz0, _, _) = get_resource_extension_pda(&pid, ResourceType::DzPrefixBlock(device, 0));
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(user, false),
                AccountMeta::new(accesspass, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(device, false),
                AccountMeta::new(utb, false),
                AccountMeta::new(mpb, false),
                AccountMeta::new(dti, false),
                AccountMeta::new(dz0, false),
                AccountMeta::new(tenant, false),
                AccountMeta::new(owner, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );

        // A default tenant is never appended (owner directly follows dz_prefix).
        let ix2 = delete_user(
            &pid,
            &payer,
            &user,
            &accesspass,
            &device,
            1,
            Some(Pubkey::default()),
            &owner,
            AccessPassKind::Prepaid,
            UserDeleteArgs::default(),
        );
        assert_eq!(ix2.accounts.len(), 12);
        assert_eq!(ix2.accounts[ix2.accounts.len() - 4].pubkey, owner);
    }

    #[test]
    fn test_request_ban_user() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user = Pubkey::new_unique();
        let device = Pubkey::new_unique();

        let ix = request_ban_user(
            &pid,
            &payer,
            &user,
            &device,
            1,
            UserRequestBanArgs::default(),
        );
        assert_eq!(ix.data[0], 44);
        // The builder always emits the mpb account, so it MUST pin
        // multicast_publisher_count > 0 to keep the declared count and the
        // account list in lockstep (else the processor skips the mpb slot and
        // misreads every following account).
        match DoubleZeroInstruction::unpack(&ix.data).unwrap() {
            DoubleZeroInstruction::RequestBanUser(a) => assert_eq!(a.multicast_publisher_count, 1),
            other => panic!("unexpected variant: {other:?}"),
        }
        let (globalstate, _) = get_globalstate_pda(&pid);
        let (utb, _, _) = get_resource_extension_pda(&pid, ResourceType::UserTunnelBlock);
        let (mpb, _, _) = get_resource_extension_pda(&pid, ResourceType::MulticastPublisherBlock);
        let (dti, _, _) = get_resource_extension_pda(&pid, ResourceType::TunnelIds(device, 0));
        let (dz0, _, _) = get_resource_extension_pda(&pid, ResourceType::DzPrefixBlock(device, 0));
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(user, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(utb, false),
                AccountMeta::new(mpb, false),
                AccountMeta::new(dti, false),
                AccountMeta::new(dz0, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_check_user_access_pass() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user = Pubkey::new_unique();
        let accesspass = Pubkey::new_unique();

        let ix = check_user_access_pass(
            &pid,
            &payer,
            &user,
            &accesspass,
            CheckUserAccessPassArgs::default(),
        );
        assert_eq!(ix.data[0], 71);
        let (globalstate, _) = get_globalstate_pda(&pid);
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(user, false),
                AccountMeta::new(accesspass, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_set_user_bgp_status_no_permission() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user = Pubkey::new_unique();
        let device = Pubkey::new_unique();

        let args = SetUserBGPStatusArgs {
            bgp_status: BGPStatus::Up,
            bgp_rtt_ns: 12_345,
        };
        let ix = set_user_bgp_status(&pid, &payer, &user, &device, args);
        assert_eq!(ix.data[0], 106);
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(user, false),
                AccountMeta::new_readonly(device, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
            ]
        );
    }
}
