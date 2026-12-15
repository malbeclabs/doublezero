//! Converges the ledger onto an access-pass definition document.
//!
//! Builds the same plan `plan` prints, shows it, asks for confirmation, then sends each change
//! and reports the outcome per item. Each allowlist change is its own instruction and its own
//! transaction — there is no multi-group allowlist instruction — so a run continues past a
//! failure and names what did and did not land.

use crate::{
    accesspass::{
        desired::AccessPassDocument,
        plan::{
            blocked_result, build_plan, render_plan, AccessPassPlan, IbrlChange, Op, PlannedChange,
            Role,
        },
    },
    doublezerocommand::CliCommand,
    requirements::{CHECK_BALANCE, CHECK_ID_JSON},
};
use clap::Args;
use doublezero_cli_core::CliContext;
use doublezero_sdk::commands::{
    accesspass::{get::ResolveAccessPassCommand, set::SetAccessPassCommand},
    multicastgroup::allowlist::{
        publisher::{
            add::AddMulticastGroupPubAllowlistCommand,
            remove::RemoveMulticastGroupPubAllowlistCommand,
        },
        subscriber::{
            add::AddMulticastGroupSubAllowlistCommand,
            remove::RemoveMulticastGroupSubAllowlistCommand,
        },
    },
};
use serde::Serialize;
use std::{
    io::{BufRead, Write},
    path::PathBuf,
};

