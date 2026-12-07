use crate::{
    doublezerocommand::CliCommand,
    requirements::{CHECK_BALANCE, CHECK_ID_JSON},
};
use clap::Args;
use doublezero_cli_core::CliContext;
use doublezero_sdk::commands::feed::{list::ListFeedCommand, update::UpdateFeedCommand};
use doublezero_serviceability::{pda::get_feed_name_index_pda, state::index::Index};
use solana_sdk::pubkey::Pubkey;
use std::{
    collections::BTreeMap,
    io::{BufRead, Write},
};
use tabled::{settings::Style, Table, Tabled};

/// The most accounts one `getMultipleAccounts` call returns.
const MAX_ACCOUNTS_PER_READ: usize = 100;

#[derive(Args, Debug)]
pub struct FeedNameMigrateCliCommand {
    /// Claim without asking for confirmation
    #[arg(short, long, default_value_t = false)]
    pub yes: bool,
    /// Print the names to claim and the names that cannot be claimed, and change nothing
    #[arg(long, default_value_t = false)]
    pub dry_run: bool,
}

#[derive(Tabled)]
struct NameClaim {
    name: String,
    feed: Pubkey,
}

#[derive(Tabled)]
struct NameProblem {
    name: String,
    feeds: String,
    problem: String,
}

/// What one feed name needs: a claim for its one feed, or nothing, or a person to look at it.
enum Plan {
    Claimed,
    Claim(Pubkey),
    Problem(String),
}

impl FeedNameMigrateCliCommand {
    pub async fn execute<C: CliCommand, W: Write, R: BufRead>(
        self,
        _ctx: &CliContext,
        client: &C,
        out: &mut W,
        input: &mut R,
    ) -> eyre::Result<()> {
        client.check_requirements(CHECK_ID_JSON | CHECK_BALANCE)?;

        let program_id = client.get_program_id();
        let feeds = client.list_feed(ListFeedCommand)?;

        // Feed names are unique without ASCII case, so one Index account serves every spelling.
        let mut by_name: BTreeMap<String, Vec<(Pubkey, String)>> = BTreeMap::new();
        for (pubkey, feed) in &feeds {
            by_name
                .entry(feed.name.to_ascii_lowercase())
                .or_default()
                .push((*pubkey, feed.name.clone()));
        }
        let claims = read_claims(client, &program_id, by_name.keys())?;

        let mut to_claim = Vec::new();
        let mut problems = Vec::new();
        for (key, named) in &mut by_name {
            named.sort();
            let feed_keys: Vec<Pubkey> = named.iter().map(|(pubkey, _)| *pubkey).collect();
            match plan(&feed_keys, claims.get(key).copied().flatten()) {
                Plan::Claimed => {}
                Plan::Claim(pubkey) => to_claim.push(NameClaim {
                    name: named[0].1.clone(),
                    feed: pubkey,
                }),
                Plan::Problem(problem) => problems.push(NameProblem {
                    name: named[0].1.clone(),
                    feeds: feed_keys
                        .iter()
                        .map(Pubkey::to_string)
                        .collect::<Vec<_>>()
                        .join(", "),
                    problem,
                }),
            }
        }

        if !problems.is_empty() {
            writeln!(
                out,
                "{} feed name(s) cannot be claimed. Rename the feeds or delete the Index account, then run this command again:",
                problems.len()
            )?;
            writeln!(
                out,
                "{}",
                Table::new(&problems).with(Style::psql().remove_horizontals())
            )?;
        }
        if to_claim.is_empty() {
            writeln!(out, "Every other feed name is claimed.")?;
            return Ok(());
        }
        writeln!(out, "{} feed name(s) to claim:", to_claim.len())?;
        writeln!(
            out,
            "{}",
            Table::new(&to_claim).with(Style::psql().remove_horizontals())
        )?;
        if self.dry_run {
            return Ok(());
        }
        if !self.yes {
            write!(out, "Claim {} feed name(s)? [y/N]: ", to_claim.len())?;
            out.flush()?;
            let mut answer = String::new();
            input.read_line(&mut answer)?;
            if !answer.trim().eq_ignore_ascii_case("y") {
                writeln!(out)?;
                eyre::bail!("the answer was not y, so nothing was changed");
            }
        }

        // A rename to the feed's own name claims the name when it has no claim yet.
        let mut failed = Vec::new();
        for claim in &to_claim {
            match client.update_feed(UpdateFeedCommand {
                pubkeys: vec![claim.feed],
                name: Some(claim.name.clone()),
                groups: None,
                feed_chain: None,
            }) {
                Ok(signature) => writeln!(out, "{}: Signature: {signature}", claim.name)?,
                Err(err) => {
                    writeln!(out, "{}: {err}", claim.name)?;
                    failed.push(claim.name.clone());
                }
            }
        }
        if !failed.is_empty() {
            eyre::bail!(
                "{} feed name(s) were not claimed: {}",
                failed.len(),
                failed.join(", ")
            );
        }

        // A program from before feed name claims accepts the rename and claims nothing, so read
        // each claim back.
        let claimed = read_claims(
            client,
            &program_id,
            to_claim.iter().map(|claim| &claim.name),
        )?;
        for claim in &to_claim {
            let holder = claimed
                .get(&claim.name.to_ascii_lowercase())
                .copied()
                .flatten();
            if holder != Some(claim.feed) {
                eyre::bail!(
                    "feed name {} has no claim for feed {}. Upgrade the program, then run this command again",
                    claim.name,
                    claim.feed
                );
            }
        }

        Ok(())
    }
}

