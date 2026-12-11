//! Feed-domain instruction builders.
//!
//! All route through `authorize()` -> [`common::build_with_permission`].
//! Accounts are `[feed, globalstate]`; create derives the feed PDA from
//! `args.code` and `args.exchange`.
//!
//! **Why `build_with_permission`.** The feed `create`/`update`/`delete`
//! processors call `authorize(.., FEED_AUTHORITY | FOUNDATION)`, so feed is a
//! permission-gated instruction like topology/tenant and belongs on the
//! permission-appending path: every builder here except `finalize_feed_retirement`
//! appends the payer's Permission PDA last. The group accounts of create, update
//! and delete come right after the system program, and a bonded feed's bond
//! mirror follows them. The Index accounts of feed names come after those and
//! before the Permission PDA. The program finds them by address and treats them
//! as optional, so a client that does not send them still works. A bonded
//! create's Exchange account is the one account after the Permission PDA. See
//! [`create_feed`].

use crate::common;
use doublezero_serviceability::{
    instructions::DoubleZeroInstruction,
    pda::{get_bond_mirror_pda, get_feed_name_index_pda, get_feed_pda, get_globalstate_pda},
    processors::feed::{
        activate::FeedActivateArgs, create::FeedCreateArgs, delete::FeedDeleteArgs,
        finalize_retirement::FeedFinalizeRetirementArgs, halt::FeedHaltArgs,
        resume::FeedResumeArgs, retire::FeedRetireArgs, update::FeedUpdateArgs,
    },
    state::feed::Feed,
};
use solana_program::{
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
};

/// `CreateFeed` (variant 112). Accounts: `[feed, globalstate]`, then each of `groups`, then the
/// bond mirror of a bonded feed, then the Index account that claims the feed name, then the
/// Permission account. A bonded create sends the Exchange account last, after the Permission
/// account.
///
/// The program finds the Exchange account by its address and checks that the exchange is
/// activated. It goes after the Permission account because a program from before that check reads
/// the first account after the name's Index account as the Permission account, and ignores any
/// account after it. So upgrade clients before the program: the new program refuses a bonded
/// create from an old client that does not send the account. A catalog create does not send the
/// Exchange account.
///
/// The feed PDA is derived from `args.code` and `args.exchange`. The program reads the feed's
/// groups from their accounts and adds one to the feed count of each, so `args.group_count` is
/// set here from `groups`.
pub fn create_feed(
    program_id: &Pubkey,
    payer: &Pubkey,
    groups: &[Pubkey],
    mut args: FeedCreateArgs,
) -> Instruction {
    let (feed, _) = get_feed_pda(program_id, &args.code, &args.exchange);
    let (globalstate, _) = get_globalstate_pda(program_id);
    args.group_count = group_count(groups);
    let bond_mirror_accounts = bond_mirror_accounts(program_id, &args);
    let name_index_account = name_index_account(program_id, &args.name);
    let bonded_exchange = (args.builder != Pubkey::default()).then_some(args.exchange);
    let mut ix = common::build_with_permission_after_system(
        program_id,
        DoubleZeroInstruction::CreateFeed(args),
        vec![
            AccountMeta::new(feed, false),
            AccountMeta::new(globalstate, false),
        ],
        [
            group_accounts(groups),
            bond_mirror_accounts,
            vec![name_index_account],
        ]
        .concat(),
        payer,
    );
    if let Some(exchange) = bonded_exchange {
        ix.accounts.push(AccountMeta::new_readonly(exchange, false));
    }
    ix
}

/// `UpdateFeed` (variant 113). Accounts: `[feed, globalstate]`, then each of `added`, then each
/// of `removed`. The program changes the feed count of each group, so `args` gets both counts
/// here. `read_groups` is the feed's group list as the caller read it. A group change fails when
/// the feed's groups changed since then. A bonded feed's builder can add groups but not remove
/// them.
///
/// When `args.name` is set, the Index accounts of `read_name` and of the new name come after the
/// groups, or one account when the two names differ only in ASCII case. `read_name` is the feed's
/// name as the caller read it, and is not used otherwise. The program gives back the current name
/// and claims the new one.
#[allow(clippy::too_many_arguments)]
pub fn update_feed(
    program_id: &Pubkey,
    payer: &Pubkey,
    feed: &Pubkey,
    read_name: &str,
    read_groups: &[Pubkey],
    added: &[Pubkey],
    removed: &[Pubkey],
    mut args: FeedUpdateArgs,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    args.added_group_count = group_count(added);
    args.removed_group_count = group_count(removed);
    args.expected_groups_hash = Feed::groups_hash(read_groups);
    let name_index_accounts = match &args.name {
        Some(name) if name.eq_ignore_ascii_case(read_name) => {
            vec![name_index_account(program_id, name)]
        }
        Some(name) => vec![
            name_index_account(program_id, read_name),
            name_index_account(program_id, name),
        ],
        None => Vec::new(),
    };
    let group_accounts = [
        group_accounts(added),
        group_accounts(removed),
        name_index_accounts,
    ]
    .concat();
    common::build_with_permission_after_system(
        program_id,
        DoubleZeroInstruction::UpdateFeed(args),
        vec![
            AccountMeta::new(*feed, false),
            AccountMeta::new(globalstate, false),
        ],
        group_accounts,
        payer,
    )
}

