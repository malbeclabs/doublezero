use crate::{
    accesspass::remove_feed::{resolve_feed, seat_caps_without},
    doublezerocommand::CliCommand,
    requirements::{CHECK_BALANCE, CHECK_ID_JSON},
};
use clap::Args;
use doublezero_cli_core::{validators::validate_pubkey, CliContext};
use doublezero_sdk::commands::{
    accesspass::{get::GetAccessPassCommand, set_feed_caps::SetAccessPassFeedCapsCommand},
    feed::list::ListFeedCommand,
};
use doublezero_serviceability::state::accesspass::AccessPassType;
use solana_sdk::pubkey::Pubkey;
use std::{
    io::{BufRead, Write},
    net::Ipv4Addr,
    str::FromStr,
};

/// Change how many users one feed admits on an EdgeSeat access pass. The seat keeps its dates and
/// its users, and the program sets the multicast user cap to the total of the seats. Requires
/// `ACCESS_PASS_ADMIN`, or foundation allowlist membership.
///
/// Use this command only for testing, such as in the e2e suite or on devnet. On mainnet-beta, the
/// oracle writes the seats of an access pass.
#[derive(Args, Debug)]
pub struct SetFeedCapsAccessPassCliCommand {
    /// Client IP of the access pass. Defaults to 0.0.0.0, the pass every host of the user payer shares
    #[arg(long)]
    pub client_ip: Option<Ipv4Addr>,
    /// User payer of the access pass, or "me"
    #[arg(long, value_parser = validate_pubkey)]
    pub user_payer: String,
    /// Feed name or pubkey
    #[arg(long)]
    pub feed: String,
    /// Number of users the feed admits until the end of its window
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..))]
    pub max_users: u8,
    /// Number of users the feed admits from the end of its window. Defaults to the seat's future
    /// cap, or to --max-users when that is higher
    #[arg(long)]
    pub max_future_users: Option<u8>,
    /// Print the plan without sending any transaction
    #[arg(long, default_value_t = false)]
    pub dry_run: bool,
    /// Do not ask for confirmation
    #[arg(short, long, default_value_t = false)]
    pub yes: bool,
}

