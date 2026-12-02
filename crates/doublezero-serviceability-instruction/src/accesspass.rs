//! Access-pass-domain instruction builders.
//!
//! All route through `authorize()` -> [`common::build_with_permission`]. The
//! access-pass PDA is derived from `(client_ip, user_payer)`.

use crate::common;
use doublezero_serviceability::{
    instructions::DoubleZeroInstruction,
    pda::{get_accesspass_pda, get_globalstate_pda},
    processors::accesspass::{
        add_feed::AddAccessPassFeedArgs, check_status::CheckStatusAccessPassArgs,
        close::CloseAccessPassArgs, remove_feed::RemoveAccessPassFeedArgs, set::SetAccessPassArgs,
        set_counts::SetAccessPassCountsArgs, set_feed_caps::SetAccessPassFeedCapsArgs,
        set_feeds::SetAccessPassFeedsArgs, set_flags::SetAccessPassFlagsArgs,
    },
    state::accesspass::AccessPassKind,
};
use solana_program::{
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
};
use std::net::Ipv4Addr;

/// `SetAccessPass` (variant 67).
/// Accounts: `[accesspass, globalstate(readonly), user_payer]`, plus
/// `[current_tenant, new_tenant]` when either is non-default.
///
/// The access-pass PDA is derived from `args.client_ip` and `user_payer`.
/// `current_tenant` is the tenant currently on the pass (onchain-read).
pub fn set_access_pass(
    program_id: &Pubkey,
    payer: &Pubkey,
    user_payer: &Pubkey,
    current_tenant: &Pubkey,
    new_tenant: &Pubkey,
    args: SetAccessPassArgs,
) -> Instruction {
    let (accesspass, _) = get_accesspass_pda(program_id, &args.client_ip, user_payer);
    let (globalstate, _) = get_globalstate_pda(program_id);
    let mut accounts = vec![
        AccountMeta::new(accesspass, false),
        AccountMeta::new_readonly(globalstate, false),
        AccountMeta::new(*user_payer, false),
    ];
    if *current_tenant != Pubkey::default() || *new_tenant != Pubkey::default() {
        accounts.push(AccountMeta::new(*current_tenant, false));
        accounts.push(AccountMeta::new(*new_tenant, false));
    }
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::SetAccessPass(args),
        accounts,
        payer,
    )
}

/// `Close<Kind>AccessPass` (variants 125-129), chosen by `kind`. The program refuses the call
/// when the stored pass is a different kind, so `kind` must be what the caller intends to
/// close, not a value read back from the pass. Accounts: `[accesspass, globalstate]`.
pub fn close_access_pass(
    program_id: &Pubkey,
    payer: &Pubkey,
    accesspass: &Pubkey,
    kind: AccessPassKind,
    args: CloseAccessPassArgs,
) -> Instruction {
    let instruction = match kind {
        AccessPassKind::Prepaid => DoubleZeroInstruction::ClosePrepaidAccessPass(args),
        AccessPassKind::SolanaValidator => {
            DoubleZeroInstruction::CloseSolanaValidatorAccessPass(args)
        }
        AccessPassKind::SolanaRPC => DoubleZeroInstruction::CloseSolanaRPCAccessPass(args),
        AccessPassKind::Others => DoubleZeroInstruction::CloseOthersAccessPass(args),
        AccessPassKind::EdgeSeat => DoubleZeroInstruction::CloseEdgeSeatAccessPass(args),
    };
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission(
        program_id,
        instruction,
        vec![
            AccountMeta::new(*accesspass, false),
            AccountMeta::new(globalstate, false),
        ],
        payer,
    )
}

/// `CheckStatusAccessPass` (variant 70).
/// Accounts: `[accesspass, globalstate(readonly)]`.
///
/// The access-pass PDA is derived from `(client_ip, user_payer)`; the args carry
/// no fields, so both are explicit parameters.
pub fn check_status_access_pass(
    program_id: &Pubkey,
    payer: &Pubkey,
    client_ip: Ipv4Addr,
    user_payer: &Pubkey,
    args: CheckStatusAccessPassArgs,
) -> Instruction {
    let (accesspass, _) = get_accesspass_pda(program_id, &client_ip, user_payer);
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::CheckStatusAccessPass(args),
        vec![
            AccountMeta::new(accesspass, false),
            AccountMeta::new_readonly(globalstate, false),
        ],
        payer,
    )
}