/// Reads an access-pass definition document and converges the ledger onto it.
#[derive(Args, Debug)]
pub struct ApplyAccessPassCliCommand {
    /// Path to the access-pass definition document (YAML)
    #[arg(long, short = 'f')]
    pub file: PathBuf,
    /// Show the plan and exit without writing anything
    #[arg(long, default_value_t = false)]
    pub dry_run: bool,
    /// Skip the confirmation prompt
    #[arg(long, alias = "force", default_value_t = false)]
    pub auto_approve: bool,
    /// Apply the changes that are not blocked, instead of refusing the whole run
    #[arg(long, default_value_t = false)]
    pub allow_blocked: bool,
    /// Also list the grants that are already satisfied
    #[arg(long, default_value_t = false)]
    pub verbose: bool,
    /// Output as pretty JSON
    #[arg(long, default_value_t = false)]
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct ApplyResult {
    #[serde(flatten)]
    change: PlannedChange,
    /// `applied` or `failed`.
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    signature: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct IbrlResult {
    #[serde(flatten)]
    change: IbrlChange,
    /// `applied` or `failed`.
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    signature: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct ApplyJson<'a> {
    changed: bool,
    counts: Counts,
    results: &'a [ApplyResult],
    ibrl_results: &'a [IbrlResult],
    plan: &'a AccessPassPlan,
}

#[derive(Debug, Serialize)]
struct Counts {
    applied: usize,
    failed: usize,
    satisfied: usize,
    blocked: usize,
}

impl ApplyAccessPassCliCommand {
    pub async fn execute<C: CliCommand, W: Write, R: BufRead>(
        self,
        _ctx: &CliContext,
        client: &C,
        out: &mut W,
        input: &mut R,
    ) -> eyre::Result<()> {
        // A dry run sends nothing, so it must work for an operator who holds no keypair and no
        // credits — which is most of the people who would preview a document, and the same
        // audience `plan` already serves without a requirement check. Anything the run does need
        // a signer for still fails with its own message: a document saying `user_payer: me` is
        // refused by `resolve` rather than silently planned against the default pubkey.
        if !self.dry_run {
            client.check_requirements(CHECK_ID_JSON | CHECK_BALANCE)?;
        }

        // A JSON consumer has no terminal to answer the prompt on, so make the caller say up
        // front that no one is watching rather than hanging on a read that never returns.
        if self.json && !self.dry_run && !self.auto_approve {
            eyre::bail!(
                "--json requires --auto-approve (or --dry-run); there is no way to confirm"
            );
        }

        let document = AccessPassDocument::from_path(&self.file)?;
        let desired = document.resolve(client.get_payer())?;
        let plan = build_plan(client, &desired)?;

        if !self.json {
            render_plan(out, &plan, self.verbose)?;
        }

        if self.dry_run {
            if self.json {
                emit_json(out, &plan, &[], &[])?;
            } else {
                writeln!(out, "\n[dry-run] nothing was sent.")?;
            }
            return blocked_result(&plan);
        }

        // A plan the tool cannot fully make is refused before anything is sent, the way
        // `terraform apply` refuses rather than converging the valid subset. Applying the good
        // part leaves an exit code no CI job can read: non-zero would mean both "nothing ran"
        // and "nine of ten landed". `--allow-blocked` opts into the subset deliberately.
        if !plan.blocked.is_empty() && !self.allow_blocked {
            if self.json {
                emit_json(out, &plan, &[], &[])?;
            }
            eyre::bail!(
                "{} declared access pass(es) could not be reconciled; nothing was sent. \
                 Fix the blocked items above, or pass --allow-blocked to apply the rest",
                plan.blocked.len()
            );
        }

        if plan.is_empty() {
            if self.json {
                emit_json(out, &plan, &[], &[])?;
            }
            return blocked_result(&plan);
        }

        if !self.auto_approve {
            write!(out, "\nDo you want to perform these actions? [y/N]: ")?;
            out.flush()?;
            let mut answer = String::new();
            input.read_line(&mut answer)?;
            if !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
                writeln!(out, "Aborted.")?;
                // Reachable with blocked items only under --allow-blocked; answering `n` then
                // exits non-zero like every other blocked path, rather than disagreeing with
                // the `y` answer purely because nothing was sent.
                return blocked_result(&plan);
            }
            writeln!(out)?;
        }

        let mut results = Vec::with_capacity(plan.changes.len());
        let mut ibrl_results: Vec<IbrlResult> = Vec::with_capacity(plan.ibrl_changes.len());
        for change in &plan.changes {
            let outcome = send(client, change);
            match outcome {
                Ok(signature) => {
                    if !self.json {
                        let sign = if change.op == Op::Grant { '+' } else { '-' };
                        writeln!(
                            out,
                            "  {sign} {} {} {}  {signature}  ✓",
                            change.role.label(),
                            change.group,
                            change.client_ip
                        )?;
                    }
                    results.push(ApplyResult {
                        change: change.clone(),
                        state: "applied",
                        signature: Some(signature),
                        error: None,
                    });
                }
                Err(err) => {
                    if !self.json {
                        let sign = if change.op == Op::Grant { '+' } else { '-' };
                        writeln!(
                            out,
                            "  {sign} {} {} {}  {err}  ✗",
                            change.role.label(),
                            change.group,
                            change.client_ip
                        )?;
                    }
                    results.push(ApplyResult {
                        change: change.clone(),
                        state: "failed",
                        signature: None,
                        error: Some(err.to_string()),
                    });
                }
            }
        }

        for change in &plan.ibrl_changes {
            let label = match (&change.from, &change.to) {
                (None, Some(to)) => format!("+ ibrl {to}"),
                (Some(from), None) => format!("- ibrl {from}"),
                (Some(from), Some(to)) => format!("~ ibrl {from} -> {to}"),
                (None, None) => "~ ibrl (epoch only)".to_string(),
            };
            match send_ibrl(client, change) {
                Ok(signature) => {
                    if !self.json {
                        writeln!(out, "  {label} {}  {signature}  ✓", change.client_ip)?;
                    }
                    ibrl_results.push(IbrlResult {
                        change: change.clone(),
                        state: "applied",
                        signature: Some(signature),
                        error: None,
                    });
                }
                Err(err) => {
                    if !self.json {
                        writeln!(out, "  {label} {}  {err}  ✗", change.client_ip)?;
                    }
                    ibrl_results.push(IbrlResult {
                        change: change.clone(),
                        state: "failed",
                        signature: None,
                        error: Some(err.to_string()),
                    });
                }
            }
        }

        let applied = results.iter().filter(|r| r.state == "applied").count()
            + ibrl_results.iter().filter(|r| r.state == "applied").count();
        let failed = results.len() + ibrl_results.len() - applied;

        if self.json {
            emit_json(out, &plan, &results, &ibrl_results)?;
        } else {
            writeln!(out, "\nApply complete! {applied} applied, {failed} failed.")?;
        }

        if failed > 0 {
            // Both kinds of write are counted, not just the allowlist ones: an IBRL-only run
            // that failed would otherwise report "1 of 0 changes failed".
            eyre::bail!(
                "{failed} of {} changes failed",
                results.len() + ibrl_results.len()
            );
        }
        blocked_result(&plan)
    }
}

fn send<C: CliCommand>(client: &C, change: &PlannedChange) -> eyre::Result<String> {
    let code = change.group.clone();
    let client_ip = change.client_ip;
    let user_payer = change.user_payer;

    let signature = match (change.role, change.op) {
        (Role::Publisher, Op::Grant) => {
            client.add_multicastgroup_pub_allowlist(AddMulticastGroupPubAllowlistCommand {
                pubkey_or_code: code,
                client_ip,
                user_payer,
            })?
        }
        (Role::Publisher, Op::Revoke) => {
            client.remove_multicastgroup_pub_allowlist(RemoveMulticastGroupPubAllowlistCommand {
                pubkey_or_code: code,
                client_ip,
                user_payer,
                access_pass: Some(change.access_pass),
            })?
        }
        (Role::Subscriber, Op::Grant) => {
            client.add_multicastgroup_sub_allowlist(AddMulticastGroupSubAllowlistCommand {
                pubkey_or_code: code,
                client_ip,
                user_payer,
            })?
        }
        (Role::Subscriber, Op::Revoke) => {
            client.remove_multicastgroup_sub_allowlist(RemoveMulticastGroupSubAllowlistCommand {
                pubkey_or_code: code,
                client_ip,
                user_payer,
            })?
        }
        // IBRL is not an allowlist entry; it is written by `access-pass set` through
        // `send_ibrl`, and the planner never puts it in `changes`.
        (Role::Ibrl, _) => {
            eyre::bail!("internal error: an IBRL change reached the allowlist writer")
        }
    };

    Ok(signature.to_string())
}

/// Re-sends `access-pass set` with the tenant the document declares.
///
/// `set` overwrites `accesspass_type`, `last_access_epoch`, the `ALLOW_MULTIPLE_IP` flag and both
/// seat caps from its arguments, so the pass is read back and those are sent unchanged — the write
/// moves the tenant, pins the epoch, and touches nothing else. (`mgroup_*_allowlist` and
/// `DZF_LOCKED` survive a `set` untouched; EdgeSeat feed seats are preserved by the program when
/// both the stored and incoming types are EdgeSeat.)
///
/// The read is deliberately fresh rather than carried from the plan: the seat caps are live
/// counters that the plan may already have seen go stale.
fn send_ibrl<C: CliCommand>(client: &C, change: &IbrlChange) -> eyre::Result<String> {
    let (_, pass) = client
        .resolve_accesspass(ResolveAccessPassCommand {
            client_ip: change.client_ip,
            user_payer: change.user_payer,
        })?
        .ok_or_else(|| {
            eyre::eyre!(
                "access pass for {} / {} disappeared between plan and apply",
                change.client_ip,
                change.user_payer
            )
        })?;

    // Clearing a tenant re-sends the pass's stored epoch, and `SetAccessPassCommand` rejects a
    // finite one that has already elapsed. That made IBRL impossible to revoke from an expired
    // pass: the run failed on a value the operator never mentioned, on a write whose whole
    // purpose was to take a grant away. An elapsed epoch is replaced with 0 — "no epoch
    // defined", which blocks every unicast type, so the end state is what removing the tenant
    // intends anyway. An epoch still in the future is preserved untouched, since zeroing it
    // would revoke more than the document asked for.
    let last_access_epoch = if change.to.is_some() {
        u64::MAX
    } else {
        let stored = pass.last_access_epoch;
        if stored == 0 || stored == u64::MAX || stored >= client.get_epoch()? {
            stored
        } else {
            0
        }
    };

    // Address the pass that actually holds the grant. A shared pass is stored at 0.0.0.0, and
    // `set` seeds the PDA from this value — sending the concrete IP would write a different
    // account than the one the plan described.
    let signature = client.set_accesspass(SetAccessPassCommand {
        accesspass_type: pass.accesspass_type.clone(),
        client_ip: pass.client_ip,
        user_payer: pass.user_payer,
        last_access_epoch,
        allow_multiple_ip: pass.allow_multiple_ip(),
        tenant: change.to_pk,
        max_unicast_users: pass.max_unicast_users,
        max_public_multicast_users: pass.max_public_multicast_users,
    })?;

    Ok(signature.to_string())
}

fn emit_json<W: Write>(
    out: &mut W,
    plan: &AccessPassPlan,
    results: &[ApplyResult],
    ibrl_results: &[IbrlResult],
) -> eyre::Result<()> {
    let applied = results.iter().filter(|r| r.state == "applied").count()
        + ibrl_results.iter().filter(|r| r.state == "applied").count();
    let total = results.len() + ibrl_results.len();
    // With no results this run wrote nothing — it was a dry run, or the plan was empty — so
    // `changed` answers the only question left, whether anything *would* move. That is what a
    // configuration-management driver reads `apply --dry-run --json` for, and it is the same
    // meaning `plan --json` gives the field. After a real run it reports what actually landed.
    let changed = if total == 0 {
        !plan.is_empty()
    } else {
        applied > 0
    };
    let json = serde_json::to_string_pretty(&ApplyJson {
        changed,
        counts: Counts {
            applied,
            failed: total - applied,
            satisfied: plan.satisfied.len(),
            blocked: plan.blocked.len(),
        },
        results,
        ibrl_results,
        plan,
    })?;
    writeln!(out, "{json}")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::ApplyAccessPassCliCommand;
    use crate::{
        requirements::{CHECK_BALANCE, CHECK_ID_JSON},
        tests::utils::create_test_client,
    };
    use doublezero_cli_core::testing::{block_on, cli_context_default_for_tests};
    use doublezero_sdk::{
        commands::multicastgroup::allowlist::publisher::remove::RemoveMulticastGroupPubAllowlistCommand,
        AccountType, MulticastGroup, MulticastGroupStatus,
    };
    use doublezero_serviceability::state::accesspass::{
        AccessPass, AccessPassStatus, AccessPassType,
    };
    use solana_sdk::{pubkey::Pubkey, signature::Signature};
    use std::{collections::HashMap, io::Cursor, net::Ipv4Addr};

    const IP: Ipv4Addr = Ipv4Addr::new(203, 0, 113, 10);

    fn signature() -> Signature {
        Signature::from([
            120, 138, 162, 185, 59, 209, 241, 157, 71, 157, 74, 131, 4, 87, 54, 28, 38, 180, 222,
            82, 64, 62, 61, 62, 22, 46, 17, 203, 187, 136, 62, 43, 11, 38, 235, 17, 239, 82, 240,
            139, 130, 217, 227, 214, 9, 242, 141, 223, 94, 29, 184, 110, 62, 32, 87, 137, 63, 139,
            100, 221, 20, 137, 4, 5,
        ])
    }

    /// A client holding one group `g1` and a pass whose subscriber allowlist is `sub_allow`.
    fn fixture(
        sub_allow_has_g1: bool,
    ) -> (
        crate::doublezerocommand::MockCliCommand,
        Pubkey,
        tempfile::NamedTempFile,
    ) {
        fixture_with(sub_allow_has_g1, true)
    }

    /// `expect_requirements` false sets no expectation for `check_requirements`, so mockall fails
    /// the test if the command calls it at all — which is how the dry-run test asserts that a
    /// preview needs neither a keypair nor credits.
    fn fixture_with(
        sub_allow_has_g1: bool,
        expect_requirements: bool,
    ) -> (
        crate::doublezerocommand::MockCliCommand,
        Pubkey,
        tempfile::NamedTempFile,
    ) {
        let (client, payer, file, _pass_pk) =
            fixture_with_pass(sub_allow_has_g1, false, expect_requirements);
        (client, payer, file)
    }

    // The document declares g1 as a subscriber only. When `pub_allow_has_g1` is true, the pass also
    // lists g1 as a publisher, and the plan revokes that publisher.
    fn fixture_with_pass(
        sub_allow_has_g1: bool,
        pub_allow_has_g1: bool,
        expect_requirements: bool,
    ) -> (
        crate::doublezerocommand::MockCliCommand,
        Pubkey,
        tempfile::NamedTempFile,
        Pubkey,
    ) {
        let mut client = create_test_client();
        let payer = Pubkey::new_unique();
        let group_pk = Pubkey::new_unique();

        client.expect_get_payer().returning(move || payer);
        if expect_requirements {
            client
                .expect_check_requirements()
                .with(mockall::predicate::eq(CHECK_ID_JSON | CHECK_BALANCE))
                .returning(|_| Ok(()));
        }
        client.expect_list_multicastgroup().returning(move |_| {
            Ok(HashMap::from([(
                group_pk,
                MulticastGroup {
                    account_type: AccountType::MulticastGroup,
                    index: 1,
                    bump_seed: 1,
                    owner: Pubkey::new_unique(),
                    tenant_pk: Pubkey::default(),
                    multicast_ip: [239, 0, 0, 1].into(),
                    max_bandwidth: 1_000_000_000,
                    status: MulticastGroupStatus::Activated,
                    code: "g1".to_string(),
                    publisher_count: 0,
                    subscriber_count: 0,
                    bond_ref: Pubkey::default(),
                    private: false,
                    max_publishers: 0,
                    max_subscribers: 0,
                    feed_count: 0,
                    autosubscribe: 0,
                },
            )]))
        });

        let sub_allow = if sub_allow_has_g1 {
            vec![group_pk]
        } else {
            vec![]
        };
        let pub_allow = if pub_allow_has_g1 {
            vec![group_pk]
        } else {
            vec![]
        };
        let pass_pk = Pubkey::new_unique();
        let pass = AccessPass {
            account_type: AccountType::AccessPass,
            bump_seed: 255,
            accesspass_type: AccessPassType::Prepaid,
            client_ip: IP,
            user_payer: payer,
            last_access_epoch: u64::MAX,
            connection_count: 0,
            status: AccessPassStatus::Connected,
            mgroup_pub_allowlist: pub_allow,
            mgroup_sub_allowlist: sub_allow,
            tenant_allowlist: vec![],
            owner: Pubkey::new_unique(),
            flags: 0,
            unicast_user_count: 0,
            max_unicast_users: 1,
            public_multicast_user_count: 0,
            max_public_multicast_users: 1,
        };
        client
            .expect_resolve_accesspass()
            .returning(move |_| Ok(Some((pass_pk, pass.clone()))));

        let doc = format!(
            "defaults:\n  user_payer: {payer}\naccess_passes:\n  - client_ip: {IP}\n    multicast:\n      subscribe: [g1]\n"
        );
        let mut file = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut file, doc.as_bytes()).unwrap();
        (client, payer, file, pass_pk)
    }