impl SetFeedCapsAccessPassCliCommand {
    pub async fn execute<C: CliCommand, W: Write, R: BufRead>(
        self,
        ctx: &CliContext,
        client: &C,
        out: &mut W,
        input: &mut R,
    ) -> eyre::Result<()> {
        tracing::debug!(env = %ctx.env, user_payer = %self.user_payer, feed = %self.feed, "access-pass set-feed-caps");
        client.check_requirements(CHECK_ID_JSON | CHECK_BALANCE)?;

        let user_payer = if self.user_payer.eq_ignore_ascii_case("me") {
            client.get_payer()
        } else {
            Pubkey::from_str(&self.user_payer)?
        };
        let client_ip = self.client_ip.unwrap_or(Ipv4Addr::UNSPECIFIED);

        let (accesspass_pk, accesspass) = client
            .get_accesspass(GetAccessPassCommand {
                client_ip,
                user_payer,
            })?
            .ok_or_else(|| {
                eyre::eyre!("no access pass for client_ip {client_ip} and user_payer {user_payer}")
            })?;
        let AccessPassType::EdgeSeat(seats) = &accesspass.accesspass_type else {
            eyre::bail!(
                "access pass {accesspass_pk} is {}; only an EdgeSeat pass carries feeds",
                accesspass.accesspass_type
            );
        };

        let feeds = client.list_feed(ListFeedCommand {})?;
        let feed_pk = resolve_feed(&self.feed, seats, &feeds)?;
        let feed_name = feeds
            .get(&feed_pk)
            .map_or_else(|| feed_pk.to_string(), |f| f.name.clone());
        let seat = seats
            .iter()
            .find(|s| s.feed_key == feed_pk)
            .ok_or_else(|| {
                eyre::eyre!(
                    "feed {feed_name} is not on access pass {accesspass_pk}. Run `doublezero access-pass add-feed` to add it"
                )
            })?;

        let max_future_users = self
            .max_future_users
            .unwrap_or(seat.max_future_users.max(self.max_users));
        if self.max_users < seat.current_users {
            eyre::bail!(
                "feed {feed_name} has {} user(s) on access pass {accesspass_pk}, so --max-users must be at least {}",
                seat.current_users,
                seat.current_users
            );
        }
        if max_future_users < self.max_users {
            eyre::bail!(
                "--max-future-users {max_future_users} is below --max-users {}",
                self.max_users
            );
        }
        // The program keeps the other seats as they are and sets the cap to the total of the seats.
        let max_public_multicast_users =
            seat_caps_without(seats, feed_pk) + u32::from(self.max_users);

        writeln!(out, "AccessPass PDA: {accesspass_pk}")?;
        writeln!(out, "Changing the caps of feed {feed_name} ({feed_pk})")?;
        writeln!(
            out,
            "  Admit {} user(s) until the end of the window, then {max_future_users}",
            self.max_users
        )?;
        if max_public_multicast_users != u32::from(accesspass.max_public_multicast_users) {
            writeln!(
                out,
                "  Set max multicast users from {} to {max_public_multicast_users}",
                accesspass.max_public_multicast_users
            )?;
        }

        if self.dry_run {
            writeln!(out, "[dry-run] no transactions sent.")?;
            return Ok(());
        }
        if !self.yes {
            write!(out, "Proceed? [y/N]: ")?;
            out.flush()?;
            let mut answer = String::new();
            input.read_line(&mut answer)?;
            if !answer.trim().eq_ignore_ascii_case("y") {
                writeln!(out)?;
                eyre::bail!("the answer was not y, so nothing was changed");
            }
        }

        let signature = client.set_accesspass_feed_caps(SetAccessPassFeedCapsCommand {
            client_ip,
            user_payer,
            feed_key: feed_pk,
            max_users: self.max_users,
            max_future_users,
        })?;
        writeln!(
            out,
            "Changed the caps of feed {feed_name} on the access pass: {signature}"
        )?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::utils::create_test_client;
    use doublezero_cli_core::testing::{block_on, cli_context_default_for_tests};
    use doublezero_sdk::{AccountType, Feed};
    use doublezero_serviceability::state::accesspass::{AccessPass, AccessPassStatus, FeedSeat};
    use mockall::predicate;
    use solana_sdk::signature::Signature;
    use std::collections::HashMap;

    fn seat(feed_key: Pubkey, max_users: u8, max_future_users: u8) -> FeedSeat {
        FeedSeat {
            feed_key,
            max_users,
            max_future_users,
            current_users: 2,
            anniversary_day: 1,
            window_end: 1_798_761_600,
            terminates_at: 1_803_859_200,
        }
    }

    fn feed(name: &str) -> Feed {
        Feed {
            account_type: AccountType::Feed,
            code: "solana-shreds-full".to_string(),
            name: name.to_string(),
            exchange: Pubkey::new_unique(),
            ..Default::default()
        }
    }

    fn pass(user_payer: Pubkey, seats: Vec<FeedSeat>) -> AccessPass {
        AccessPass {
            account_type: AccountType::AccessPass,
            owner: Pubkey::new_unique(),
            bump_seed: 0,
            accesspass_type: AccessPassType::EdgeSeat(seats),
            client_ip: Ipv4Addr::UNSPECIFIED,
            user_payer,
            last_access_epoch: u64::MAX,
            connection_count: 0,
            status: AccessPassStatus::Requested,
            mgroup_pub_allowlist: vec![],
            mgroup_sub_allowlist: vec![],
            flags: 0,
            tenant_allowlist: vec![],
            unicast_user_count: 0,
            max_unicast_users: 0,
            public_multicast_user_count: 2,
            max_public_multicast_users: 3,
        }
    }

    fn caps(
        user_payer: Pubkey,
        feed: &str,
        max_users: u8,
        max_future_users: Option<u8>,
    ) -> SetFeedCapsAccessPassCliCommand {
        SetFeedCapsAccessPassCliCommand {
            client_ip: None,
            user_payer: user_payer.to_string(),
            feed: feed.to_string(),
            max_users,
            max_future_users,
            dry_run: false,
            yes: false,
        }
    }

    fn run<C: CliCommand>(
        client: &C,
        cmd: SetFeedCapsAccessPassCliCommand,
    ) -> eyre::Result<String> {
        let ctx = cli_context_default_for_tests();
        let mut output = Vec::new();
        block_on(cmd.execute(&ctx, client, &mut output, &mut "y\n".as_bytes()))?;
        Ok(String::from_utf8(output).unwrap())
    }

    fn expect_pass_and_feeds(
        client: &mut crate::doublezerocommand::MockCliCommand,
        accesspass_pk: Pubkey,
        accesspass: AccessPass,
        feeds: HashMap<Pubkey, Feed>,
    ) {
        client
            .expect_check_requirements()
            .with(predicate::eq(CHECK_ID_JSON | CHECK_BALANCE))
            .returning(|_| Ok(()));
        client
            .expect_get_accesspass()
            .returning(move |_| Ok(Some((accesspass_pk, accesspass.clone()))));
        client
            .expect_list_feed()
            .returning(move |_| Ok(feeds.clone()));
    }

    #[test]
    fn test_cli_accesspass_set_feed_caps_keeps_the_future_cap() {
        let mut client = create_test_client();
        let user_payer = Pubkey::new_unique();
        let lon_pk = Pubkey::new_unique();
        // LON admits 3 users until 2027-01-01 and 5 users from then.
        expect_pass_and_feeds(
            &mut client,
            Pubkey::new_unique(),
            pass(user_payer, vec![seat(lon_pk, 3, 5)]),
            HashMap::from([(lon_pk, feed("solana-shreds-full-lon"))]),
        );
        client
            .expect_set_accesspass_feed_caps()
            .with(predicate::eq(SetAccessPassFeedCapsCommand {
                client_ip: Ipv4Addr::UNSPECIFIED,
                user_payer,
                feed_key: lon_pk,
                max_users: 4,
                max_future_users: 5,
            }))
            .times(1)
            .returning(|_| Ok(Signature::new_unique()));

        let output = run(&client, caps(user_payer, "solana-shreds-full-lon", 4, None)).unwrap();
        assert!(
            output.contains("Admit 4 user(s) until the end of the window, then 5"),
            "{output}"
        );
        assert!(
            output.contains("Set max multicast users from 3 to 4"),
            "{output}"
        );
    }

    #[test]
    fn test_cli_accesspass_set_feed_caps_raises_a_lower_future_cap() {
        let mut client = create_test_client();
        let user_payer = Pubkey::new_unique();
        let lon_pk = Pubkey::new_unique();
        expect_pass_and_feeds(
            &mut client,
            Pubkey::new_unique(),
            pass(user_payer, vec![seat(lon_pk, 3, 5)]),
            HashMap::from([(lon_pk, feed("solana-shreds-full-lon"))]),
        );
        client
            .expect_set_accesspass_feed_caps()
            .with(predicate::function(|cmd: &SetAccessPassFeedCapsCommand| {
                cmd.max_users == 7 && cmd.max_future_users == 7
            }))
            .times(1)
            .returning(|_| Ok(Signature::new_unique()));

        run(&client, caps(user_payer, "solana-shreds-full-lon", 7, None)).unwrap();
    }

    #[test]
    fn test_cli_accesspass_set_feed_caps_refuses_bad_caps_and_a_missing_seat() {
        let user_payer = Pubkey::new_unique();
        let accesspass_pk = Pubkey::new_unique();
        let (lon_pk, ams_pk) = (Pubkey::new_unique(), Pubkey::new_unique());
        let feeds = HashMap::from([
            (lon_pk, feed("solana-shreds-full-lon")),
            (ams_pk, feed("solana-shreds-full-ams")),
        ]);

        let mut client = create_test_client();
        expect_pass_and_feeds(
            &mut client,
            accesspass_pk,
            pass(user_payer, vec![seat(lon_pk, 3, 5)]),
            feeds,
        );
        client.expect_set_accesspass_feed_caps().never();

        let err = run(&client, caps(user_payer, "solana-shreds-full-ams", 2, None)).unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("feed solana-shreds-full-ams is not on access pass {accesspass_pk}. Run `doublezero access-pass add-feed` to add it")
        );

        let err = run(&client, caps(user_payer, "solana-shreds-full-lon", 1, None)).unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("feed solana-shreds-full-lon has 2 user(s) on access pass {accesspass_pk}, so --max-users must be at least 2")
        );

        let err = run(
            &client,
            caps(user_payer, "solana-shreds-full-lon", 4, Some(3)),
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "--max-future-users 3 is below --max-users 4"
        );
    }
}