/// `DeleteFeed` (variant 114). Accounts: `[feed, globalstate]`, then each group the feed lists,
/// in the feed's order, then the Index account of `name`. `name` is the feed's name, which the
/// program gives back so a new feed can take it.
pub fn delete_feed(
    program_id: &Pubkey,
    payer: &Pubkey,
    feed: &Pubkey,
    name: &str,
    groups: &[Pubkey],
    args: FeedDeleteArgs,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission_after_system(
        program_id,
        DoubleZeroInstruction::DeleteFeed(args),
        vec![
            AccountMeta::new(*feed, false),
            AccountMeta::new(globalstate, false),
        ],
        [
            group_accounts(groups),
            vec![name_index_account(program_id, name)],
        ]
        .concat(),
        payer,
    )
}

// Writable: the program creates or closes the Index account that claims a feed name.
fn name_index_account(program_id: &Pubkey, name: &str) -> AccountMeta {
    AccountMeta::new(get_feed_name_index_pda(program_id, name).0, false)
}

// Writable: the program changes the feed count of each group.
fn group_accounts(groups: &[Pubkey]) -> Vec<AccountMeta> {
    groups
        .iter()
        .map(|group| AccountMeta::new(*group, false))
        .collect()
}

// A bonded feed needs its bond mirror: `CreateFeed` reads the tier from it and writes the feed's
// key onto it to claim the bond. Derived rather than taken as a parameter, because unlike
// `resume_feed` the args already carry the bond it is seeded on, so asking a caller for it would
// only create a way to get it wrong. Writable: creating the feed claims it.
fn bond_mirror_accounts(program_id: &Pubkey, args: &FeedCreateArgs) -> Vec<AccountMeta> {
    if args.builder == Pubkey::default() {
        return Vec::new();
    }
    vec![AccountMeta::new(
        get_bond_mirror_pda(program_id, &args.bond_ref).0,
        false,
    )]
}

// A count past 255 is past the 20-group limit, and the program refuses it.
fn group_count(groups: &[Pubkey]) -> u8 {
    u8::try_from(groups.len()).unwrap_or(u8::MAX)
}

/// `HaltFeed` (variant 120). Accounts: `[feed, globalstate]`.
///
/// Stops a feed publishing, reversibly. Unlike the other feed instructions, the feed's own
/// `builder` may sign this one, so a builder can rotate its upstream source without an operator.
/// A `FEED_AUTHORITY` or `FOUNDATION` key can sign it too, which is why this stays on the
/// permission-appending path.
pub fn halt_feed(program_id: &Pubkey, payer: &Pubkey, feed: &Pubkey) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::HaltFeed(FeedHaltArgs {}),
        vec![
            AccountMeta::new(*feed, false),
            AccountMeta::new(globalstate, false),
        ],
        payer,
    )
}

/// `ActivateFeed` (variant 124). Accounts: `[feed, globalstate]`, plus the bond mirror for a
/// bonded feed.
///
/// Admits a feed that was waiting on a conformance verdict. Signed by a `FEED_AUTHORITY` or
/// `FOUNDATION` key and by nobody else: the feed's own builder can halt and resume, but a builder
/// that could admit its own feed would be attesting to its own conformance.
///
/// `bond_mirror` is required for a bonded feed and must be `None` for a catalog one, as in
/// `resume_feed`. This is the step that re-reads the mirror, so a bonded feed without it is refused
/// rather than read as having no bond to check.
pub fn activate_feed(
    program_id: &Pubkey,
    payer: &Pubkey,
    feed: &Pubkey,
    bond_mirror: Option<&Pubkey>,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission_after_system(
        program_id,
        DoubleZeroInstruction::ActivateFeed(FeedActivateArgs {}),
        vec![
            AccountMeta::new(*feed, false),
            AccountMeta::new(globalstate, false),
        ],
        bond_mirror
            .map(|bond_mirror| AccountMeta::new_readonly(*bond_mirror, false))
            .into_iter()
            .collect(),
        payer,
    )
}

