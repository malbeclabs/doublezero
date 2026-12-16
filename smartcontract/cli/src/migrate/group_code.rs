use crate::{
    doublezerocommand::CliCommand,
    requirements::{CHECK_BALANCE, CHECK_ID_JSON},
};
use clap::Args;
use doublezero_cli_core::CliContext;
use doublezero_program_common::validate_account_code;
use doublezero_sdk::commands::multicastgroup::{
    list::ListMulticastGroupCommand, update::UpdateMulticastGroupCommand,
};
use doublezero_serviceability::{
    pda::get_index_pda,
    seeds::SEED_MULTICAST_GROUP,
    state::{accounttype::AccountType, index::Index},
};
use solana_client::{
    rpc_config::RpcProgramAccountsConfig,
    rpc_filter::{Memcmp, MemcmpEncodedBytes, RpcFilterType},
};
use solana_sdk::pubkey::{Pubkey, MAX_SEED_LEN};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufRead, Write},
};
use tabled::{settings::Style, Table, Tabled};

/// The most accounts one `getMultipleAccounts` call returns.
const MAX_ACCOUNTS_PER_READ: usize = 100;
/// Where an Index account stores the type of the account it names: after its own type and `pk`.
const INDEX_ENTITY_TYPE_OFFSET: usize = 1 + 32;

#[derive(Args, Debug)]
pub struct GroupCodeMigrateCliCommand {
    /// Claim without asking for confirmation
    #[arg(short, long, default_value_t = false)]
    pub yes: bool,
    /// Print the codes to claim and the codes that cannot be claimed, and change nothing
    #[arg(long, default_value_t = false)]
    pub dry_run: bool,
}

#[derive(Tabled)]
struct CodeClaim {
    code: String,
    group: Pubkey,
}

#[derive(Tabled)]
struct CodeProblem {
    code: String,
    groups: String,
    problem: String,
}

