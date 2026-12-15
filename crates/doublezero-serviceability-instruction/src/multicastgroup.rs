//! Multicast-group-domain instruction builders (incl. pub/sub allowlists).
//!
//! All route through `authorize()` -> [`common::build_with_permission`].

use crate::common;
use doublezero_serviceability::{
    instructions::DoubleZeroInstruction,
    pda::{
        get_bond_mirror_pda, get_globalstate_pda, get_index_pda, get_multicastgroup_pda,
        get_resource_extension_pda,
    },
    processors::multicastgroup::{
        allowlist::{
            publisher::{
                add::AddMulticastGroupPubAllowlistArgs,
                remove::RemoveMulticastGroupPubAllowlistArgs,
            },
            subscriber::{
                add::AddMulticastGroupSubAllowlistArgs,
                remove::RemoveMulticastGroupSubAllowlistArgs,
            },
        },
        create::MulticastGroupCreateArgs,
        delete::MulticastGroupDeleteArgs,
        reactivate::MulticastGroupReactivateArgs,
        subscribe::UpdateMulticastGroupRolesArgs,
        subscribe_feed::SubscribeFeedArgs,
        suspend::MulticastGroupSuspendArgs,
        unsubscribe_feed::UnsubscribeFeedArgs,
        update::MulticastGroupUpdateArgs,
    },
    resource::ResourceType,
    seeds::SEED_MULTICAST_GROUP,
};
use solana_program::{
    instruction::{AccountMeta, Instruction},
    pubkey::{Pubkey, MAX_SEED_LEN},
};

/// `CreateMulticastGroup` (variant 46).
/// Accounts: `[mgroup, globalstate, multicast_group_block]`, plus the bond mirror and the Index
/// account for `args.code` when `args.bond_ref` is set. On the admin path the Index account comes
/// after the Permission account, where a program from before admin groups claimed their codes
/// ignores it.
///
/// `account_index` is the new group's index (`globalstate.account_index + 1`). A non-zero
/// `bond_ref` asks the payer's own bond to admit the create in place of `MULTICAST_ADMIN`, and
/// the processor then requires `args.owner` to be the payer.
pub fn create_multicast_group(
    program_id: &Pubkey,
    payer: &Pubkey,
    account_index: u128,
    mut args: MulticastGroupCreateArgs,
) -> Instruction {
    let (mgroup, _) = get_multicastgroup_pda(program_id, account_index);
    let (globalstate, _) = get_globalstate_pda(program_id);
    let (multicast_group_block, _, _) =
        get_resource_extension_pda(program_id, ResourceType::MulticastGroupBlock);
    // The processor rejects `use_onchain_allocation == false` as its first
    // statement (multicastgroup/create.rs), and `false` is the struct default —
    // a caller-supplied value here can only ever fail. This builder always emits
    // the `multicast_group_block` account, so it forces the flag (as the SDK does).
    args.use_onchain_allocation = true;
    // Derived from the args, as `create_feed` does, so a caller cannot pass the wrong accounts.
    // Both writable: the processor counts the group against the bond and claims its code.
    let bonded = args.bond_ref != Pubkey::default();
    let code_index = code_index_account(program_id, &args.code);
    let bonded_accounts = if bonded {
        vec![
            Some(AccountMeta::new(
                get_bond_mirror_pda(program_id, &args.bond_ref).0,
                false,
            )),
            code_index.clone(),
        ]
        .into_iter()
        .flatten()
        .collect()
    } else {
        Vec::new()
    };
    let mut ix = common::build_with_permission_after_system(
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(args),
        vec![
            AccountMeta::new(mgroup, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(multicast_group_block, false),
        ],
        bonded_accounts,
        payer,
    );
    if !bonded {
        ix.accounts.extend(code_index);
    }
    ix
}

// Writable: the program creates or closes the Index account that claims a group code. A code
// longer than a seed has no Index account, and the program refuses it with `CodeTooLong`.
fn code_index_account(program_id: &Pubkey, code: &str) -> Option<AccountMeta> {
    (code.len() <= MAX_SEED_LEN).then(|| {
        AccountMeta::new(
            get_index_pda(program_id, SEED_MULTICAST_GROUP, code).0,
            false,
        )
    })
}

/// `UpdateMulticastGroup` (variant 49).
/// Accounts: `[mgroup, globalstate]`, plus `multicast_group_block` when
/// `args.multicast_ip.is_some()` (a multicast-IP reallocation).
///
/// `args.use_onchain_allocation` is DERIVED from `args.multicast_ip.is_some()`;
/// any caller-supplied value is ignored (the flag must stay in lockstep with
/// whether the block account is emitted).
///
/// When `args.code` is set, the Index accounts of `read_code` and of the new code come after the
/// Permission account, or one account when the two codes differ only in ASCII case. `read_code`
/// is the group's code as the caller read it, sent as `args.expected_code`, and is not used
/// otherwise. The program gives back the read code and claims the new one.
pub fn update_multicast_group(
    program_id: &Pubkey,
    payer: &Pubkey,
    mgroup: &Pubkey,
    read_code: &str,
    mut args: MulticastGroupUpdateArgs,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    let mut accounts = vec![
        AccountMeta::new(*mgroup, false),
        AccountMeta::new(globalstate, false),
    ];
    let updating_multicast_ip = args.multicast_ip.is_some();
    if updating_multicast_ip {
        let (multicast_group_block, _, _) =
            get_resource_extension_pda(program_id, ResourceType::MulticastGroupBlock);
        accounts.push(AccountMeta::new(multicast_group_block, false));
    }
    // Derived, not caller-supplied: keep the flag in lockstep with block-account
    // emission. A stray `true` with no block emitted would make the processor
    // consume the trailing payer as the resource-extension account.
    args.use_onchain_allocation = updating_multicast_ip;
    let code_indexes = match &args.code {
        Some(code) if code.eq_ignore_ascii_case(read_code) => {
            vec![code_index_account(program_id, code)]
        }
        Some(code) => vec![
            code_index_account(program_id, read_code),
            code_index_account(program_id, code),
        ],
        None => Vec::new(),
    };
    if args.code.is_some() {
        args.expected_code = Some(read_code.to_string());
    }
    let mut ix = common::build_with_permission(
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroup(args),
        accounts,
        payer,
    );
    ix.accounts.extend(code_indexes.into_iter().flatten());
    ix
}

/// `UpdateMulticastGroup` (variant 49) signed by the builder of a group created on its bond: a
/// change of the group's code, and nothing else. `bond_ref` is the bond the group records.
/// Accounts: `[mgroup, globalstate]`, then the Index accounts of `read_code` and `code` and the
/// bond's mirror after the Permission account. The program finds them by address, and it
/// refuses a builder's rename without the Index accounts.
pub fn rename_multicast_group_as_builder(
    program_id: &Pubkey,
    builder: &Pubkey,
    mgroup: &Pubkey,
    bond_ref: &Pubkey,
    read_code: &str,
    code: &str,
) -> Instruction {
    let mut ix = update_multicast_group(
        program_id,
        builder,
        mgroup,
        read_code,
        MulticastGroupUpdateArgs {
            code: Some(code.to_string()),
            ..Default::default()
        },
    );
    ix.accounts.push(AccountMeta::new_readonly(
        get_bond_mirror_pda(program_id, bond_ref).0,
        false,
    ));
    ix
}

/// `SuspendMulticastGroup` (variant 50). Accounts: `[mgroup, globalstate]`.
pub fn suspend_multicast_group(
    program_id: &Pubkey,
    payer: &Pubkey,
    mgroup: &Pubkey,
    args: MulticastGroupSuspendArgs,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::SuspendMulticastGroup(args),
        vec![
            AccountMeta::new(*mgroup, false),
            AccountMeta::new(globalstate, false),
        ],
        payer,
    )
}