/// `ResumeFeed` (variant 121). Accounts: `[feed, globalstate]`, then the bond mirror.
///
/// Puts a halted feed back to publishing. Signed by the keys `halt_feed` accepts, except that an
/// operator's halt takes an operator to lift.
///
/// `bond_mirror` is required for a bonded feed and must be `None` for a catalog one. Resume
/// re-proves that the bond still covers the feed's rate, because a mirror can be corrected
/// downward while a feed sits halted, so a bonded feed without its mirror is refused rather than
/// read as having no bond to check. It rides after the payer and system program, found by its
/// address rather than its position, so a catalog feed's caller is not forced to send one.
pub fn resume_feed(
    program_id: &Pubkey,
    payer: &Pubkey,
    feed: &Pubkey,
    bond_mirror: Option<&Pubkey>,
) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission_after_system(
        program_id,
        DoubleZeroInstruction::ResumeFeed(FeedResumeArgs {}),
        vec![
            AccountMeta::new(*feed, false),
            AccountMeta::new(globalstate, false),
        ],
        bond_mirror
            .map(|bond_mirror| AccountMeta::new_readonly(*bond_mirror, false))
            .into_iter()
            .collect(),
        payer,
    )
}

/// `RetireFeed` (variant 122). Accounts: `[feed, globalstate]`.
///
/// Starts the notice seat holders are owed and stops new seats being sold. Signed by the keys
/// `halt_feed` accepts, the feed's own builder included, because a builder that wants out of
/// running a feed should not need an operator to stop.
///
/// This does not retire the feed. `finalize_feed_retirement` does, once the notice elapses.
pub fn retire_feed(program_id: &Pubkey, payer: &Pubkey, feed: &Pubkey) -> Instruction {
    let (globalstate, _) = get_globalstate_pda(program_id);
    common::build_with_permission(
        program_id,
        DoubleZeroInstruction::RetireFeed(FeedRetireArgs {}),
        vec![
            AccountMeta::new(*feed, false),
            AccountMeta::new(globalstate, false),
        ],
        payer,
    )
}

/// `FinalizeFeedRetirement` (variant 123). Accounts: `[feed]`.
///
/// Moves a feed from `Retiring` to `Retired` once its notice has elapsed. Permissionless, and so
/// on the no-permission path: the clock decides the outcome, and this instruction can only agree
/// with it. No globalstate either, because there is no authority to check against.
///
/// The retired feed gives its name back, so the Index account of `name` follows the system
/// program. The claim's rent goes to the feed's `builder`, whose account follows the Index account
/// unless the builder pays. A catalog feed has no builder (`Pubkey::default()`), and its rent goes
/// to the payer.
pub fn finalize_feed_retirement(
    program_id: &Pubkey,
    payer: &Pubkey,
    feed: &Pubkey,
    name: &str,
    builder: &Pubkey,
) -> Instruction {
    let mut ix = common::build(
        program_id,
        DoubleZeroInstruction::FinalizeFeedRetirement(FeedFinalizeRetirementArgs {}),
        vec![AccountMeta::new(*feed, false)],
        payer,
    );
    ix.accounts.push(name_index_account(program_id, name));
    if builder != &Pubkey::default() && builder != payer {
        ix.accounts.push(AccountMeta::new(*builder, false));
    }
    ix
}

#[cfg(test)]
mod tests {
    use super::*;
    use doublezero_serviceability::state::feed::FeedChain;
    use solana_system_interface::program as system_program;

    #[test]
    fn test_update_feed_sends_the_added_then_the_removed_groups() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let feed = Pubkey::new_unique();
        let added = Pubkey::new_unique();
        let removed = Pubkey::new_unique();
        let (globalstate, _) = get_globalstate_pda(&pid);

        let update = update_feed(
            &pid,
            &payer,
            &feed,
            "",
            &[removed],
            &[added],
            &[removed],
            FeedUpdateArgs::default(),
        );

        assert_eq!(
            update.accounts,
            vec![
                AccountMeta::new(feed, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                AccountMeta::new(added, false),
                AccountMeta::new(removed, false),
                common::permission_meta(&pid, &payer),
            ]
        );
        assert_eq!(
            DoubleZeroInstruction::unpack(&update.data).unwrap(),
            DoubleZeroInstruction::UpdateFeed(FeedUpdateArgs {
                added_group_count: 1,
                removed_group_count: 1,
                expected_groups_hash: Feed::groups_hash(&[removed]),
                ..Default::default()
            })
        );
    }

