use crate::{
    doublezerocommand::CliCommand,
    requirements::{CHECK_BALANCE, CHECK_ID_JSON},
};
use clap::Args;
use doublezero_cli_core::CliContext;
use doublezero_sdk::commands::feed::{list::ListFeedCommand, update::UpdateFeedCommand};
use doublezero_serviceability::{
    pda::get_feed_name_index_pda,
    state::{accounttype::AccountType, feed::FeedStatus, index::Index},
};
use solana_client::{
    rpc_config::RpcProgramAccountsConfig,
    rpc_filter::{Memcmp, MemcmpEncodedBytes, RpcFilterType},
};
use solana_sdk::pubkey::Pubkey;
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

/// A feed name claim: the Index account and the feed it names.
#[derive(Clone, Copy)]
struct Claim {
    index: Pubkey,
    holder: Pubkey,
}

/// What one feed name needs: nothing, a claim for its one feed, or a person to look at it.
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
        let claims = scan_claims(client, &program_id)?;

        // Feed names are unique without ASCII case, so one Index account serves every spelling. A
        // retired feed gives its name back, so it neither claims a name nor shares one.
        let mut by_name: BTreeMap<String, Vec<(Pubkey, String)>> = BTreeMap::new();
        for (pubkey, feed) in feeds
            .iter()
            .filter(|(_, feed)| feed.status != FeedStatus::Retired)
        {
            by_name
                .entry(feed.name.to_ascii_lowercase())
                .or_default()
                .push((*pubkey, feed.name.clone()));
        }
        // A claim can outlive every feed with its name: an older client deletes or renames a feed
        // without giving the name back. Walk the claimed names as well as the used ones.
        let keys: BTreeSet<&String> = by_name.keys().chain(claims.keys()).collect();

        let mut to_claim = Vec::new();
        let mut problems = Vec::new();
        for key in keys {
            let mut named = by_name.get(key).cloned().unwrap_or_default();
            named.sort();
            let feed_keys: Vec<Pubkey> = named.iter().map(|(pubkey, _)| *pubkey).collect();
            let display = named
                .first()
                .map(|(_, name)| name.clone())
                .unwrap_or_else(|| key.clone());
            match plan(&feed_keys, claims.get(key).copied()) {
                Plan::Claimed => {}
                Plan::Claim(pubkey) => to_claim.push(NameClaim {
                    name: display,
                    feed: pubkey,
                }),
                Plan::Problem(problem) => problems.push(NameProblem {
                    name: display,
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
                "{} feed name(s) need an admin. Rename the feeds or delete the Index account, then run this command again:",
                problems.len()
            )?;
            writeln!(
                out,
                "{}",
                Table::new(&problems).with(Style::psql().remove_horizontals())
            )?;
        }
        if to_claim.is_empty() {
            writeln!(out, "No feed name is left to claim.")?;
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

        // A rename to the feed's own name claims the name when it has no claim yet. The update
        // pins the name read above, so the program refuses it when someone renamed the feed since:
        // otherwise it would rename the feed back.
        let mut failed = Vec::new();
        for claim in &to_claim {
            match client.update_feed(UpdateFeedCommand {
                pubkeys: vec![claim.feed],
                name: Some(claim.name.clone()),
                groups: None,
                feed_chain: None,
                expected_name: Some(claim.name.clone()),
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
            &to_claim
                .iter()
                .map(|claim| claim.name.clone())
                .collect::<Vec<_>>(),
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

/// Decide what one feed name needs. `feeds` are the feeds that use the name, and `claim` is its
/// Index account, if one exists.
fn plan(feeds: &[Pubkey], claim: Option<Claim>) -> Plan {
    match (claim, feeds) {
        (Some(claim), [feed]) if *feed == claim.holder => Plan::Claimed,
        (Some(claim), _) if feeds.contains(&claim.holder) => Plan::Problem(format!(
            "{} feeds use the name, and {} holds the claim",
            feeds.len(),
            claim.holder
        )),
        (Some(claim), _) => Plan::Problem(format!(
            "the claim {} names {}, which does not use the name",
            claim.index, claim.holder
        )),
        (None, [feed]) => Plan::Claim(*feed),
        (None, _) => Plan::Problem(format!(
            "{} feeds use the name, so no feed can claim it",
            feeds.len()
        )),
    }
}

/// Read every feed name claim, keyed by the name in ASCII lowercase.
fn scan_claims<C: CliCommand>(
    client: &C,
    program_id: &Pubkey,
) -> eyre::Result<BTreeMap<String, Claim>> {
    let config = RpcProgramAccountsConfig {
        filters: Some(vec![
            RpcFilterType::Memcmp(Memcmp::new(
                0,
                MemcmpEncodedBytes::Bytes(vec![AccountType::Index as u8]),
            )),
            RpcFilterType::Memcmp(Memcmp::new(
                INDEX_ENTITY_TYPE_OFFSET,
                MemcmpEncodedBytes::Bytes(vec![AccountType::Feed as u8]),
            )),
        ]),
        ..Default::default()
    };
    let mut claims = BTreeMap::new();
    for (pubkey, account) in client.get_program_accounts(program_id, config)? {
        let index = Index::try_from(&account.data[..])?;
        // Only the account at the address of its name is a name claim. An admin can create other
        // Index accounts that name a feed.
        if get_feed_name_index_pda(program_id, &index.key).0 == pubkey {
            claims.insert(
                index.key.to_ascii_lowercase(),
                Claim {
                    index: pubkey,
                    holder: index.pk,
                },
            );
        }
    }
    Ok(claims)
}

/// Read the Index account of each name, keyed by the name in ASCII lowercase. The value is the
/// feed the account names, or `None` when the name has no claim.
fn read_claims<C: CliCommand>(
    client: &C,
    program_id: &Pubkey,
    names: &[String],
) -> eyre::Result<BTreeMap<String, Option<Pubkey>>> {
    let keys: Vec<(String, Pubkey)> = names
        .iter()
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
    use doublezero_serviceability::{
        pda::get_feed_name_index_pda,
        state::{feed::FeedStatus, index::Index},
    };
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

    fn retired_feed(name: &str) -> Feed {
        Feed {
            status: FeedStatus::Retired,
            ..feed(name)
        }
    }

    fn claim(program_id: Pubkey, holder: Pubkey, name: &str) -> Account {
        Account {
            lamports: 1,
            data: borsh::to_vec(&Index {
                account_type: AccountType::Index,
                pk: holder,
                entity_account_type: AccountType::Feed,
                key: name.to_ascii_lowercase(),
                bump_seed: 255,
            })
            .unwrap(),
            owner: program_id,
            ..Account::default()
        }
    }

    fn claim_entry(program_id: Pubkey, holder: Pubkey, name: &str) -> (Pubkey, Account) {
        (
            get_feed_name_index_pda(&program_id, name).0,
            claim(program_id, holder, name),
        )
    }

    fn rename(pubkey: Pubkey, name: &str) -> UpdateFeedCommand {
        UpdateFeedCommand {
            pubkeys: vec![pubkey],
            name: Some(name.to_string()),
            groups: None,
            feed_chain: None,
            expected_name: Some(name.to_string()),
        }
    }

    type MockClient = crate::doublezerocommand::MockCliCommand;

    /// Five feeds and three claims:
    /// - `shreds-ams` has no claim, so the migration claims it.
    /// - `shreds-fra` holds its claim, so the migration skips it.
    /// - `Dup` and `dup` share a name with no claim.
    /// - `shreds-lon` is claimed for a feed that does not exist.
    /// - `alpha` is claimed for `shreds-fra`, and no feed uses that name: an older client renamed
    ///   the feed without giving the name back.
    /// - Two retired feeds: `SHREDS-AMS` shares the name of `shreds-ams`, and `gone` has no claim.
    ///   A retired feed gave its name back, so the migration neither claims for it nor counts it.
    fn fixture(ams_claimed_after: bool) -> (MockClient, Pubkey) {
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
                (Pubkey::new_unique(), retired_feed("SHREDS-AMS")),
                (Pubkey::new_unique(), retired_feed("gone")),
            ]))
        });
        client.expect_get_program_accounts().returning(move |_, _| {
            Ok(vec![
                claim_entry(program_id, fra, "shreds-fra"),
                claim_entry(program_id, deleted, "shreds-lon"),
                claim_entry(program_id, fra, "alpha"),
                // An Index account that names a feed at another address is not a name claim.
                (Pubkey::new_unique(), claim(program_id, ams, "shreds-ams")),
            ])
        });
        client
            .expect_get_multiple_accounts()
            .returning(move |keys| {
                Ok(keys
                    .iter()
                    .map(|key| {
                        (*key == get_feed_name_index_pda(&program_id, "shreds-ams").0
                            && ams_claimed_after)
                            .then(|| claim(program_id, ams, "shreds-ams"))
                    })
                    .collect())
            });
        (client, ams)
    }

    fn run(
        client: &MockClient,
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
    fn test_cli_migrate_feed_name_claims_and_reports() {
        let (mut client, ams) = fixture(true);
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
        assert!(output.contains("3 feed name(s) need an admin"), "{output}");
        assert!(
            output.contains("2 feeds use the name, so no feed can claim it"),
            "{output}"
        );
        assert!(output.contains("shreds-lon"), "{output}");
        // The claim on `alpha` outlived the rename, and no feed uses the name now.
        assert!(output.contains(" alpha "), "{output}");
        assert_eq!(output.matches("which does not use the name").count(), 2);
        assert!(output.contains("1 feed name(s) to claim"), "{output}");
        assert!(!output.contains("shreds-fra"), "{output}");
        assert!(!output.contains("SHREDS-AMS"), "{output}");
        assert!(!output.contains("gone"), "{output}");
    }

    #[test]
    fn test_cli_migrate_feed_name_dry_run_changes_nothing() {
        let (mut client, _) = fixture(false);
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
        let (mut client, _) = fixture(false);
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
        let (mut client, ams) = fixture(false);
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

    #[test]
    fn test_cli_migrate_feed_name_reports_a_failed_claim_and_goes_on() {
        let (mut client, _) = fixture(false);
        client
            .expect_update_feed()
            .returning(|_| Err(eyre::eyre!("feed is named shreds-ams2, not shreds-ams")));

        let (res, output) = run(
            &client,
            FeedNameMigrateCliCommand {
                yes: true,
                dry_run: false,
            },
            "",
        );

        assert_eq!(
            res.unwrap_err().to_string(),
            "1 feed name(s) were not claimed: shreds-ams"
        );
        assert!(
            output.contains("shreds-ams: feed is named shreds-ams2"),
            "{output}"
        );
    }
}