/// `ReactivateMulticastGroup` (variant 51). Accounts: `[mgroup, globalstate]`.
pub fn reactivate_multicast_group(
    program_id: &Pubkey,
    payer: &Pubkey,
    mgroup: &Pubkey,
    args: MulticastGroupReactivateArgs,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::ReactivateMulticastGroup(args),
        vec![
            AccountMeta::new(*mgroup, false),
            AccountMeta::new(globalstate, false),
        ],
        payer,
    )
}

/// `DeleteMulticastGroup` (variant 52).
/// Accounts: `[mgroup, globalstate, multicast_group_block, owner]`, then the Index account of
/// `code` after the Permission account. `code` is the group's code, which the program gives back.
pub fn delete_multicast_group(
    program_id: &Pubkey,
    payer: &Pubkey,
    mgroup: &Pubkey,
    owner: &Pubkey,
    code: &str,
    mut args: MulticastGroupDeleteArgs,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    let (multicast_group_block, _, _) =
        get_resource_extension_pda(program_id, ResourceType::MulticastGroupBlock);
    // The processor rejects `use_onchain_deallocation == false` as its first
    // statement (multicastgroup/delete.rs), and `false` is the struct default —
    // a caller-supplied value here can only ever fail. This builder always emits
    // the `multicast_group_block` account, so it forces the flag (as the SDK does).
    args.use_onchain_deallocation = true;
    let mut ix = common::build_with_permission(
        program_id,
        DoubleZeroInstruction::DeleteMulticastGroup(args),
        vec![
            AccountMeta::new(*mgroup, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(multicast_group_block, false),
            AccountMeta::new(*owner, false),
        ],
        payer,
    );
    ix.accounts.extend(code_index_account(program_id, code));
    ix
}

/// `UpdateMulticastGroupRoles` (variant 58) — publisher/subscriber role change,
/// applied atomically to `group` plus every group in `extra_groups`.
/// Accounts: `[group, accesspass, user, globalstate, multicast_publisher_block,
/// extra_groups...]`.
///
/// `args.extra_group_count` is DERIVED from `extra_groups.len()`; any
/// caller-supplied value is ignored (the count must stay in lockstep with the
/// emitted group metas, or the processor would misparse the trailing region).
pub fn update_multicast_group_roles(
    program_id: &Pubkey,
    payer: &Pubkey,
    group: &Pubkey,
    accesspass: &Pubkey,
    user: &Pubkey,
    extra_groups: &[Pubkey],
    args: UpdateMulticastGroupRolesArgs,
) -> Instruction {
    update_multicast_group_roles_with_kept_groups(
        program_id,
        payer,
        group,
        accesspass,
        user,
        extra_groups,
        &[],
        args,
    )
}

/// The same instruction, with the groups the user stays in that the call does not change. The
/// program reads them to decide whether the user still needs its pass-wide seat.
#[allow(clippy::too_many_arguments)]
pub fn update_multicast_group_roles_with_kept_groups(
    program_id: &Pubkey,
    payer: &Pubkey,
    group: &Pubkey,
    accesspass: &Pubkey,
    user: &Pubkey,
    extra_groups: &[Pubkey],
    kept_groups: &[Pubkey],
    mut args: UpdateMulticastGroupRolesArgs,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    let (multicast_publisher_block, _, _) =
        get_resource_extension_pda(program_id, ResourceType::MulticastPublisherBlock);
    // The processor rejects `use_onchain_allocation == false` as its first
    // statement (multicastgroup/subscribe.rs), and `false` is the struct default —
    // a caller-supplied value here can only ever fail. This builder always emits
    // the `multicast_publisher_block` account, so it forces the flag (as the SDK does).
    args.use_onchain_allocation = true;
    args.extra_group_count = u8::try_from(extra_groups.len())
        .expect("extra_groups cannot exceed the transaction account limit");
    let mut accounts = vec![
        AccountMeta::new(*group, false),
        AccountMeta::new(*accesspass, false),
        AccountMeta::new(*user, false),
        AccountMeta::new(globalstate, false),
        AccountMeta::new(multicast_publisher_block, false),
    ];
    accounts.extend(extra_groups.iter().map(|g| AccountMeta::new(*g, false)));
    accounts.extend(
        kept_groups
            .iter()
            .map(|g| AccountMeta::new_readonly(*g, false)),
    );
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::UpdateMulticastGroupRoles(args),
        accounts,
        payer,
    )
}