/// `SetAccessPassFeeds` (variant 115).
/// Accounts: `[accesspass, globalstate(readonly), feed[i]...(readonly)]`.
///
/// The access-pass PDA is derived from `args.client_ip` and `args.user_payer`.
/// `feed_keys` are the feed accounts, in the same order as `args.feeds`.
pub fn set_access_pass_feeds(
    program_id: &Pubkey,
    payer: &Pubkey,
    feed_keys: &[Pubkey],
    args: SetAccessPassFeedsArgs,
) -> Instruction {
    // The processor pairs each `args.feeds` entry with a feed account by position
    // (`value.feeds.iter().zip(feed_accounts)`), so the two must be equal length.
    // A mismatch shifts the trailing `[payer, system]` and corrupts the layout.
    // This panics in debug builds to catch the caller bug cheaply; a release build
    // relies on the on-chain asserts (the displaced payer trips `is_signer`, or the
    // feed-owner check fails), so a mismatch fails closed rather than landing
    // corrupt state. Matches the count/args debug_asserts in `user.rs`/`device.rs`.
    debug_assert_eq!(
        feed_keys.len(),
        args.feeds.len(),
        "feed_keys must be paired 1:1 with args.feeds"
    );
    let (accesspass, _) = get_accesspass_pda(program_id, &args.client_ip, &args.user_payer);
    let (globalstate, _) = get_globalstate_pda(program_id);
    let mut accounts = vec![
        AccountMeta::new(accesspass, false),
        AccountMeta::new_readonly(globalstate, false),
    ];
    for feed in feed_keys {
        accounts.push(AccountMeta::new_readonly(*feed, false));
    }
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::SetAccessPassFeeds(args),
        accounts,
        payer,
    )
}

/// `SetAccessPassFlags` (variant 116).
/// Accounts: `[accesspass, globalstate(readonly)]`.
///
/// The access-pass PDA is derived from `(client_ip, user_payer)`; the args carry
/// only the tri-state flag fields, so both are explicit parameters.
pub fn set_access_pass_flags(
    program_id: &Pubkey,
    payer: &Pubkey,
    client_ip: Ipv4Addr,
    user_payer: &Pubkey,
    args: SetAccessPassFlagsArgs,
) -> Instruction {
    // The processor rejects a call that names no flag (`InvalidArgument`); catch
    // that caller bug in debug builds rather than paying for a doomed transaction.
    debug_assert!(
        args.allow_multiple_ip.is_some() || args.dzf_locked.is_some(),
        "SetAccessPassFlags requires at least one flag to update"
    );
    let (accesspass, _) = get_accesspass_pda(program_id, &client_ip, user_payer);
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::SetAccessPassFlags(args),
        vec![
            AccountMeta::new(accesspass, false),
            AccountMeta::new_readonly(globalstate, false),
        ],
        payer,
    )
}

/// `SetAccessPassCounts` (variant 135).
/// Accounts: `[accesspass, globalstate(readonly)]`.
///
/// The pass is named by its address, the way an admin finds it in a list of all passes.
pub fn set_access_pass_counts(
    program_id: &Pubkey,
    payer: &Pubkey,
    accesspass: &Pubkey,
    args: SetAccessPassCountsArgs,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::SetAccessPassCounts(args),
        vec![
            AccountMeta::new(*accesspass, false),
            AccountMeta::new_readonly(globalstate, false),
        ],
        payer,
    )
}

/// `AddAccessPassFeed` (variant 136).
/// Accounts: `[accesspass, globalstate(readonly), feed(readonly)]`.
///
/// The access-pass PDA is derived from `args.client_ip` and `args.user_payer`.
pub fn add_access_pass_feed(
    program_id: &Pubkey,
    payer: &Pubkey,
    feed: &Pubkey,
    args: AddAccessPassFeedArgs,
) -> Instruction {
    let (accesspass, _) = get_accesspass_pda(program_id, &args.client_ip, &args.user_payer);
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::AddAccessPassFeed(args),
        vec![
            AccountMeta::new(accesspass, false),
            AccountMeta::new_readonly(globalstate, false),
            AccountMeta::new_readonly(*feed, false),
        ],
        payer,
    )
}

/// `RemoveAccessPassFeed` (variant 137).
/// Accounts: `[accesspass, globalstate(readonly)]`.
///
/// The feed is named by `args.feed_key`, so its account need not exist. The access-pass PDA is
/// derived from `args.client_ip` and `args.user_payer`.
pub fn remove_access_pass_feed(
    program_id: &Pubkey,
    payer: &Pubkey,
    args: RemoveAccessPassFeedArgs,
) -> Instruction {
    let (accesspass, _) = get_accesspass_pda(program_id, &args.client_ip, &args.user_payer);
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::RemoveAccessPassFeed(args),
        vec![
            AccountMeta::new(accesspass, false),
            AccountMeta::new_readonly(globalstate, false),
        ],
        payer,
    )
}