    #[test]
    fn a_publisher_revoke_names_the_pass_the_plan_read() {
        let (mut client, payer, file, pass_pk) = fixture_with_pass(true, true, true);
        client
            .expect_remove_multicastgroup_pub_allowlist()
            .with(mockall::predicate::eq(
                RemoveMulticastGroupPubAllowlistCommand {
                    pubkey_or_code: "g1".to_string(),
                    client_ip: IP,
                    user_payer: payer,
                    access_pass: Some(pass_pk),
                },
            ))
            .times(1)
            .returning(move |_| Ok(signature()));

        let mut out = Vec::new();
        let mut input = Cursor::new(Vec::new());
        let res = block_on(
            ApplyAccessPassCliCommand {
                file: file.path().to_path_buf(),
                dry_run: false,
                auto_approve: true,
                allow_blocked: false,
                verbose: false,
                json: true,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut out,
                &mut input,
            ),
        );

        assert!(res.is_ok(), "{res:?}");
    }

    #[test]
    fn applies_the_missing_grant_after_confirmation() {
        let (mut client, _payer, file) = fixture(false);
        client
            .expect_add_multicastgroup_sub_allowlist()
            .times(1)
            .returning(move |_| Ok(signature()));

        let mut out = Vec::new();
        let mut input = Cursor::new(b"y\n".to_vec());
        let res = block_on(
            ApplyAccessPassCliCommand {
                file: file.path().to_path_buf(),
                dry_run: false,
                auto_approve: false,
                allow_blocked: false,
                verbose: false,
                json: false,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut out,
                &mut input,
            ),
        );

        assert!(res.is_ok(), "{res:?}");
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("+ subscriber  g1"), "{text}");
        assert!(
            text.contains("Do you want to perform these actions?"),
            "{text}"
        );
        assert!(
            text.contains("Apply complete! 1 applied, 0 failed."),
            "{text}"
        );
    }

    #[test]
    fn answering_no_sends_nothing() {
        let (mut client, _payer, file) = fixture(false);
        // No expectation set for the write: mockall fails the test if it is called at all.
        client.expect_add_multicastgroup_sub_allowlist().never();

        let mut out = Vec::new();
        let mut input = Cursor::new(b"n\n".to_vec());
        let res = block_on(
            ApplyAccessPassCliCommand {
                file: file.path().to_path_buf(),
                dry_run: false,
                auto_approve: false,
                allow_blocked: false,
                verbose: false,
                json: false,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut out,
                &mut input,
            ),
        );

        assert!(res.is_ok(), "{res:?}");
        assert!(String::from_utf8(out).unwrap().contains("Aborted."));
    }

    #[test]
    fn dry_run_shows_the_plan_and_sends_nothing() {
        let (mut client, _payer, file) = fixture(false);
        client.expect_add_multicastgroup_sub_allowlist().never();

        let mut out = Vec::new();
        let mut input = Cursor::new(Vec::new());
        let res = block_on(
            ApplyAccessPassCliCommand {
                file: file.path().to_path_buf(),
                dry_run: true,
                auto_approve: false,
                allow_blocked: false,
                verbose: false,
                json: false,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut out,
                &mut input,
            ),
        );

        assert!(res.is_ok(), "{res:?}");
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("+ subscriber  g1"), "{text}");
        assert!(text.contains("[dry-run] nothing was sent."), "{text}");
    }

    #[test]
    fn a_second_run_is_a_no_op_and_reports_unchanged() {
        // The pass already grants g1, which is what a re-run of a converged document looks like.
        let (mut client, _payer, file) = fixture(true);
        client.expect_add_multicastgroup_sub_allowlist().never();

        let mut out = Vec::new();
        let mut input = Cursor::new(Vec::new());
        let res = block_on(
            ApplyAccessPassCliCommand {
                file: file.path().to_path_buf(),
                dry_run: false,
                auto_approve: true,
                allow_blocked: false,
                verbose: false,
                json: true,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut out,
                &mut input,
            ),
        );

        assert!(res.is_ok(), "{res:?}");
        let json: serde_json::Value =
            serde_json::from_slice(&out).expect("stdout must be exactly one JSON object");
        assert_eq!(json["changed"], false);
        assert_eq!(json["counts"]["applied"], 0);
        assert_eq!(json["counts"]["satisfied"], 1);
    }

    #[test]
    fn json_emits_one_object_with_changed_true_after_a_write() {
        let (mut client, _payer, file) = fixture(false);
        client
            .expect_add_multicastgroup_sub_allowlist()
            .times(1)
            .returning(move |_| Ok(signature()));

        let mut out = Vec::new();
        let mut input = Cursor::new(Vec::new());
        let res = block_on(
            ApplyAccessPassCliCommand {
                file: file.path().to_path_buf(),
                dry_run: false,
                auto_approve: true,
                allow_blocked: false,
                verbose: false,
                json: true,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut out,
                &mut input,
            ),
        );

        assert!(res.is_ok(), "{res:?}");
        let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(json["changed"], true);
        assert_eq!(json["counts"]["applied"], 1);
        assert_eq!(json["results"][0]["state"], "applied");
        assert_eq!(json["results"][0]["group"], "g1");
        assert_eq!(json["results"][0]["op"], "grant");
    }

    #[test]
    fn json_without_auto_approve_is_refused_rather_than_hanging() {
        let (client, _payer, file) = fixture(false);

        let mut out = Vec::new();
        let mut input = Cursor::new(Vec::new());
        let err = block_on(
            ApplyAccessPassCliCommand {
                file: file.path().to_path_buf(),
                dry_run: false,
                auto_approve: false,
                allow_blocked: false,
                verbose: false,
                json: true,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut out,
                &mut input,
            ),
        )
        .unwrap_err();

        assert!(err.to_string().contains("--auto-approve"), "{err}");
    }

    /// The IBRL write must address the pass that actually holds the grant and re-send every field
    /// `access-pass set` would otherwise clobber.
    #[test]
    fn setting_the_tenant_targets_the_stored_pass_and_preserves_the_rest() {
        use doublezero_sdk::commands::accesspass::set::SetAccessPassCommand;
        use doublezero_serviceability::state::{
            accesspass::{FeedSeat, ALLOW_MULTIPLE_IP},
            tenant::{Tenant, TenantBillingConfig, TenantPaymentStatus},
        };

        let mut client = create_test_client();
        let payer = Pubkey::new_unique();
        let tenant_pk = Pubkey::new_unique();
        let feed_key = Pubkey::new_unique();

        client.expect_get_payer().returning(move || payer);
        client.expect_check_requirements().returning(|_| Ok(()));
        client
            .expect_list_multicastgroup()
            .returning(|_| Ok(HashMap::new()));
        // The pass carries a feed seat, so the planner scans feeds to work out what they grant.
        client.expect_list_feed().returning(|_| Ok(HashMap::new()));
        client.expect_list_tenant().returning(move |_| {
            Ok(HashMap::from([(
                tenant_pk,
                Tenant {
                    account_type: AccountType::Tenant,
                    owner: Pubkey::new_unique(),
                    bump_seed: 0,
                    code: "solana".to_string(),
                    vrf_id: 100,
                    reference_count: 1,
                    administrators: vec![],
                    token_account: Pubkey::default(),
                    payment_status: TenantPaymentStatus::Paid,
                    metro_routing: false,
                    route_liveness: false,
                    billing: TenantBillingConfig::default(),
                    include_topologies: vec![],
                },
            )]))
        });

        // A shared EdgeSeat pass: stored at 0.0.0.0, allow_multiple_ip set, non-default caps, a
        // finite epoch, and a feed seat. Every one of those is a field `set` would reset.
        let seats = vec![FeedSeat {
            feed_key,
            max_users: 2,
            max_future_users: 2,
            current_users: 1,
            anniversary_day: 1,
            window_end: 0,
            terminates_at: 0,
        }];
        let stored = AccessPass {
            account_type: AccountType::AccessPass,
            bump_seed: 255,
            accesspass_type: AccessPassType::EdgeSeat(seats.clone()),
            client_ip: Ipv4Addr::UNSPECIFIED,
            user_payer: payer,
            last_access_epoch: 200,
            connection_count: 0,
            status: AccessPassStatus::Connected,
            mgroup_pub_allowlist: vec![],
            mgroup_sub_allowlist: vec![],
            tenant_allowlist: vec![],
            owner: Pubkey::new_unique(),
            flags: ALLOW_MULTIPLE_IP,
            unicast_user_count: 1,
            max_unicast_users: 3,
            public_multicast_user_count: 2,
            max_public_multicast_users: 5,
        };
        client
            .expect_resolve_accesspass()
            .returning(move |_| Ok(Some((Pubkey::new_unique(), stored.clone()))));

        client
            .expect_set_accesspass()
            .withf(move |cmd: &SetAccessPassCommand| {
                cmd.client_ip == Ipv4Addr::UNSPECIFIED           // the stored pass, not 203.0.113.10
                    && cmd.tenant == tenant_pk
                    && cmd.last_access_epoch == u64::MAX        // a declared ibrl pins the epoch
                    && cmd.allow_multiple_ip
                    && cmd.max_unicast_users == 3
                    && cmd.max_public_multicast_users == 5
                    && matches!(cmd.accesspass_type, AccessPassType::EdgeSeat(_))
            })
            .times(1)
            .returning(move |_| Ok(signature()));

        let doc = format!(
            "access_passes:\n  - client_ip: {IP}\n    user_payer: {payer}\n    ibrl: solana\n"
        );
        let mut file = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut file, doc.as_bytes()).unwrap();

        let mut out = Vec::new();
        let mut input = Cursor::new(Vec::new());
        let res = block_on(
            ApplyAccessPassCliCommand {
                file: file.path().to_path_buf(),
                dry_run: false,
                auto_approve: true,
                allow_blocked: false,
                verbose: false,
                json: false,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut out,
                &mut input,
            ),
        );

        assert!(res.is_ok(), "{res:?}");
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("+ ibrl        solana"), "{text}");
        assert!(
            text.contains("Apply complete! 1 applied, 0 failed."),
            "{text}"
        );
    }

    #[test]
    fn a_failed_write_is_reported_and_exits_non_zero() {
        let (mut client, _payer, file) = fixture(false);
        client
            .expect_add_multicastgroup_sub_allowlist()
            .returning(|_| Err(eyre::eyre!("NotAllowed")));

        let mut out = Vec::new();
        let mut input = Cursor::new(Vec::new());
        let err = block_on(
            ApplyAccessPassCliCommand {
                file: file.path().to_path_buf(),
                dry_run: false,
                auto_approve: true,
                allow_blocked: false,
                verbose: false,
                json: false,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut out,
                &mut input,
            ),
        )
        .unwrap_err();

        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("NotAllowed"), "{text}");
        assert!(text.contains("0 applied, 1 failed"), "{text}");
        assert!(err.to_string().contains("1 of 1"), "{err}");
    }

    /// A preview writes nothing, so it must work for the operator most likely to run one: no
    /// keypair, no credits. The fixture sets no `check_requirements` expectation, so mockall
    /// fails this test if the command asks.
    #[test]
    fn dry_run_needs_no_keypair_or_balance() {
        let (mut client, _payer, file) = fixture_with(false, false);
        client.expect_add_multicastgroup_sub_allowlist().never();

        let mut out = Vec::new();
        let mut input = Cursor::new(Vec::new());
        let res = block_on(
            ApplyAccessPassCliCommand {
                file: file.path().to_path_buf(),
                dry_run: true,
                auto_approve: false,
                allow_blocked: false,
                verbose: false,
                json: false,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut out,
                &mut input,
            ),
        );

        assert!(res.is_ok(), "{res:?}");
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("+ subscriber  g1"), "{text}");
        assert!(text.contains("[dry-run] nothing was sent."), "{text}");
    }

    /// What a configuration-management driver reads `apply --dry-run --json` for is drift, and
    /// nothing else in the object answers that question: the run wrote nothing either way, so
    /// `changed` has to describe the plan rather than the (empty) results.
    #[test]
    fn dry_run_json_reports_changed_from_the_plan() {
        let (mut client, _payer, file) = fixture(false);
        client.expect_add_multicastgroup_sub_allowlist().never();

        let mut out = Vec::new();
        let mut input = Cursor::new(Vec::new());
        let res = block_on(
            ApplyAccessPassCliCommand {
                file: file.path().to_path_buf(),
                dry_run: true,
                auto_approve: false,
                allow_blocked: false,
                verbose: false,
                json: true,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut out,
                &mut input,
            ),
        );

        assert!(res.is_ok(), "{res:?}");
        let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(json["changed"], true);
        assert_eq!(json["counts"]["applied"], 0);
        assert_eq!(json["plan"]["changes"][0]["group"], "g1");
    }

    /// A converged document is still not a change, dry run or not.
    #[test]
    fn dry_run_json_reports_unchanged_for_a_converged_document() {
        let (client, _payer, file) = fixture(true);

        let mut out = Vec::new();
        let mut input = Cursor::new(Vec::new());
        let res = block_on(
            ApplyAccessPassCliCommand {
                file: file.path().to_path_buf(),
                dry_run: true,
                auto_approve: false,
                allow_blocked: false,
                verbose: false,
                json: true,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut out,
                &mut input,
            ),
        );

        assert!(res.is_ok(), "{res:?}");
        let json: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(json["changed"], false);
    }

    /// The denominator counts both kinds of write. An IBRL-only run that failed used to report
    /// "1 of 0 allowlist changes failed", because only the allowlist results were counted.
    #[test]
    fn a_failed_ibrl_write_is_counted_in_the_total() {
        use doublezero_serviceability::state::tenant::{
            Tenant, TenantBillingConfig, TenantPaymentStatus,
        };

        let mut client = create_test_client();
        let payer = Pubkey::new_unique();
        let tenant_pk = Pubkey::new_unique();

        client.expect_get_payer().returning(move || payer);
        client.expect_check_requirements().returning(|_| Ok(()));
        client
            .expect_list_multicastgroup()
            .returning(|_| Ok(HashMap::new()));
        client.expect_list_tenant().returning(move |_| {
            Ok(HashMap::from([(
                tenant_pk,
                Tenant {
                    account_type: AccountType::Tenant,
                    owner: Pubkey::new_unique(),
                    bump_seed: 0,
                    code: "solana".to_string(),
                    vrf_id: 100,
                    reference_count: 1,
                    administrators: vec![],
                    token_account: Pubkey::default(),
                    payment_status: TenantPaymentStatus::Paid,
                    metro_routing: false,
                    route_liveness: false,
                    billing: TenantBillingConfig::default(),
                    include_topologies: vec![],
                },
            )]))
        });

        let pass = AccessPass {
            account_type: AccountType::AccessPass,
            bump_seed: 255,
            accesspass_type: AccessPassType::Prepaid,
            client_ip: IP,
            user_payer: payer,
            last_access_epoch: u64::MAX,
            connection_count: 0,
            status: AccessPassStatus::Connected,
            mgroup_pub_allowlist: vec![],
            mgroup_sub_allowlist: vec![],
            tenant_allowlist: vec![],
            owner: Pubkey::new_unique(),
            flags: 0,
            unicast_user_count: 0,
            max_unicast_users: 1,
            public_multicast_user_count: 0,
            max_public_multicast_users: 1,
        };
        client
            .expect_resolve_accesspass()
            .returning(move |_| Ok(Some((Pubkey::new_unique(), pass.clone()))));
        client
            .expect_set_accesspass()
            .returning(|_| Err(eyre::eyre!("NotAllowed")));

        let doc = format!(
            "access_passes:\n  - client_ip: {IP}\n    user_payer: {payer}\n    ibrl: solana\n"
        );
        let mut file = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut file, doc.as_bytes()).unwrap();

        let mut out = Vec::new();
        let mut input = Cursor::new(Vec::new());
        let err = block_on(
            ApplyAccessPassCliCommand {
                file: file.path().to_path_buf(),
                dry_run: false,
                auto_approve: true,
                allow_blocked: false,
                verbose: false,
                json: false,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut out,
                &mut input,
            ),
        )
        .unwrap_err();

        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("0 applied, 1 failed"), "{text}");
        assert!(err.to_string().contains("1 of 1 changes failed"), "{err}");
    }

    /// Build a client holding one pass that carries `tenant_pk` and the given epoch. The
    /// document omits `ibrl`, so the plan is "clear the tenant". The current epoch is 10, from
    /// `create_test_client`; mockall honors the first expectation, so it cannot be overridden
    /// here, and the epochs below are chosen relative to it.
    #[cfg(test)]
    fn clearing_tenant_client(
        stored_epoch: u64,
    ) -> (
        crate::doublezerocommand::MockCliCommand,
        Pubkey,
        tempfile::NamedTempFile,
    ) {
        use doublezero_serviceability::state::tenant::{
            Tenant, TenantBillingConfig, TenantPaymentStatus,
        };

        let mut client = create_test_client();
        let payer = Pubkey::new_unique();
        let tenant_pk = Pubkey::new_unique();

        client.expect_get_payer().returning(move || payer);
        client.expect_check_requirements().returning(|_| Ok(()));
        client
            .expect_list_multicastgroup()
            .returning(|_| Ok(HashMap::new()));
        client.expect_list_tenant().returning(move |_| {
            Ok(HashMap::from([(
                tenant_pk,
                Tenant {
                    account_type: AccountType::Tenant,
                    owner: Pubkey::new_unique(),
                    bump_seed: 0,
                    code: "solana".to_string(),
                    vrf_id: 100,
                    reference_count: 1,
                    administrators: vec![],
                    token_account: Pubkey::default(),
                    payment_status: TenantPaymentStatus::Paid,
                    metro_routing: false,
                    route_liveness: false,
                    billing: TenantBillingConfig::default(),
                    include_topologies: vec![],
                },
            )]))
        });

        let stored = AccessPass {
            account_type: AccountType::AccessPass,
            bump_seed: 255,
            accesspass_type: AccessPassType::Prepaid,
            client_ip: IP,
            user_payer: payer,
            last_access_epoch: stored_epoch,
            connection_count: 0,
            status: AccessPassStatus::Connected,
            mgroup_pub_allowlist: vec![],
            mgroup_sub_allowlist: vec![],
            tenant_allowlist: vec![tenant_pk],
            owner: Pubkey::new_unique(),
            flags: 0,
            unicast_user_count: 0,
            max_unicast_users: 1,
            public_multicast_user_count: 0,
            max_public_multicast_users: 1,
        };
        client
            .expect_resolve_accesspass()
            .returning(move |_| Ok(Some((Pubkey::new_unique(), stored.clone()))));

        // No `ibrl` key: the declared state is "no tenant".
        let doc = format!("access_passes:\n  - client_ip: {IP}\n    user_payer: {payer}\n");
        let mut file = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut file, doc.as_bytes()).unwrap();
        (client, payer, file)
    }

    fn run_apply(
        client: &crate::doublezerocommand::MockCliCommand,
        file: &tempfile::NamedTempFile,
        allow_blocked: bool,
    ) -> (String, eyre::Result<()>) {
        let mut out = Vec::new();
        let mut input = Cursor::new(Vec::new());
        let res = block_on(
            ApplyAccessPassCliCommand {
                file: file.path().to_path_buf(),
                dry_run: false,
                auto_approve: true,
                allow_blocked,
                verbose: false,
                json: false,
            }
            .execute(
                &cli_context_default_for_tests(),
                client,
                &mut out,
                &mut input,
            ),
        );
        (String::from_utf8(out).unwrap(), res)
    }

    /// Re-sending an elapsed epoch is rejected by `SetAccessPassCommand`'s own guard, which made
    /// IBRL impossible to revoke from an expired pass — the run failed on a value the operator
    /// never mentioned, on a write meant to take a grant away.
    #[test]
    fn clearing_a_tenant_on_an_expired_pass_sends_epoch_zero() {
        use doublezero_sdk::commands::accesspass::set::SetAccessPassCommand;

        let (mut client, _payer, file) = clearing_tenant_client(5); // elapsed: current epoch is 10
        client
            .expect_set_accesspass()
            .withf(|cmd: &SetAccessPassCommand| {
                cmd.tenant == Pubkey::default() && cmd.last_access_epoch == 0
            })
            .times(1)
            .returning(move |_| Ok(signature()));

        let (text, res) = run_apply(&client, &file, false);
        assert!(res.is_ok(), "{:?}", res.unwrap_err());
        assert!(text.contains("1 applied, 0 failed"), "{text}");
    }

    /// The clamp is narrow: an epoch still in the future is preserved, because zeroing it would
    /// revoke unicast access the document never asked to remove.
    #[test]
    fn clearing_a_tenant_preserves_an_epoch_still_in_the_future() {
        use doublezero_sdk::commands::accesspass::set::SetAccessPassCommand;

        let (mut client, _payer, file) = clearing_tenant_client(500); // still ahead of epoch 10
        client
            .expect_set_accesspass()
            .withf(|cmd: &SetAccessPassCommand| {
                cmd.tenant == Pubkey::default() && cmd.last_access_epoch == 500
            })
            .times(1)
            .returning(move |_| Ok(signature()));

        let (_text, res) = run_apply(&client, &file, false);
        assert!(res.is_ok(), "{:?}", res.unwrap_err());
    }

    /// `terraform apply` refuses a plan it cannot fully make rather than converging the valid
    /// subset, and the exit code has to mean one thing to a CI job.
    #[test]
    fn a_blocked_plan_is_refused_before_anything_is_sent() {
        let mut client = create_test_client();
        let payer = Pubkey::new_unique();
        client.expect_get_payer().returning(move || payer);
        client.expect_check_requirements().returning(|_| Ok(()));
        client
            .expect_list_multicastgroup()
            .returning(|_| Ok(HashMap::new()));
        // No pass at this PDA, so the entry is blocked.
        client.expect_resolve_accesspass().returning(|_| Ok(None));
        // Any write at all is a failure of this test: mockall panics on an unexpected call.

        // No `ibrl`: a missing pass is blocked either way, and declaring a tenant would make
        // the planner read the tenant list.
        let doc = format!("access_passes:\n  - client_ip: {IP}\n    user_payer: {payer}\n");
        let mut file = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut file, doc.as_bytes()).unwrap();

        let (text, res) = run_apply(&client, &file, false);
        let err = res.unwrap_err();
        assert!(err.to_string().contains("nothing was sent"), "{err}");
        assert!(err.to_string().contains("--allow-blocked"), "{err}");
        // The blocked item is still shown; the refusal is added to the output, not substituted.
        assert!(text.contains("no access pass"), "{text}");
    }

    /// The escape hatch: an operator who genuinely wants the valid subset says so, and the run
    /// still exits non-zero because the document was not fully reconciled.
    #[test]
    fn allow_blocked_applies_the_valid_subset_and_still_exits_non_zero() {
        use doublezero_sdk::commands::multicastgroup::allowlist::subscriber::add::AddMulticastGroupSubAllowlistCommand;

        let mut client = create_test_client();
        let payer = Pubkey::new_unique();
        let group_pk = Pubkey::new_unique();
        const MISSING: Ipv4Addr = Ipv4Addr::new(203, 0, 113, 99);

        client.expect_get_payer().returning(move || payer);
        client.expect_check_requirements().returning(|_| Ok(()));
        client.expect_list_multicastgroup().returning(move |_| {
            Ok(HashMap::from([(
                group_pk,
                MulticastGroup {
                    account_type: AccountType::MulticastGroup,
                    index: 1,
                    bump_seed: 1,
                    owner: Pubkey::new_unique(),
                    tenant_pk: Pubkey::default(),
                    multicast_ip: [239, 0, 0, 1].into(),
                    max_bandwidth: 1_000_000_000,
                    status: MulticastGroupStatus::Activated,
                    code: "g1".to_string(),
                    publisher_count: 0,
                    subscriber_count: 0,
                    bond_ref: Pubkey::default(),
                    private: false,
                    max_publishers: 0,
                    max_subscribers: 0,
                    feed_count: 0,
                    autosubscribe: 0,
                },
            )]))
        });

        let pass = AccessPass {
            account_type: AccountType::AccessPass,
            bump_seed: 255,
            accesspass_type: AccessPassType::Prepaid,
            client_ip: IP,
            user_payer: payer,
            last_access_epoch: u64::MAX,
            connection_count: 0,
            status: AccessPassStatus::Connected,
            mgroup_pub_allowlist: vec![],
            mgroup_sub_allowlist: vec![],
            tenant_allowlist: vec![],
            owner: Pubkey::new_unique(),
            flags: 0,
            unicast_user_count: 0,
            max_unicast_users: 1,
            public_multicast_user_count: 0,
            max_public_multicast_users: 1,
        };
        // One entry has a pass, the other does not and is therefore blocked.
        client.expect_resolve_accesspass().returning(move |cmd| {
            if cmd.client_ip == IP {
                Ok(Some((Pubkey::new_unique(), pass.clone())))
            } else {
                Ok(None)
            }
        });
        client
            .expect_add_multicastgroup_sub_allowlist()
            .withf(|cmd: &AddMulticastGroupSubAllowlistCommand| cmd.client_ip == IP)
            .times(1)
            .returning(move |_| Ok(signature()));

        let doc = format!(
            "defaults:\n  user_payer: {payer}\naccess_passes:\n  - client_ip: {IP}\n    multicast:\n      subscribe: [g1]\n  - client_ip: {MISSING}\n    multicast:\n      subscribe: [g1]\n"
        );
        let mut file = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut file, doc.as_bytes()).unwrap();

        let (text, res) = run_apply(&client, &file, true);
        assert!(text.contains("1 applied, 0 failed"), "{text}");
        let err = res.unwrap_err();
        assert!(err.to_string().contains("could not be reconciled"), "{err}");
    }
}