/// `SubscribeFeed` (variant 117) — join whole feeds on an EdgeSeat access pass.
///
/// Accounts: `[accesspass, user, globalstate, device, feeds.., groups..]`.
///
/// `groups` must be exactly the groups this call adds; the processor derives that set from the feeds
/// and rejects a mismatch, so a stale client cannot half-apply a change. `feed_count` is derived from
/// `feeds.len()` rather than trusted from the caller.
pub fn subscribe_feed(
    program_id: &Pubkey,
    payer: &Pubkey,
    accesspass: &Pubkey,
    user: &Pubkey,
    device: &Pubkey,
    feeds: &[Pubkey],
    groups: &[Pubkey],
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    let mut accounts = vec![
        AccountMeta::new(*accesspass, false),
        AccountMeta::new(*user, false),
        AccountMeta::new(globalstate, false),
        AccountMeta::new_readonly(*device, false),
    ];
    accounts.extend(
        feeds
            .iter()
            .map(|feed| AccountMeta::new_readonly(*feed, false)),
    );
    accounts.extend(groups.iter().map(|group| AccountMeta::new(*group, false)));

    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::SubscribeFeed(SubscribeFeedArgs {
            feed_count: feeds.len() as u8,
        }),
        accounts,
        payer,
    )
}

/// `UnsubscribeFeed` (variant 118) — leave whole feeds on an EdgeSeat access pass.
///
/// Accounts: `[accesspass, user, globalstate, device, targets.., retained.., groups..]`.
///
/// `retained` must be every feed the user keeps: two feeds on one pass can carry the same group, and
/// without the retained group sets the processor would drop a group another held feed still covers and
/// strand that feed's seat. Together `targets` and `retained` must cover every held feed still
/// provisioned on the pass; a held feed the pass dropped is pruned by the processor instead.
#[allow(clippy::too_many_arguments)]
pub fn unsubscribe_feed(
    program_id: &Pubkey,
    payer: &Pubkey,
    accesspass: &Pubkey,
    user: &Pubkey,
    device: &Pubkey,
    targets: &[Pubkey],
    retained: &[Pubkey],
    groups: &[Pubkey],
) -> Instruction {
    unsubscribe_feed_with_kept_groups(
        program_id,
        payer,
        accesspass,
        user,
        device,
        targets,
        retained,
        groups,
        &[],
    )
}