/// `SetAccessPassFeedCaps` (variant 138).
/// Accounts: `[accesspass, globalstate(readonly)]`.
///
/// The seat is named by `args.feed_key`. The access-pass PDA is derived from `args.client_ip` and
/// `args.user_payer`.
pub fn set_access_pass_feed_caps(
    program_id: &Pubkey,
    payer: &Pubkey,
    args: SetAccessPassFeedCapsArgs,
) -> Instruction {
    let (accesspass, _) = get_accesspass_pda(program_id, &args.client_ip, &args.user_payer);
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::SetAccessPassFeedCaps(args),
        vec![
            AccountMeta::new(accesspass, false),
            AccountMeta::new_readonly(globalstate, false),
        ],
        payer,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use doublezero_serviceability::{
        processors::accesspass::set_feeds::FeedSeatConfig, state::accesspass::AccessPassType,
    };
    use solana_system_interface::program as system_program;

    fn set_args(client_ip: Ipv4Addr) -> SetAccessPassArgs {
        SetAccessPassArgs {
            accesspass_type: AccessPassType::default(),
            client_ip,
            last_access_epoch: 0,
            allow_multiple_ip: false,
            max_unicast_users: 1,
            max_public_multicast_users: 1,
            private_group_users: 0,
        }
    }

    #[test]
    fn test_set_access_pass_no_tenant() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user_payer = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(10, 0, 0, 1);
        let ix = set_access_pass(
            &pid,
            &payer,
            &user_payer,
            &Pubkey::default(),
            &Pubkey::default(),
            set_args(client_ip),
        );
        assert_eq!(ix.data[0], 67);
        let (accesspass, _) = get_accesspass_pda(&pid, &client_ip, &user_payer);
        let (globalstate, _) = get_globalstate_pda(&pid);
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(accesspass, false),
                AccountMeta::new_readonly(globalstate, false),
                AccountMeta::new(user_payer, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_set_access_pass_with_tenant_appends_pair() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user_payer = Pubkey::new_unique();
        let new_tenant = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(10, 0, 0, 1);
        let current_tenant = Pubkey::new_unique();
        let ix = set_access_pass(
            &pid,
            &payer,
            &user_payer,
            &current_tenant,
            &new_tenant,
            set_args(client_ip),
        );
        assert_eq!(ix.data[0], 67);
        let (accesspass, _) = get_accesspass_pda(&pid, &client_ip, &user_payer);
        let (globalstate, _) = get_globalstate_pda(&pid);
        // 3 base + current_tenant + new_tenant appended (either non-default), then
        // the trailing payer/system.
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(accesspass, false),
                AccountMeta::new_readonly(globalstate, false),
                AccountMeta::new(user_payer, false),
                AccountMeta::new(current_tenant, false),
                AccountMeta::new(new_tenant, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_close_and_check_status() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let accesspass = Pubkey::new_unique();
        let (globalstate, _) = get_globalstate_pda(&pid);

        let close = close_access_pass(
            &pid,
            &payer,
            &accesspass,
            AccessPassKind::Prepaid,
            CloseAccessPassArgs {},
        );
        assert_eq!(close.data[0], 125);
        assert_eq!(
            close.accounts,
            vec![
                AccountMeta::new(accesspass, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );

        let user_payer = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(10, 0, 0, 1);
        let check = check_status_access_pass(
            &pid,
            &payer,
            client_ip,
            &user_payer,
            CheckStatusAccessPassArgs {},
        );
        assert_eq!(check.data[0], 70);
        let (ap, _) = get_accesspass_pda(&pid, &client_ip, &user_payer);
        assert_eq!(
            check.accounts,
            vec![
                AccountMeta::new(ap, false),
                AccountMeta::new_readonly(globalstate, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_close_access_pass_picks_variant_per_kind() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let accesspass = Pubkey::new_unique();

        let cases = [
            (AccessPassKind::Prepaid, 125u8),
            (AccessPassKind::SolanaValidator, 126),
            (AccessPassKind::SolanaRPC, 127),
            (AccessPassKind::Others, 128),
            (AccessPassKind::EdgeSeat, 129),
        ];

        for (kind, want) in cases {
            let ix = close_access_pass(&pid, &payer, &accesspass, kind, CloseAccessPassArgs {});
            assert_eq!(ix.data[0], want, "{kind}");
        }
    }

    #[test]
    fn test_set_access_pass_feeds() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user_payer = Pubkey::new_unique();
        let feed = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(10, 0, 0, 1);
        let args = SetAccessPassFeedsArgs {
            client_ip,
            user_payer,
            // Paired 1:1 with `feed_keys` (one key -> one config).
            feeds: vec![FeedSeatConfig {
                max_users: 1,
                max_future_users: 0,
                anniversary_day: 1,
                window_end: 0,
                terminates_at: 0,
            }],
        };
        let ix = set_access_pass_feeds(&pid, &payer, &[feed], args);
        assert_eq!(ix.data[0], 115);
        let (accesspass, _) = get_accesspass_pda(&pid, &client_ip, &user_payer);
        let (globalstate, _) = get_globalstate_pda(&pid);
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(accesspass, false),
                AccountMeta::new_readonly(globalstate, false),
                AccountMeta::new_readonly(feed, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_add_access_pass_feed() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user_payer = Pubkey::new_unique();
        let feed = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(10, 0, 0, 1);
        let ix = add_access_pass_feed(
            &pid,
            &payer,
            &feed,
            AddAccessPassFeedArgs {
                client_ip,
                user_payer,
                seat: FeedSeatConfig {
                    max_users: 1,
                    max_future_users: 1,
                    anniversary_day: 1,
                    window_end: 0,
                    terminates_at: 0,
                },
            },
        );
        assert_eq!(ix.data[0], 136);
        let (accesspass, _) = get_accesspass_pda(&pid, &client_ip, &user_payer);
        let (globalstate, _) = get_globalstate_pda(&pid);
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(accesspass, false),
                AccountMeta::new_readonly(globalstate, false),
                AccountMeta::new_readonly(feed, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_remove_access_pass_feed() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user_payer = Pubkey::new_unique();
        let feed_key = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(10, 0, 0, 1);
        let ix = remove_access_pass_feed(
            &pid,
            &payer,
            RemoveAccessPassFeedArgs {
                client_ip,
                user_payer,
                feed_key,
            },
        );
        assert_eq!(ix.data[0], 137);
        let (accesspass, _) = get_accesspass_pda(&pid, &client_ip, &user_payer);
        let (globalstate, _) = get_globalstate_pda(&pid);
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(accesspass, false),
                AccountMeta::new_readonly(globalstate, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_set_access_pass_feed_caps() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user_payer = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(10, 0, 0, 1);
        let ix = set_access_pass_feed_caps(
            &pid,
            &payer,
            SetAccessPassFeedCapsArgs {
                client_ip,
                user_payer,
                feed_key: Pubkey::new_unique(),
                max_users: 3,
                max_future_users: 5,
            },
        );
        assert_eq!(ix.data[0], 138);
        let (accesspass, _) = get_accesspass_pda(&pid, &client_ip, &user_payer);
        let (globalstate, _) = get_globalstate_pda(&pid);
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(accesspass, false),
                AccountMeta::new_readonly(globalstate, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_set_access_pass_flags() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let user_payer = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(10, 0, 0, 1);
        let ix = set_access_pass_flags(
            &pid,
            &payer,
            client_ip,
            &user_payer,
            SetAccessPassFlagsArgs {
                allow_multiple_ip: None,
                dzf_locked: Some(true),
            },
        );
        assert_eq!(ix.data[0], 116);
        let (accesspass, _) = get_accesspass_pda(&pid, &client_ip, &user_payer);
        let (globalstate, _) = get_globalstate_pda(&pid);
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(accesspass, false),
                AccountMeta::new_readonly(globalstate, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_set_access_pass_counts() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let accesspass = Pubkey::new_unique();
        let ix = set_access_pass_counts(
            &pid,
            &payer,
            &accesspass,
            SetAccessPassCountsArgs {
                expected_connection_count: 4,
                expected_unicast_user_count: 3,
                expected_public_multicast_user_count: 1,
                unicast_user_count: 2,
                public_multicast_user_count: 1,
                private_multicast_user_count: 1,
            },
        );
        assert_eq!(ix.data, [135, 4, 0, 3, 0, 1, 0, 2, 0, 1, 0, 1, 0]);
        let (globalstate, _) = get_globalstate_pda(&pid);
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(accesspass, false),
                AccountMeta::new_readonly(globalstate, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }
}