    /// The groups come right after the system program, so the bond mirror and the Permission
    /// account keep their places at the end. A bonded create sends its Exchange account after the
    /// Permission account.
    #[test]
    fn test_create_feed_sends_the_groups_before_the_bond_mirror() {
        let pid = Pubkey::new_unique();
        let builder = Pubkey::new_unique();
        let exchange = Pubkey::new_unique();
        let bond_ref = Pubkey::new_unique();
        let group = Pubkey::new_unique();
        let (feed, _) = get_feed_pda(&pid, "bonded", &exchange);
        let (globalstate, _) = get_globalstate_pda(&pid);
        let (mirror, _) = get_bond_mirror_pda(&pid, &bond_ref);

        let bonded = create_feed(
            &pid,
            &builder,
            &[group],
            FeedCreateArgs {
                code: "bonded".to_string(),
                name: "Bonded".to_string(),
                exchange,
                builder,
                bond_ref,
                ..Default::default()
            },
        );

        assert_eq!(
            bonded.accounts,
            vec![
                AccountMeta::new(feed, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(builder, true),
                AccountMeta::new(system_program::ID, false),
                AccountMeta::new(group, false),
                AccountMeta::new(mirror, false),
                AccountMeta::new(get_feed_name_index_pda(&pid, "Bonded").0, false),
                common::permission_meta(&pid, &builder),
                AccountMeta::new_readonly(exchange, false),
            ]
        );
    }

    /// A rename takes the Index account of the current name, then the one of the new name, and
    /// a delete takes the Index account of the feed's name. Both come after the groups and before
    /// the Permission account.
    #[test]
    fn test_rename_and_delete_send_the_name_index_accounts() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let feed = Pubkey::new_unique();
        let group = Pubkey::new_unique();
        let (globalstate, _) = get_globalstate_pda(&pid);
        let old_index = get_feed_name_index_pda(&pid, "Old Name").0;
        let new_index = get_feed_name_index_pda(&pid, "New Name").0;

        let update = update_feed(
            &pid,
            &payer,
            &feed,
            "Old Name",
            &[],
            &[group],
            &[],
            FeedUpdateArgs {
                name: Some("New Name".to_string()),
                ..Default::default()
            },
        );
        assert_eq!(
            update.accounts,
            vec![
                AccountMeta::new(feed, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                AccountMeta::new(group, false),
                AccountMeta::new(old_index, false),
                AccountMeta::new(new_index, false),
                common::permission_meta(&pid, &payer),
            ]
        );

        let delete = delete_feed(&pid, &payer, &feed, "Old Name", &[group], FeedDeleteArgs {});
        assert_eq!(delete.data[0], 114);
        assert_eq!(
            delete.accounts,
            vec![
                AccountMeta::new(feed, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                AccountMeta::new(group, false),
                AccountMeta::new(old_index, false),
                common::permission_meta(&pid, &payer),
            ]
        );

        // A name that changes only its ASCII case keeps its one Index account.
        let recase = update_feed(
            &pid,
            &payer,
            &feed,
            "Old Name",
            &[],
            &[],
            &[],
            FeedUpdateArgs {
                name: Some("OLD NAME".to_string()),
                ..Default::default()
            },
        );
        assert_eq!(
            recase.accounts,
            vec![
                AccountMeta::new(feed, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                AccountMeta::new(old_index, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    /// A catalog create does not send the Exchange account. See `create_feed`.
    #[test]
    fn test_create_feed_derives_pda_from_code_and_exchange() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let exchange = Pubkey::new_unique();
        let group = Pubkey::new_unique();
        let args = FeedCreateArgs {
            code: "feed".to_string(),
            name: "Feed".to_string(),
            exchange,
            ..Default::default()
        };
        let ix = create_feed(&pid, &payer, &[group], args.clone());
        assert_eq!(
            DoubleZeroInstruction::unpack(&ix.data).unwrap(),
            DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
                group_count: 1,
                ..args
            })
        );
        let (feed, _) = get_feed_pda(&pid, "feed", &exchange);
        let (globalstate, _) = get_globalstate_pda(&pid);
        assert_eq!(
            ix.accounts,
            vec![
                AccountMeta::new(feed, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                AccountMeta::new(group, false),
                AccountMeta::new(get_feed_name_index_pda(&pid, "Feed").0, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }

    #[test]
    fn test_feed_pubkey_verbs() {
        let pid = Pubkey::new_unique();
        let payer = Pubkey::new_unique();
        let feed = Pubkey::new_unique();
        let (globalstate, _) = get_globalstate_pda(&pid);
        let expected = vec![
            AccountMeta::new(feed, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(payer, true),
            AccountMeta::new(system_program::ID, false),
            common::permission_meta(&pid, &payer),
        ];
        // Realistic args: an all-`None` (default) update is rejected by the
        // processor as a no-op (`InvalidArgument`), so the fixture would not execute.
        let update = update_feed(
            &pid,
            &payer,
            &feed,
            "",
            &[],
            &[],
            &[],
            FeedUpdateArgs {
                feed_chain: Some(FeedChain::Solana),
                ..Default::default()
            },
        );
        assert_eq!(update.data[0], 113);
        assert_eq!(update.accounts, expected);

        // The lifecycle verbs take the same accounts. `unpack` matches the leading byte by hand
        // with a catch-all, so a wrong tag here reaches the program as `InvalidInstructionData`
        // rather than as a compile error.
        let halt = halt_feed(&pid, &payer, &feed);
        assert_eq!(halt.data[0], 120);
        assert_eq!(halt.accounts, expected);
        let resume = resume_feed(&pid, &payer, &feed, None);
        assert_eq!(resume.data[0], 121);
        assert_eq!(resume.accounts, expected);

        let activate = activate_feed(&pid, &payer, &feed, None);
        assert_eq!(activate.data[0], 124);
        assert_eq!(activate.accounts, expected);

        // A bonded feed's mirror rides after the payer and system program, read-only, because the
        // step reads it rather than claiming it. `resume_feed` places it the same way, and the
        // processor finds it by address rather than position, so its place in the list is the
        // caller-side half of that contract.
        let mirror = Pubkey::new_unique();
        // The Permission account stays last, after the mirror.
        let (permission, before_permission) = expected.split_last().unwrap();
        let bonded_expected = [
            before_permission.to_vec(),
            vec![AccountMeta::new_readonly(mirror, false), permission.clone()],
        ]
        .concat();
        let bonded_activate = activate_feed(&pid, &payer, &feed, Some(&mirror));
        assert_eq!(bonded_activate.data[0], 124);
        assert_eq!(bonded_activate.accounts, bonded_expected);
        let bonded_resume = resume_feed(&pid, &payer, &feed, Some(&mirror));
        assert_eq!(bonded_resume.accounts, bonded_expected);

        let retire = retire_feed(&pid, &payer, &feed);
        assert_eq!(retire.data[0], 122);
        assert_eq!(retire.accounts, expected);

        // Finalize is permissionless, so it carries no globalstate: nothing about it is checked
        // against an authority, and sending one would ask a caller for an account the processor
        // never reads.
        // It gives the feed's name back, so the name's Index account follows the system program,
        // and the builder that paid the claim's rent follows it to receive the rent.
        let builder = Pubkey::new_unique();
        let finalize = finalize_feed_retirement(&pid, &payer, &feed, "Shreds", &builder);
        assert_eq!(finalize.data[0], 123);
        assert_eq!(
            finalize.accounts,
            vec![
                AccountMeta::new(feed, false),
                AccountMeta::new(payer, true),
                AccountMeta::new(system_program::ID, false),
                name_index_account(&pid, "Shreds"),
                AccountMeta::new(builder, false),
            ]
        );
        // A catalog feed, or a builder that pays, needs no extra account for the rent.
        for builder in [Pubkey::default(), payer] {
            let finalize = finalize_feed_retirement(&pid, &payer, &feed, "Shreds", &builder);
            assert_eq!(finalize.accounts.len(), 4);
            assert_eq!(finalize.accounts[3], name_index_account(&pid, "Shreds"));
        }

        // A bonded feed's mirror rides after the payer and system program, where the processor
        // looks for it. Without it, resume refuses with `BondMirrorMissing`.
        let mirror = Pubkey::new_unique();
        let bonded = resume_feed(&pid, &payer, &feed, Some(&mirror));
        assert_eq!(
            bonded.accounts[..expected.len() - 1],
            expected[..expected.len() - 1]
        );
        assert_eq!(
            bonded.accounts[bonded.accounts.len() - 2..],
            [
                AccountMeta::new_readonly(mirror, false),
                common::permission_meta(&pid, &payer),
            ]
        );
    }
}