/// Decide what one feed name needs. `feeds` are the feeds that use the name, and `holder` is the
/// feed that its Index account names, if the account exists.
fn plan(feeds: &[Pubkey], holder: Option<Pubkey>) -> Plan {
    match (holder, feeds) {
        (Some(holder), _) if feeds.contains(&holder) && feeds.len() == 1 => Plan::Claimed,
        (Some(holder), _) if feeds.contains(&holder) => Plan::Problem(format!(
            "{} feeds use the name, and {holder} holds the claim",
            feeds.len()
        )),
        (Some(holder), _) => Plan::Problem(format!(
            "the claim names {holder}, which no longer uses the name"
        )),
        (None, [feed]) => Plan::Claim(*feed),
        (None, _) => Plan::Problem(format!(
            "{} feeds use the name, so no feed can claim it",
            feeds.len()
        )),
    }
}

/// Read the Index account of each name, keyed by the name in ASCII lowercase. The value is the
/// feed the account names, or `None` when the name has no claim.
fn read_claims<'a, C: CliCommand>(
    client: &C,
    program_id: &Pubkey,
    names: impl Iterator<Item = &'a String>,
) -> eyre::Result<BTreeMap<String, Option<Pubkey>>> {
    let keys: Vec<(String, Pubkey)> = names
        .map(|name| {
            (
                name.to_ascii_lowercase(),
                get_feed_name_index_pda(program_id, name).0,
            )
        })
        .collect();
    let mut claims = BTreeMap::new();
    for chunk in keys.chunks(MAX_ACCOUNTS_PER_READ) {
        let accounts =
            client.get_multiple_accounts(chunk.iter().map(|(_, pubkey)| *pubkey).collect())?;
        for ((name, _), account) in chunk.iter().zip(accounts) {
            let holder = match account {
                Some(account) if account.owner == *program_id && !account.data.is_empty() => {
                    Some(Index::try_from(&account.data[..])?.pk)
                }
                _ => None,
            };
            claims.insert(name.clone(), holder);
        }
    }
    Ok(claims)
}

#[cfg(test)]
mod tests {
    use super::FeedNameMigrateCliCommand;
    use crate::{doublezerocommand::CliCommand, tests::utils::create_test_client};
    use doublezero_cli_core::testing::{block_on, cli_context_default_for_tests};
    use doublezero_sdk::{commands::feed::update::UpdateFeedCommand, AccountType, Feed};
    use doublezero_serviceability::{pda::get_feed_name_index_pda, state::index::Index};
    use mockall::predicate;
    use solana_sdk::{account::Account, pubkey::Pubkey, signature::Signature};
    use std::collections::HashMap;

    fn feed(name: &str) -> Feed {
        Feed {
            account_type: AccountType::Feed,
            name: name.to_string(),
            ..Default::default()
        }
    }

    fn claim(program_id: Pubkey, holder: Pubkey) -> Account {
        Account {
            lamports: 1,
            data: borsh::to_vec(&Index {
                account_type: AccountType::Index,
                pk: holder,
                entity_account_type: AccountType::Feed,
                key: String::new(),
                bump_seed: 255,
            })
            .unwrap(),
            owner: program_id,
            ..Account::default()
        }
    }