impl GroupCodeMigrateCliCommand {
    pub async fn execute<C: CliCommand, W: Write, R: BufRead>(
        self,
        _ctx: &CliContext,
        client: &C,
        out: &mut W,
        input: &mut R,
    ) -> eyre::Result<()> {
        client.check_requirements(CHECK_ID_JSON | CHECK_BALANCE)?;

        let program_id = client.get_program_id();
        let claims = scan_claims(client, &program_id)?;
        // Group codes are unique without ASCII case, so one Index account serves every spelling.
        let mut by_code: BTreeMap<String, Vec<(Pubkey, String)>> = BTreeMap::new();
        for (pubkey, group) in client.list_multicastgroup(ListMulticastGroupCommand)? {
            by_code
                .entry(group.code.to_ascii_lowercase())
                .or_default()
                .push((pubkey, group.code));
        }
        // A claim can outlive every group with its code: an older client deletes or renames a
        // group without giving the code back. Walk the claimed codes as well as the used ones.
        let keys: BTreeSet<&String> = by_code.keys().chain(claims.keys()).collect();

        let mut to_claim = Vec::new();
        let mut problems = Vec::new();
        for key in keys {
            let mut groups = by_code.get(key).cloned().unwrap_or_default();
            groups.sort();
            let code = groups
                .first()
                .map_or_else(|| key.clone(), |(_, code)| code.clone());
            let pubkeys: Vec<Pubkey> = groups.iter().map(|(pubkey, _)| *pubkey).collect();
            let problem = match (claims.get(key), pubkeys.as_slice()) {
                // The program refuses such a code now, and it has no Index account.
                _ if key.len() > MAX_SEED_LEN => format!(
                    "the code is longer than {MAX_SEED_LEN} bytes, so no group can claim it"
                ),
                // The program refuses an update to such a code, so it cannot claim it.
                _ if validate_account_code(&code).is_err() => {
                    "the code has a character that a code cannot hold, so no group can claim it"
                        .to_string()
                }
                (Some(holder), [group]) if holder == group => continue,
                (None, [group]) => {
                    to_claim.push(CodeClaim {
                        code,
                        group: *group,
                    });
                    continue;
                }
                (Some(holder), _) if pubkeys.contains(holder) => format!(
                    "{} groups use the code, and {holder} holds the claim",
                    pubkeys.len()
                ),
                (Some(holder), _) => {
                    format!("the claim names {holder}, which does not use the code")
                }
                (None, _) => format!(
                    "{} groups use the code, so no group can claim it",
                    pubkeys.len()
                ),
            };
            problems.push(CodeProblem {
                code,
                groups: pubkeys
                    .iter()
                    .map(Pubkey::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
                problem,
            });
        }

        if !problems.is_empty() {
            writeln!(
                out,
                "{} group code(s) need an admin. Rename the groups or delete the Index account, then run this command again:",
                problems.len()
            )?;
            writeln!(
                out,
                "{}",
                Table::new(&problems).with(Style::psql().remove_horizontals())
            )?;
        }
        if to_claim.is_empty() {
            writeln!(out, "No group code is left to claim.")?;
            return Ok(());
        }
        writeln!(out, "{} group code(s) to claim:", to_claim.len())?;
        writeln!(
            out,
            "{}",
            Table::new(&to_claim).with(Style::psql().remove_horizontals())
        )?;
        if self.dry_run {
            return Ok(());
        }
        if !self.yes {
            write!(out, "Claim {} group code(s)? [y/N]: ", to_claim.len())?;
            out.flush()?;
            let mut answer = String::new();
            input.read_line(&mut answer)?;
            if !answer.trim().eq_ignore_ascii_case("y") {
                writeln!(out)?;
                eyre::bail!("the answer was not y, so nothing was changed");
            }
        }

        // An update to the group's own code claims the code when it has no claim yet. The update
        // pins the code read above, so the program refuses it when someone renamed the group since:
        // otherwise the claim would name a code the group no longer has.
        let mut failed = Vec::new();
        for claim in &to_claim {
            match client.update_multicastgroup(UpdateMulticastGroupCommand {
                pubkey: claim.group,
                code: Some(claim.code.clone()),
                expected_code: Some(claim.code.clone()),
                builder_bond: None,
                multicast_ip: None,
                max_bandwidth: None,
                publisher_count: None,
                subscriber_count: None,
                owner: None,
                private: None,
                max_publishers: None,
                max_subscribers: None,
                feed_count: None,
                expected_private_caps_hash: None,
                autosubscribe: None,
            }) {
                Ok(signature) => writeln!(out, "{}: Signature: {signature}", claim.code)?,
                Err(err) => {
                    writeln!(out, "{}: {err}", claim.code)?;
                    failed.push(claim.code.clone());
                }
            }
        }
        if !failed.is_empty() {
            eyre::bail!(
                "{} group code(s) were not claimed: {}",
                failed.len(),
                failed.join(", ")
            );
        }

        // A program from before admin groups claimed their codes accepts the update and claims
        // nothing, so read each claim back.
        let indexes: Vec<Pubkey> = to_claim
            .iter()
            .map(|claim| get_index_pda(&program_id, SEED_MULTICAST_GROUP, &claim.code).0)
            .collect();
        for (chunk, keys) in to_claim
            .chunks(MAX_ACCOUNTS_PER_READ)
            .zip(indexes.chunks(MAX_ACCOUNTS_PER_READ))
        {
            for (claim, account) in chunk
                .iter()
                .zip(client.get_multiple_accounts(keys.to_vec())?)
            {
                let holder = match account {
                    Some(account) if account.owner == program_id && !account.data.is_empty() => {
                        Some(Index::try_from(&account.data[..])?.pk)
                    }
                    _ => None,
                };
                if holder != Some(claim.group) {
                    eyre::bail!(
                        "group code {} has no claim for group {}. Upgrade the program, then run this command again",
                        claim.code,
                        claim.group
                    );
                }
            }
        }
        Ok(())
    }
}

/// Read every group code claim, keyed by the code in ASCII lowercase. The value is the group the
/// claim names.
fn scan_claims<C: CliCommand>(
    client: &C,
    program_id: &Pubkey,
) -> eyre::Result<BTreeMap<String, Pubkey>> {
    let config = RpcProgramAccountsConfig {
        filters: Some(vec![
            RpcFilterType::Memcmp(Memcmp::new(
                0,
                MemcmpEncodedBytes::Bytes(vec![AccountType::Index as u8]),
            )),
            RpcFilterType::Memcmp(Memcmp::new(
                INDEX_ENTITY_TYPE_OFFSET,
                MemcmpEncodedBytes::Bytes(vec![AccountType::MulticastGroup as u8]),
            )),
        ]),
        ..Default::default()
    };
    let mut claims = BTreeMap::new();
    for (pubkey, account) in client.get_program_accounts(program_id, config)? {
        let index = Index::try_from(&account.data[..])?;
        // Only the account at the address of its code is a code claim. An admin can create other
        // Index accounts that name a group.
        if get_index_pda(program_id, SEED_MULTICAST_GROUP, &index.key).0 == pubkey {
            claims.insert(index.key.to_ascii_lowercase(), index.pk);
        }
    }
    Ok(claims)
}

#[cfg(test)]
mod tests {
    use super::GroupCodeMigrateCliCommand;
    use crate::{doublezerocommand::CliCommand, tests::utils::create_test_client};
    use doublezero_cli_core::testing::{block_on, cli_context_default_for_tests};
    use doublezero_sdk::{
        commands::multicastgroup::update::UpdateMulticastGroupCommand, AccountType, MulticastGroup,
    };
    use doublezero_serviceability::{
        pda::get_index_pda, seeds::SEED_MULTICAST_GROUP, state::index::Index,
    };
    use mockall::predicate;
    use solana_sdk::{account::Account, pubkey::Pubkey, signature::Signature};
    use std::collections::HashMap;