/// `UnsubscribeFeed` (variant 118) for a leave that ends the user's last feed.
///
/// Accounts: `[accesspass, user, globalstate, device, targets.., retained.., groups.., kept_groups..]`.
///
/// `kept_groups` is every multicast group the user still holds as a publisher or subscriber once
/// the departing feeds' groups are gone, read-only. The processor reads them only when the user
/// leaves its last feed: if every kept group is private, it releases the user's pass seat. Passing
/// none in that case keeps the seat whenever the user still holds a group. Pass none when the
/// user keeps a feed: the processor rejects kept groups then. Otherwise this is
/// [`unsubscribe_feed`].
///
/// `groups` must be exactly the groups this leave drops. The processor works out that list
/// itself and reads every account after it as a kept group, so an extra departing group becomes a
/// kept group and the call fails with `InvalidArgument`.
///
/// A last-feed leave of one feed fits one transaction with at most 23 departing and kept groups
/// together: with a feed's 20 groups departing, 3 kept groups fit.
#[allow(clippy::too_many_arguments)]
pub fn unsubscribe_feed_with_kept_groups(
    program_id: &Pubkey,
    payer: &Pubkey,
    accesspass: &Pubkey,
    user: &Pubkey,
    device: &Pubkey,
    targets: &[Pubkey],
    retained: &[Pubkey],
    groups: &[Pubkey],
    kept_groups: &[Pubkey],
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    let mut accounts = vec![
        AccountMeta::new(*accesspass, false),
        AccountMeta::new(*user, false),
        AccountMeta::new(globalstate, false),
        AccountMeta::new_readonly(*device, false),
    ];
    accounts.extend(
        targets
            .iter()
            .chain(retained)
            .map(|feed| AccountMeta::new_readonly(*feed, false)),
    );
    accounts.extend(groups.iter().map(|group| AccountMeta::new(*group, false)));
    accounts.extend(
        kept_groups
            .iter()
            .map(|group| AccountMeta::new_readonly(*group, false)),
    );

    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::UnsubscribeFeed(UnsubscribeFeedArgs {
            feed_count: targets.len() as u8,
            retained_feed_count: retained.len() as u8,
        }),
        accounts,
        payer,
    )
}

/// `AddMulticastGroupPubAllowlist` (variant 54).
/// Accounts: `[mgroup, accesspass, globalstate, user_payer]`.
pub fn add_multicast_group_pub_allowlist(
    program_id: &Pubkey,
    payer: &Pubkey,
    mgroup: &Pubkey,
    accesspass: &Pubkey,
    args: AddMulticastGroupPubAllowlistArgs,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    // Single source of truth: the processor derives both the accesspass PDA and
    // the funded key from `args.user_payer`, so the account meta MUST come from
    // the same field — never a separate parameter that could diverge.
    let user_payer = args.user_payer;
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::AddMulticastGroupPubAllowlist(args),
        vec![
            AccountMeta::new(*mgroup, false),
            AccountMeta::new(*accesspass, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(user_payer, false),
        ],
        payer,
    )
}

/// `RemoveMulticastGroupPubAllowlist` (variant 55).
/// Accounts: `[mgroup, accesspass, globalstate]`.
pub fn remove_multicast_group_pub_allowlist(
    program_id: &Pubkey,
    payer: &Pubkey,
    mgroup: &Pubkey,
    accesspass: &Pubkey,
    args: RemoveMulticastGroupPubAllowlistArgs,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::RemoveMulticastGroupPubAllowlist(args),
        vec![
            AccountMeta::new(*mgroup, false),
            AccountMeta::new(*accesspass, false),
            AccountMeta::new(globalstate, false),
        ],
        payer,
    )
}

/// `AddMulticastGroupSubAllowlist` (variant 56).
/// Accounts: `[mgroup, accesspass, globalstate, user_payer]`.
pub fn add_multicast_group_sub_allowlist(
    program_id: &Pubkey,
    payer: &Pubkey,
    mgroup: &Pubkey,
    accesspass: &Pubkey,
    args: AddMulticastGroupSubAllowlistArgs,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    // Single source of truth: the processor derives both the accesspass PDA and
    // the funded key from `args.user_payer`, so the account meta MUST come from
    // the same field — never a separate parameter that could diverge.
    let user_payer = args.user_payer;
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::AddMulticastGroupSubAllowlist(args),
        vec![
            AccountMeta::new(*mgroup, false),
            AccountMeta::new(*accesspass, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(user_payer, false),
        ],
        payer,
    )
}