    fn rename(pubkey: Pubkey, name: &str) -> UpdateFeedCommand {
        UpdateFeedCommand {
            pubkeys: vec![pubkey],
            name: Some(name.to_string()),
            groups: None,
            feed_chain: None,
        }
    }

    /// Five feeds: `ams` has no claim, `fra` holds its claim, `Dup` and `dup` share a name with
    /// no claim, and `lon` is named by a claim that points at a feed that no longer exists.
    struct Fixture {
        client: crate::doublezerocommand::MockCliCommand,
        ams: Pubkey,
    }

    fn fixture(ams_claimed_after: bool) -> Fixture {
        let mut client = create_test_client();
        let program_id = client.get_program_id();
        let (ams, fra, dup_a, dup_b, lon) = (
            Pubkey::new_unique(),
            Pubkey::new_unique(),
            Pubkey::new_unique(),
            Pubkey::new_unique(),
            Pubkey::new_unique(),
        );
        let deleted = Pubkey::new_unique();
        client.expect_check_requirements().returning(|_| Ok(()));
        client.expect_list_feed().returning(move |_| {
            Ok(HashMap::from([
                (ams, feed("shreds-ams")),
                (fra, feed("shreds-fra")),
                (dup_a, feed("Dup")),
                (dup_b, feed("dup")),
                (lon, feed("shreds-lon")),
            ]))
        });
        let mut reads = 0;
        client
            .expect_get_multiple_accounts()
            .returning(move |keys| {
                reads += 1;
                Ok(keys
                    .iter()
                    .map(|key| {
                        if *key == get_feed_name_index_pda(&program_id, "shreds-fra").0 {
                            Some(claim(program_id, fra))
                        } else if *key == get_feed_name_index_pda(&program_id, "shreds-lon").0 {
                            Some(claim(program_id, deleted))
                        } else if *key == get_feed_name_index_pda(&program_id, "shreds-ams").0
                            && reads > 1
                            && ams_claimed_after
                        {
                            Some(claim(program_id, ams))
                        } else {
                            None
                        }
                    })
                    .collect())
            });
        Fixture { client, ams }
    }

    fn run(
        client: &crate::doublezerocommand::MockCliCommand,
        cmd: FeedNameMigrateCliCommand,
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
    fn test_cli_migrate_feed_name_claims_the_names_without_a_claim() {
        let Fixture { mut client, ams } = fixture(true);
        client
            .expect_update_feed()
            .with(predicate::eq(rename(ams, "shreds-ams")))
            .times(1)
            .returning(|_| Ok(Signature::new_unique()));

        let (res, output) = run(
            &client,
            FeedNameMigrateCliCommand {
                yes: true,
                dry_run: false,
            },
            "",
        );

        assert!(res.is_ok(), "{res:?}\n{output}");
        assert!(
            output.contains("2 feed name(s) cannot be claimed"),
            "{output}"
        );
        assert!(
            output.contains("2 feeds use the name, so no feed can claim it"),
            "{output}"
        );
        assert!(output.contains("which no longer uses the name"), "{output}");
        assert!(output.contains("1 feed name(s) to claim"), "{output}");
        assert!(!output.contains("shreds-fra"), "{output}");
    }

    #[test]
    fn test_cli_migrate_feed_name_dry_run_changes_nothing() {
        let Fixture { mut client, .. } = fixture(false);
        client.expect_update_feed().times(0);

        let (res, output) = run(
            &client,
            FeedNameMigrateCliCommand {
                yes: false,
                dry_run: true,
            },
            "",
        );

        assert!(res.is_ok(), "{res:?}");
        assert!(output.contains("shreds-ams"), "{output}");
    }

    #[test]
    fn test_cli_migrate_feed_name_refuses_an_answer_other_than_y() {
        let Fixture { mut client, .. } = fixture(false);
        client.expect_update_feed().times(0);

        let (res, _) = run(
            &client,
            FeedNameMigrateCliCommand {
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
    fn test_cli_migrate_feed_name_fails_when_the_program_claims_nothing() {
        let Fixture { mut client, ams } = fixture(false);
        client
            .expect_update_feed()
            .returning(|_| Ok(Signature::new_unique()));

        let (res, _) = run(
            &client,
            FeedNameMigrateCliCommand {
                yes: true,
                dry_run: false,
            },
            "",
        );

        assert_eq!(
            res.unwrap_err().to_string(),
            format!("feed name shreds-ams has no claim for feed {ams}. Upgrade the program, then run this command again")
        );
    }
}