    type MockClient = crate::doublezerocommand::MockCliCommand;

    fn group(code: &str) -> MulticastGroup {
        MulticastGroup {
            account_type: AccountType::MulticastGroup,
            code: code.to_string(),
            ..Default::default()
        }
    }

    fn claim(program_id: Pubkey, holder: Pubkey, code: &str) -> Account {
        Account {
            lamports: 1,
            data: borsh::to_vec(&Index {
                account_type: AccountType::Index,
                pk: holder,
                entity_account_type: AccountType::MulticastGroup,
                key: code.to_ascii_lowercase(),
                bump_seed: 255,
            })
            .unwrap(),
            owner: program_id,
            ..Account::default()
        }
    }

    fn claim_entry(program_id: Pubkey, holder: Pubkey, code: &str) -> (Pubkey, Account) {
        (
            get_index_pda(&program_id, SEED_MULTICAST_GROUP, code).0,
            claim(program_id, holder, code),
        )
    }

    fn claim_update(group: Pubkey, code: &str) -> UpdateMulticastGroupCommand {
        UpdateMulticastGroupCommand {
            pubkey: group,
            code: Some(code.to_string()),
            expected_code: Some(code.to_string()),
            builder_bond: None,
            multicast_ip: None,
            max_bandwidth: None,
            publisher_count: None,
            subscriber_count: None,
            owner: None,
            private: None,
            max_publishers: None,
            max_subscribers: None,
            feed_count: None,
            expected_private_caps_hash: None,
            autosubscribe: None,
        }
    }

    /// Five groups and three claims:
    /// - `mg-ams` has no claim, so the migration claims it.
    /// - `mg-fra` holds its claim, so the migration skips it.
    /// - `Dup` and `dup` share a code with no claim.
    /// - `mg-lon` is claimed for a group that does not exist.
    /// - `alpha` is claimed for `mg-fra`, and no group uses that code: an older client renamed
    ///   the group without giving the code back.
    /// - A group with a 33-byte code, which no group can claim.
    /// - A group whose code has a space, which the program refuses in an update.
    fn fixture(ams_claimed_after: bool) -> (MockClient, Pubkey) {
        let mut client = create_test_client();
        let program_id = client.get_program_id();
        let [ams, fra, dup_a, dup_b, lon] = [(); 5].map(|_| Pubkey::new_unique());
        client.expect_check_requirements().returning(|_| Ok(()));
        client.expect_list_multicastgroup().returning(move |_| {
            Ok(HashMap::from([
                (ams, group("mg-ams")),
                (fra, group("mg-fra")),
                (dup_a, group("Dup")),
                (dup_b, group("dup")),
                (lon, group("mg-lon")),
                (Pubkey::new_unique(), group(&"x".repeat(33))),
                (Pubkey::new_unique(), group("my group")),
            ]))
        });
        client.expect_get_program_accounts().returning(move |_, _| {
            Ok(vec![
                claim_entry(program_id, fra, "mg-fra"),
                claim_entry(program_id, Pubkey::new_unique(), "mg-lon"),
                claim_entry(program_id, fra, "alpha"),
                // An Index account that names a group at another address is not a code claim.
                (Pubkey::new_unique(), claim(program_id, ams, "mg-ams")),
            ])
        });
        client
            .expect_get_multiple_accounts()
            .returning(move |keys| {
                Ok(keys
                    .iter()
                    .map(|key| {
                        (*key == get_index_pda(&program_id, SEED_MULTICAST_GROUP, "mg-ams").0
                            && ams_claimed_after)
                            .then(|| claim(program_id, ams, "mg-ams"))
                    })
                    .collect())
            });
        (client, ams)
    }