/// `RemoveMulticastGroupSubAllowlist` (variant 57).
/// Accounts: `[mgroup, accesspass, globalstate]`.
pub fn remove_multicast_group_sub_allowlist(
    program_id: &Pubkey,
    payer: &Pubkey,
    mgroup: &Pubkey,
    accesspass: &Pubkey,
    args: RemoveMulticastGroupSubAllowlistArgs,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::RemoveMulticastGroupSubAllowlist(args),
        vec![
            AccountMeta::new(*mgroup, false),
            AccountMeta::new(*accesspass, false),
            AccountMeta::new(globalstate, false),
        ],
        payer,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use solana_system_interface::program as system_program;
    use std::net::Ipv4Addr;

    /// The one feed transaction that cannot be split: a single-target leave must name every held
    /// feed, so its worst case is `MAX_USER_FEEDS - 1` retained plus `MAX_FEED_GROUPS` departing
    /// groups. Pin that it fits a 1232-byte legacy transaction behind the compute-budget prelude
    /// `send_transaction` prepends.
    ///
    /// It fits only without the payer's Permission PDA (1211 bytes; 1244 with it). The processor
    /// authorizes the pass's own `user_payer` before consulting `authorize()`, so the SDK drops
    /// the Permission account for that payer. A third party that must keep it (e.g. a
    /// `USER_ADMIN` delegate) sends this leave without the prelude instead (1196 bytes).
    #[test]
    fn test_worst_case_leave_fits_one_transaction() {
        use doublezero_serviceability::processors::{
            feed::create::MAX_FEED_GROUPS, multicastgroup::subscribe_feed::MAX_USER_FEEDS,
        };

        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let targets = [Pubkey::new_unique()];
        let retained: Vec<Pubkey> = (0..MAX_USER_FEEDS - 1)
            .map(|_| Pubkey::new_unique())
            .collect();
        let groups: Vec<Pubkey> = (0..MAX_FEED_GROUPS).map(|_| Pubkey::new_unique()).collect();
        let ix = unsubscribe_feed(
            &pid,
            &payer,
            &Pubkey::new_unique(),
            &Pubkey::new_unique(),
            &Pubkey::new_unique(),
            &targets,
            &retained,
            &groups,
        );
        let size = |ix: &Instruction| {
            let mut instructions = common::compute_budget_prelude().to_vec();
            instructions.push(ix.clone());
            let message = solana_sdk::message::Message::new(&instructions, Some(&payer));
            // One byte of signature count plus one 64-byte signature plus the message.
            1 + 64 + message.serialize().len()
        };
        assert!(
            size(&ix) > 1232,
            "the Permission PDA now fits; revisit the SDK drop"
        );
        let mut ix = ix;
        assert_eq!(
            ix.accounts.pop(),
            Some(common::permission_meta(&pid, &payer))
        );
        let tx_size = size(&ix);
        assert!(tx_size <= 1232, "worst-case leave is {tx_size} bytes");
    }

    #[test]
    fn test_unsubscribe_feed_with_kept_groups() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let [accesspass, user, device] = [(); 3].map(|_| Pubkey::new_unique());
        let targets = [Pubkey::new_unique()];
        let groups = [Pubkey::new_unique(), Pubkey::new_unique()];
        let kept_groups = [Pubkey::new_unique()];
        let (globalstate, _) = get_globalstate_pda(&pid);

        let ix = unsubscribe_feed_with_kept_groups(
            &pid,
            &payer,
            &accesspass,
            &user,
            &device,
            &targets,
            &[],
            &groups,
            &kept_groups,
        );

        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(accesspass, false),
                AccountMeta::new(user, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new_readonly(device, false),
                AccountMeta::new_readonly(targets[0], false),
                AccountMeta::new(groups[0], false),
                AccountMeta::new(groups[1], false),
                AccountMeta::new_readonly(kept_groups[0], false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
        assert_eq!(
            DoubleZeroInstruction::unpack(&ix.data).unwrap(),
            DoubleZeroInstruction::UnsubscribeFeed(UnsubscribeFeedArgs {
                feed_count: 1,
                retained_feed_count: 0,
            })
        );
        // With no kept groups it is the plain builder.
        assert_eq!(
            unsubscribe_feed_with_kept_groups(
                &pid,
                &payer,
                &accesspass,
                &user,
                &device,
                &targets,
                &[],
                &groups,
                &[],
            ),
            unsubscribe_feed(
                &pid,
                &payer,
                &accesspass,
                &user,
                &device,
                &targets,
                &[],
                &groups
            )
        );
    }

    #[test]
    fn test_create_multicast_group() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let ix = create_multicast_group(&pid, &payer, 1, MulticastGroupCreateArgs::default());
        assert_eq!(ix.data[0], 46);
        let (mgroup, _) = get_multicastgroup_pda(&pid, 1);
        let (globalstate, _) = get_globalstate_pda(&pid);
        let (block, _, _) = get_resource_extension_pda(&pid, ResourceType::MulticastGroupBlock);
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(mgroup, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(block, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
                // After the Permission account, where an older program ignores it.
                AccountMeta::new(get_index_pda(&pid, SEED_MULTICAST_GROUP, "").0, false),
            ]
        );
        // The builder forces the flag on even though `::default()` leaves it off.
        match DoubleZeroInstruction::unpack(&ix.data).unwrap() {
            DoubleZeroInstruction::CreateMulticastGroup(a) => assert!(a.use_onchain_allocation),
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn test_create_multicast_group_appends_the_bond_mirror_when_bonded() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let bond_ref = Pubkey::new_unique();
        let ix = create_multicast_group(
            &pid,
            &payer,
            1,
            MulticastGroupCreateArgs {
                owner: payer,
                bond_ref,
                ..Default::default()
            },
        );
        let (mirror, _) = get_bond_mirror_pda(&pid, &bond_ref);
        let (index, _) = get_index_pda(&pid, SEED_MULTICAST_GROUP, "");
        assert_eq!(
            ix.accounts[ix.accounts.len() - 3..ix.accounts.len() - 1],
            [AccountMeta::new(mirror, false), AccountMeta::new(index, false)],
            "the mirror and the code's Index account are writable: the create counts against the bond and claims the code"
        );
        assert_eq!(
            ix.accounts.last().unwrap(),
            &common::permission_meta(&pid, &payer),
            "the Permission account stays last, after the mirror"
        );
    }

    #[test]
    fn test_update_multicast_group_ip_change_adds_block() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let mgroup = Pubkey::new_unique();
        let (globalstate, _) = get_globalstate_pda(&pid);
        let (block, _, _) = get_resource_extension_pda(&pid, ResourceType::MulticastGroupBlock);

        let with_ip = update_multicast_group(
            &pid,
            &payer,
            &mgroup,
            "",
            MulticastGroupUpdateArgs {
                multicast_ip: Some(Ipv4Addr::new(239, 1, 1, 1)),
                ..Default::default()
            },
        );
        assert_eq!(with_ip.data[0], 49);
        assert_eq!(
            with_ip.accounts,
            vec![
                AccountMeta::new(mgroup, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(block, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
        match DoubleZeroInstruction::unpack(&with_ip.data).unwrap() {
            DoubleZeroInstruction::UpdateMulticastGroup(a) => assert!(a.use_onchain_allocation),
            other => panic!("unexpected: {other:?}"),
        }

        // No multicast_ip -> no block, no onchain allocation.
        let without_ip = update_multicast_group(
            &pid,
            &payer,
            &mgroup,
            "",
            MulticastGroupUpdateArgs::default(),
        );
        assert_eq!(
            without_ip.accounts,
            vec![
                AccountMeta::new(mgroup, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
        // No block emitted -> the flag MUST stay off, or the processor would
        // consume the trailing payer as the resource-extension account.
        match DoubleZeroInstruction::unpack(&without_ip.data).unwrap() {
            DoubleZeroInstruction::UpdateMulticastGroup(a) => assert!(!a.use_onchain_allocation),
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn test_update_multicast_group_code_sends_the_index_accounts() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let mgroup = Pubkey::new_unique();
        let index =
            |code: &str| AccountMeta::new(get_index_pda(&pid, SEED_MULTICAST_GROUP, code).0, false);
        let rename = |code: &str, read_code: &str| {
            update_multicast_group(
                &pid,
                &payer,
                &mgroup,
                read_code,
                MulticastGroupUpdateArgs {
                    code: Some(code.to_string()),
                    ..Default::default()
                },
            )
        };
        let permission = common::permission_meta(&pid, &payer);

        let ix = rename("beta", "alpha");
        // The builder sends the read code, so the program refuses a rename after a newer one.
        match DoubleZeroInstruction::unpack(&ix.data).unwrap() {
            DoubleZeroInstruction::UpdateMulticastGroup(a) => {
                assert_eq!(a.expected_code.as_deref(), Some("alpha"))
            }
            other => panic!("unexpected: {other:?}"),
        }
        let accounts = ix.accounts;
        assert_eq!(
            accounts[accounts.len() - 3..],
            [permission.clone(), index("alpha"), index("beta")]
        );
        // A change of case only shares one Index account.
        let accounts = rename("ALPHA", "alpha").accounts;
        assert_eq!(
            accounts[accounts.len() - 2..],
            [permission.clone(), index("alpha")]
        );
        // A code longer than a seed has no Index account, and the builder does not panic.
        let long = "a".repeat(33);
        let accounts = rename(&long, "alpha").accounts;
        assert_eq!(
            accounts[accounts.len() - 2..],
            [permission.clone(), index("alpha")]
        );
    }

    #[test]
    fn test_rename_multicast_group_as_builder() {
        let pid = Pubkey::new_unique();
        let builder = Pubkey::new_unique();
        let mgroup = Pubkey::new_unique();
        let bond_ref = Pubkey::new_unique();
        let ix =
            rename_multicast_group_as_builder(&pid, &builder, &mgroup, &bond_ref, "alpha", "beta");
        let index =
            |code: &str| AccountMeta::new(get_index_pda(&pid, SEED_MULTICAST_GROUP, code).0, false);
        assert_eq!(
            ix.accounts[ix.accounts.len() - 4..],
            [
                common::permission_meta(&pid, &builder),
                index("alpha"),
                index("beta"),
                AccountMeta::new_readonly(get_bond_mirror_pda(&pid, &bond_ref).0, false),
            ]
        );
        assert_eq!(
            DoubleZeroInstruction::unpack(&ix.data).unwrap(),
            DoubleZeroInstruction::UpdateMulticastGroup(MulticastGroupUpdateArgs {
                code: Some("beta".to_string()),
                expected_code: Some("alpha".to_string()),
                ..Default::default()
            })
        );
    }

    #[test]
    fn test_mgroup_lifecycle_verbs() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let mgroup = Pubkey::new_unique();
        let (globalstate, _) = get_globalstate_pda(&pid);
        let expected = vec![
            AccountMeta::new(mgroup, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(payer, true),
            AccountMeta::new(system_program::ID, false),
            common::permission_meta(&pid, &payer),
        ];
        for (ix, tag) in [
            (
                suspend_multicast_group(&pid, &payer, &mgroup, MulticastGroupSuspendArgs {}),
                50,
            ),
            (
                reactivate_multicast_group(&pid, &payer, &mgroup, MulticastGroupReactivateArgs {}),
                51,
            ),
        ] {
            assert_eq!(ix.data[0], tag);
            assert_eq!(ix.accounts, expected);
        }
    }

    #[test]
    fn test_delete_multicast_group() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let mgroup = Pubkey::new_unique();
        let owner = Pubkey::new_unique();
        let ix = delete_multicast_group(
            &pid,
            &payer,
            &mgroup,
            &owner,
            "mg01",
            MulticastGroupDeleteArgs::default(),
        );
        assert_eq!(ix.data[0], 52);
        let (globalstate, _) = get_globalstate_pda(&pid);
        let (block, _, _) = get_resource_extension_pda(&pid, ResourceType::MulticastGroupBlock);
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(mgroup, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(block, false),
                AccountMeta::new(owner, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
                AccountMeta::new(get_index_pda(&pid, SEED_MULTICAST_GROUP, "mg01").0, false),
            ]
        );
        // The builder forces the flag on even though `::default()` leaves it off.
        match DoubleZeroInstruction::unpack(&ix.data).unwrap() {
            DoubleZeroInstruction::DeleteMulticastGroup(a) => assert!(a.use_onchain_deallocation),
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn test_update_multicast_group_roles() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let group = Pubkey::new_unique();
        let accesspass = Pubkey::new_unique();
        let user = Pubkey::new_unique();
        let args = UpdateMulticastGroupRolesArgs {
            client_ip: Ipv4Addr::new(192, 168, 1, 1),
            publisher: true,
            subscriber: false,
            // Left off deliberately: the builder must force it on.
            use_onchain_allocation: false,
            extra_group_count: 0,
        };
        let ix = update_multicast_group_roles(&pid, &payer, &group, &accesspass, &user, &[], args);
        assert_eq!(ix.data[0], 58);
        match DoubleZeroInstruction::unpack(&ix.data).unwrap() {
            DoubleZeroInstruction::UpdateMulticastGroupRoles(a) => {
                assert!(a.use_onchain_allocation)
            }
            other => panic!("unexpected: {other:?}"),
        }
        let (globalstate, _) = get_globalstate_pda(&pid);
        let (mpb, _, _) = get_resource_extension_pda(&pid, ResourceType::MulticastPublisherBlock);
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(group, false),
                AccountMeta::new(accesspass, false),
                AccountMeta::new(user, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(mpb, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    /// Extra groups are appended after the five fixed accounts, writable, and
    /// `extra_group_count` is derived from the slice length (a caller-set value is
    /// overwritten).
    #[test]
    fn test_update_multicast_group_roles_extra_groups() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let group = Pubkey::new_unique();
        let accesspass = Pubkey::new_unique();
        let user = Pubkey::new_unique();
        let extra1 = Pubkey::new_unique();
        let extra2 = Pubkey::new_unique();
        let args = UpdateMulticastGroupRolesArgs {
            client_ip: Ipv4Addr::new(192, 168, 1, 1),
            publisher: false,
            subscriber: true,
            use_onchain_allocation: false,
            // Wrong on purpose: the builder must derive it from the slice.
            extra_group_count: 7,
        };
        let ix = update_multicast_group_roles(
            &pid,
            &payer,
            &group,
            &accesspass,
            &user,
            &[extra1, extra2],
            args,
        );
        match DoubleZeroInstruction::unpack(&ix.data).unwrap() {
            DoubleZeroInstruction::UpdateMulticastGroupRoles(a) => {
                assert_eq!(a.extra_group_count, 2);
            }
            other => panic!("unexpected: {other:?}"),
        }
        let (globalstate, _) = get_globalstate_pda(&pid);
        let (mpb, _, _) = get_resource_extension_pda(&pid, ResourceType::MulticastPublisherBlock);
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(group, false),
                AccountMeta::new(accesspass, false),
                AccountMeta::new(user, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(mpb, false),
                AccountMeta::new(extra1, false),
                AccountMeta::new(extra2, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_allowlist_add_and_remove() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let mgroup = Pubkey::new_unique();
        let accesspass = Pubkey::new_unique();
        let user_payer = Pubkey::new_unique();
        let (globalstate, _) = get_globalstate_pda(&pid);
        let client_ip = Ipv4Addr::new(192, 168, 1, 1);

        let add_expected = vec![
            AccountMeta::new(mgroup, false),
            AccountMeta::new(accesspass, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(user_payer, false),
            AccountMeta::new(payer, true),
            AccountMeta::new(system_program::ID, false),
            common::permission_meta(&pid, &payer),
        ];
        let remove_expected = vec![
            AccountMeta::new(mgroup, false),
            AccountMeta::new(accesspass, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(payer, true),
            AccountMeta::new(system_program::ID, false),
            common::permission_meta(&pid, &payer),
        ];

        let add_pub = add_multicast_group_pub_allowlist(
            &pid,
            &payer,
            &mgroup,
            &accesspass,
            AddMulticastGroupPubAllowlistArgs {
                client_ip,
                user_payer,
            },
        );
        assert_eq!(add_pub.data[0], 54);
        assert_eq!(add_pub.accounts, add_expected);

        let remove_pub = remove_multicast_group_pub_allowlist(
            &pid,
            &payer,
            &mgroup,
            &accesspass,
            RemoveMulticastGroupPubAllowlistArgs {
                client_ip,
                user_payer,
            },
        );
        assert_eq!(remove_pub.data[0], 55);
        assert_eq!(remove_pub.accounts, remove_expected);

        let add_sub = add_multicast_group_sub_allowlist(
            &pid,
            &payer,
            &mgroup,
            &accesspass,
            AddMulticastGroupSubAllowlistArgs {
                client_ip,
                user_payer,
            },
        );
        assert_eq!(add_sub.data[0], 56);
        assert_eq!(add_sub.accounts, add_expected);

        let remove_sub = remove_multicast_group_sub_allowlist(
            &pid,
            &payer,
            &mgroup,
            &accesspass,
            RemoveMulticastGroupSubAllowlistArgs {
                client_ip,
                user_payer,
            },
        );
        assert_eq!(remove_sub.data[0], 57);
        assert_eq!(remove_sub.accounts, remove_expected);
    }
    #[test]
    fn test_last_feed_leave_fits_23_departing_and_kept_groups() {
        use doublezero_serviceability::processors::feed::create::MAX_FEED_GROUPS;

        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let size = |kept: usize| {
            let groups: Vec<Pubkey> = (0..MAX_FEED_GROUPS).map(|_| Pubkey::new_unique()).collect();
            let kept_groups: Vec<Pubkey> = (0..kept).map(|_| Pubkey::new_unique()).collect();
            let ix = unsubscribe_feed_with_kept_groups(
                &pid,
                &payer,
                &Pubkey::new_unique(),
                &Pubkey::new_unique(),
                &Pubkey::new_unique(),
                &[Pubkey::new_unique()],
                &[],
                &groups,
                &kept_groups,
            );
            assert_eq!(
                ix.accounts.last(),
                Some(&common::permission_meta(&pid, &payer))
            );
            let mut instructions = common::compute_budget_prelude().to_vec();
            instructions.push(ix);
            let message = solana_sdk::message::Message::new(&instructions, Some(&payer));
            // One byte of signature count plus one 64-byte signature plus the message.
            1 + 64 + message.serialize().len()
        };
        assert!(size(23 - MAX_FEED_GROUPS) <= 1232);
        assert!(size(24 - MAX_FEED_GROUPS) > 1232);
    }
}