    fn run(
        client: &MockClient,
        cmd: GroupCodeMigrateCliCommand,
        input: &str,
    ) -> (eyre::Result<()>, String) {
        let mut output = Vec::new();
        let res = block_on(cmd.execute(
            &cli_context_default_for_tests(),
            client,
            &mut output,
            &mut input.as_bytes(),
        ));
        (res, String::from_utf8(output).unwrap())
    }

    #[test]
    fn test_cli_migrate_group_code_claims_and_reports() {
        let (mut client, ams) = fixture(true);
        client
            .expect_update_multicastgroup()
            .with(predicate::eq(claim_update(ams, "mg-ams")))
            .times(1)
            .returning(|_| Ok(Signature::new_unique()));

        let (res, output) = run(
            &client,
            GroupCodeMigrateCliCommand {
                yes: true,
                dry_run: false,
            },
            "",
        );

        assert!(res.is_ok(), "{res:?}\n{output}");
        assert!(output.contains("5 group code(s) need an admin"), "{output}");
        assert!(
            output.contains("the code has a character that a code cannot hold"),
            "{output}"
        );
        assert!(output.contains("my group"), "{output}");
        assert!(
            output.contains("the code is longer than 32 bytes, so no group can claim it"),
            "{output}"
        );
        assert!(
            output.contains("2 groups use the code, so no group can claim it"),
            "{output}"
        );
        assert!(output.contains("mg-lon"), "{output}");
        assert!(output.contains(" alpha "), "{output}");
        assert_eq!(output.matches("which does not use the code").count(), 2);
        assert!(output.contains("1 group code(s) to claim"), "{output}");
        assert!(!output.contains("mg-fra"), "{output}");
    }

    #[test]
    fn test_cli_migrate_group_code_dry_run_changes_nothing() {
        let (mut client, _) = fixture(false);
        client.expect_update_multicastgroup().times(0);

        let (res, output) = run(
            &client,
            GroupCodeMigrateCliCommand {
                yes: false,
                dry_run: true,
            },
            "",
        );

        assert!(res.is_ok(), "{res:?}");
        assert!(output.contains("mg-ams"), "{output}");
    }

    #[test]
    fn test_cli_migrate_group_code_refuses_an_answer_other_than_y() {
        let (mut client, _) = fixture(false);
        client.expect_update_multicastgroup().times(0);

        let (res, _) = run(
            &client,
            GroupCodeMigrateCliCommand {
                yes: false,
                dry_run: false,
            },
            "n\n",
        );

        assert_eq!(
            res.unwrap_err().to_string(),
            "the answer was not y, so nothing was changed"
        );
    }

    #[test]
    fn test_cli_migrate_group_code_reports_a_failed_claim_and_goes_on() {
        let (mut client, _) = fixture(false);
        client
            .expect_update_multicastgroup()
            .returning(|_| Err(eyre::eyre!("account already in use")));

        let (res, output) = run(
            &client,
            GroupCodeMigrateCliCommand {
                yes: true,
                dry_run: false,
            },
            "",
        );

        assert_eq!(
            res.unwrap_err().to_string(),
            "1 group code(s) were not claimed: mg-ams"
        );
        assert!(
            output.contains("mg-ams: account already in use"),
            "{output}"
        );
    }

    #[test]
    fn test_cli_migrate_group_code_fails_when_the_program_claims_nothing() {
        let (mut client, ams) = fixture(false);
        client
            .expect_update_multicastgroup()
            .returning(|_| Ok(Signature::new_unique()));

        let (res, _) = run(
            &client,
            GroupCodeMigrateCliCommand {
                yes: true,
                dry_run: false,
            },
            "",
        );

        assert_eq!(
            res.unwrap_err().to_string(),
            format!("group code mg-ams has no claim for group {ams}. Upgrade the program, then run this command again")
        );
    }
}
