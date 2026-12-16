use crate::{
    doublezerocommand::CliCommand,
    multicastgroup::Autosubscribe,
    requirements::{CHECK_BALANCE, CHECK_ID_JSON},
    validators::{
        validate_code, validate_parse_bandwidth, validate_pubkey, validate_pubkey_or_code,
    },
};
use clap::Args;
use doublezero_cli_core::CliContext;
use doublezero_sdk::commands::{
    feed::list::ListFeedCommand,
    multicastgroup::{get::GetMulticastGroupCommand, update::UpdateMulticastGroupCommand},
};
use doublezero_serviceability::{
    processors::multicastgroup::update::FeedCountUpdate, state::multicastgroup::MulticastGroup,
};
use solana_sdk::pubkey::Pubkey;
use std::{
    io::{BufRead, Write},
    net::Ipv4Addr,
};

#[derive(Args, Debug)]
pub struct UpdateMulticastGroupCliCommand {
    /// Multicast group Pubkey to update
    #[arg(long, value_parser = validate_pubkey_or_code)]
    pub pubkey: String,
    /// Updated code for the multicast group
    #[arg(long, value_parser = validate_code)]
    pub code: Option<String>,
    /// Updated multicast IPv4 address (e.g. 239.0.0.1)
    #[arg(long)]
    pub multicast_ip: Option<Ipv4Addr>,
    /// Updated maximum bandwidth (e.g. 1Gbps, 100Mbps)
    #[arg(long, value_parser = validate_parse_bandwidth)]
    pub max_bandwidth: Option<u64>,
    /// Updated publisher count
    #[arg(long)]
    pub publisher_count: Option<u32>,
    /// Updated subscriber count
    #[arg(long)]
    pub subscriber_count: Option<u32>,
    /// Updated owner pubkey for the multicast group
    #[arg(long, value_parser = validate_pubkey)]
    pub owner: Option<String>,
    /// Mark the multicast group as private (true or false)
    #[arg(long)]
    pub private: Option<bool>,
    /// Maximum number of publishers on a private multicast group. A private group with 0 admits no publisher
    #[arg(long)]
    pub max_publishers: Option<u32>,
    /// Maximum number of subscribers on a private multicast group. A private group with 0 admits no subscriber
    #[arg(long)]
    pub max_subscribers: Option<u32>,
    /// Number of feeds that list the multicast group. Set it on a group created before the program counted feeds
    #[arg(long)]
    pub feed_count: Option<u32>,
    /// Roles that `doublezero connect ibrl` joins automatically for a user that the access pass allows
    #[arg(long, value_enum)]
    pub autosubscribe: Option<Autosubscribe>,
    /// Wait for the multicast group to be activated
    #[arg(short, long, default_value_t = false)]
    pub wait: bool,
    /// Do not ask for confirmation when the group has members
    #[arg(short, long, default_value_t = false)]
    pub yes: bool,
}

impl UpdateMulticastGroupCliCommand {
    pub async fn execute<C: CliCommand, W: Write, R: BufRead>(
        self,
        _ctx: &CliContext,
        client: &C,
        out: &mut W,
        input: &mut R,
    ) -> eyre::Result<()> {
        // Check requirements
        client.check_requirements(CHECK_ID_JSON | CHECK_BALANCE)?;

        let (pubkey, mgroup) = client.get_multicastgroup(GetMulticastGroupCommand {
            pubkey_or_code: self.pubkey,
        })?;

        // A change to the private flag does not change the counts on the access passes of the
        // users already on the group. The new flag applies only to a user that joins later.
        if self.private == Some(true) && !mgroup.private {
            let mut feeds: Vec<String> = client
                .list_feed(ListFeedCommand {})?
                .into_iter()
                .filter(|(_, feed)| feed.groups.contains(&pubkey))
                .map(|(feed_pk, feed)| format!("{} ({feed_pk})", feed.name))
                .collect();
            feeds.sort();
            if !feeds.is_empty() {
                eyre::bail!(
                    "multicast group {} is listed by feed(s) {}. Remove it from those feeds before you mark it private",
                    mgroup.code,
                    feeds.join(", ")
                );
            }
        }
        if let Some(private) = self.private {
            let members = mgroup.publisher_count + mgroup.subscriber_count;
            if private != mgroup.private && members > 0 {
                writeln!(
                    out,
                    "Multicast group {} has {} publisher(s) and {} subscriber(s). Their access passes keep the multicast user counts they have now until these users disconnect.",
                    mgroup.code, mgroup.publisher_count, mgroup.subscriber_count
                )?;
                if !self.yes {
                    write!(out, "Set private to {private}? [y/N]: ")?;
                    out.flush()?;
                    let mut answer = String::new();
                    input.read_line(&mut answer)?;
                    if !answer.trim().eq_ignore_ascii_case("y") {
                        writeln!(out)?;
                        eyre::bail!("the answer was not y, so nothing was changed");
                    }
                }
            }
        }

        let signature = client.update_multicastgroup(UpdateMulticastGroupCommand {
            pubkey,
            code: self.code.clone(),
            multicast_ip: self.multicast_ip,
            max_bandwidth: self.max_bandwidth,
            publisher_count: self.publisher_count,
            subscriber_count: self.subscriber_count,
            owner: self.owner.as_deref().map(|s| {
                if s.eq_ignore_ascii_case("me") {
                    client.get_payer()
                } else {
                    s.parse().unwrap()
                }
            }),
            private: self.private,
            max_publishers: self.max_publishers,
            max_subscribers: self.max_subscribers,
            feed_count: self.feed_count.map(|new| FeedCountUpdate {
                expected: mgroup.feed_count,
                new,
            }),
            expected_private_caps_hash: (self.private.is_some()
                || self.max_publishers.is_some()
                || self.max_subscribers.is_some())
            .then(|| {
                MulticastGroup::private_caps_hash(
                    mgroup.private,
                    mgroup.max_publishers,
                    mgroup.max_subscribers,
                )
            }),
            autosubscribe: self.autosubscribe.map(Autosubscribe::bits),
            // The code read above, so a rename that lands in between fails rather than being
            // undone.
            expected_code: self.code.as_ref().map(|_| mgroup.code.clone()),
            // A builder renames its own group on the builder path, which names the group's bond.
            builder_bond: (self.code.is_some()
                && mgroup.bond_ref != Pubkey::default()
                && mgroup.owner == client.get_payer())
            .then_some(mgroup.bond_ref),
        })?;
        writeln!(out, "Signature: {signature}",)?;

        if self.wait {
            let (_, mgroup) = client.get_multicastgroup(GetMulticastGroupCommand {
                pubkey_or_code: pubkey.to_string(),
            })?;
            writeln!(out, "Status: {0}", mgroup.status)?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use doublezero_cli_core::testing::{block_on, cli_context_default_for_tests};

    use crate::{
        doublezerocommand::CliCommand,
        multicastgroup::update::UpdateMulticastGroupCliCommand,
        requirements::{CHECK_BALANCE, CHECK_ID_JSON},
        tests::utils::create_test_client,
    };
    use doublezero_sdk::{
        commands::multicastgroup::{
            get::GetMulticastGroupCommand, update::UpdateMulticastGroupCommand,
        },
        get_multicastgroup_pda, AccountType, MulticastGroup, MulticastGroupStatus,
    };
    use mockall::predicate;
    use solana_sdk::{pubkey::Pubkey, signature::Signature};

    const SIGNATURE_BYTES: [u8; 64] = [
        120, 138, 162, 185, 59, 209, 241, 157, 71, 157, 74, 131, 4, 87, 54, 28, 38, 180, 222, 82,
        64, 62, 61, 62, 22, 46, 17, 203, 187, 136, 62, 43, 11, 38, 235, 17, 239, 82, 240, 139, 130,
        217, 227, 214, 9, 242, 141, 223, 94, 29, 184, 110, 62, 32, 87, 137, 63, 139, 100, 221, 20,
        137, 4, 5,
    ];

    const EXPECTED_SIGNATURE_STR: &str = "Signature: 3QnHBSdd4doEF6FgpLCejqEw42UQjfvNhQJwoYDSpoBszpCCqVft4cGoneDCnZ6Ez3ujzavzUu85u6F79WtLhcsv\n";

    fn make_multicastgroup(pda_pubkey: Pubkey) -> MulticastGroup {
        MulticastGroup {
            account_type: AccountType::MulticastGroup,
            index: 1,
            bump_seed: 255,
            code: "test".to_string(),
            tenant_pk: Pubkey::new_unique(),
            multicast_ip: [10, 0, 0, 1].into(),
            max_bandwidth: 1_000_000_000,
            status: MulticastGroupStatus::Activated,
            owner: pda_pubkey,
            publisher_count: 5,
            subscriber_count: 10,
            bond_ref: Pubkey::default(),
            private: false,
            max_publishers: 0,
            max_subscribers: 0,
            feed_count: 0,
            autosubscribe: 0,
        }
    }

    #[test]
    fn test_cli_multicastgroup_update_bandwidth_parsing() {
        use clap::Parser;

        #[derive(Parser, Debug)]
        struct TestCli {
            #[command(subcommand)]
            command: TestCommand,
        }

        #[derive(clap::Subcommand, Debug)]
        enum TestCommand {
            Update(UpdateMulticastGroupCliCommand),
        }

        let test_cases = vec![
            ("1Gbps", 1_000_000_000u64),
            ("100Mbps", 100_000_000u64),
            ("500Kbps", 500_000u64),
            ("1000bps", 1_000u64),
            ("10gbps", 10_000_000_000u64),
            ("2.5Gbps", 2_500_000_000u64),
        ];

        for (input, expected) in test_cases {
            let args = vec![
                "test",
                "update",
                "--pubkey",
                "test-pubkey",
                "--max-bandwidth",
                input,
            ];

            let result = TestCli::try_parse_from(args);
            assert!(
                result.is_ok(),
                "Failed to parse bandwidth '{}': {:?}",
                input,
                result.err()
            );

            if let Ok(TestCli {
                command: TestCommand::Update(cmd),
            }) = result
            {
                assert_eq!(
                    cmd.max_bandwidth,
                    Some(expected),
                    "Bandwidth '{}' parsed incorrectly. Expected {}, got {:?}",
                    input,
                    expected,
                    cmd.max_bandwidth
                );
            }
        }

        let invalid_cases = vec!["invalid", "abc", "Gbps", ""];

        for input in invalid_cases {
            let args = vec![
                "test",
                "update",
                "--pubkey",
                "test-pubkey",
                "--max-bandwidth",
                input,
            ];

            let result = TestCli::try_parse_from(args);
            assert!(
                result.is_err(),
                "Should have failed to parse invalid bandwidth '{}'",
                input
            );
        }
    }

    #[test]
    fn test_cli_multicastgroup_update_owner_parsing() {
        use clap::Parser;

        #[derive(Parser, Debug)]
        struct TestCli {
            #[command(subcommand)]
            command: TestCommand,
        }

        #[derive(clap::Subcommand, Debug)]
        enum TestCommand {
            Update(UpdateMulticastGroupCliCommand),
        }

        let valid_pubkey = Pubkey::new_unique().to_string();

        let valid_cases = vec!["me", valid_pubkey.as_str()];
        for input in valid_cases {
            let args = vec![
                "test",
                "update",
                "--pubkey",
                "test-pubkey",
                "--owner",
                input,
            ];
            let result = TestCli::try_parse_from(args);
            assert!(
                result.is_ok(),
                "Should have accepted owner '{}': {:?}",
                input,
                result.err()
            );
        }

        let invalid_cases = vec!["not_a_pubkey", "invalid key!"];
        for input in invalid_cases {
            let args = vec![
                "test",
                "update",
                "--pubkey",
                "test-pubkey",
                "--owner",
                input,
            ];
            let result = TestCli::try_parse_from(args);
            assert!(
                result.is_err(),
                "Should have rejected invalid owner '{}'",
                input
            );
        }
    }

    /// The builder of a bonded group renames it with the bond it read, so the SDK takes the builder
    /// path without a second read.
    #[test]
    fn test_cli_multicastgroup_update_code_as_builder() {
        let mut client = create_test_client();
        let (pda_pubkey, _) = get_multicastgroup_pda(&client.get_program_id(), 1);
        let bond_ref = Pubkey::new_unique();
        let multicastgroup = MulticastGroup {
            owner: client.get_payer(),
            bond_ref,
            ..make_multicastgroup(pda_pubkey)
        };
        client.expect_check_requirements().returning(|_| Ok(()));
        client
            .expect_get_multicastgroup()
            .returning(move |_| Ok((pda_pubkey, multicastgroup.clone())));
        client
            .expect_update_multicastgroup()
            .with(predicate::eq(UpdateMulticastGroupCommand {
                pubkey: pda_pubkey,
                code: Some("new_code".to_string()),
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
                expected_code: Some("test".to_string()),
                builder_bond: Some(bond_ref),
            }))
            .times(1)
            .returning(|_| Ok(Signature::from(SIGNATURE_BYTES)));

        let res = block_on(
            UpdateMulticastGroupCliCommand {
                pubkey: pda_pubkey.to_string(),
                code: Some("new_code".to_string()),
                multicast_ip: None,
                max_bandwidth: None,
                publisher_count: None,
                subscriber_count: None,
                owner: None,
                private: None,
                max_publishers: None,
                max_subscribers: None,
                wait: false,
                yes: false,
                feed_count: None,
                autosubscribe: None,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut Vec::new(),
                &mut "".as_bytes(),
            ),
        );
        assert!(res.is_ok(), "{res:?}");
    }

    #[test]
    fn test_cli_multicastgroup_update() {
        let mut client = create_test_client();

        let (pda_pubkey, _bump_seed) = get_multicastgroup_pda(&client.get_program_id(), 1);
        let signature = Signature::from(SIGNATURE_BYTES);
        let multicastgroup = make_multicastgroup(pda_pubkey);

        client
            .expect_check_requirements()
            .with(predicate::eq(CHECK_ID_JSON | CHECK_BALANCE))
            .returning(|_| Ok(()));
        client
            .expect_get_multicastgroup()
            .with(predicate::eq(GetMulticastGroupCommand {
                pubkey_or_code: pda_pubkey.to_string(),
            }))
            .returning(move |_| Ok((pda_pubkey, multicastgroup.clone())));
        client
            .expect_update_multicastgroup()
            .with(predicate::eq(UpdateMulticastGroupCommand {
                pubkey: pda_pubkey,
                code: Some("new_code".to_string()),
                multicast_ip: Some([10, 0, 0, 1].into()),
                max_bandwidth: Some(1_000_000_000),
                publisher_count: Some(5),
                subscriber_count: Some(10),
                owner: None,
                private: None,
                max_publishers: None,
                max_subscribers: None,
                feed_count: None,
                expected_private_caps_hash: None,
                autosubscribe: None,
                // The code the command read first.
                expected_code: Some("test".to_string()),
                builder_bond: None,
            }))
            .returning(move |_| Ok(signature));

        let mut output = Vec::new();
        let ctx = cli_context_default_for_tests();
        let res = block_on(
            UpdateMulticastGroupCliCommand {
                pubkey: pda_pubkey.to_string(),
                code: Some("new_code".to_string()),
                multicast_ip: Some([10, 0, 0, 1].into()),
                max_bandwidth: Some(1_000_000_000),
                publisher_count: Some(5),
                subscriber_count: Some(10),
                owner: None,
                private: None,
                max_publishers: None,
                max_subscribers: None,
                wait: false,
                yes: false,
                feed_count: None,
                autosubscribe: None,
            }
            .execute(&ctx, &client, &mut output, &mut "".as_bytes()),
        );
        assert!(res.is_ok());
        assert_eq!(String::from_utf8(output).unwrap(), EXPECTED_SIGNATURE_STR);
    }

    #[test]
    fn test_cli_multicastgroup_update_autosubscribe() {
        use clap::Parser;

        #[derive(Parser, Debug)]
        struct TestCli {
            #[command(flatten)]
            update: UpdateMulticastGroupCliCommand,
        }

        let mut client = create_test_client();

        let (pda_pubkey, _bump_seed) = get_multicastgroup_pda(&client.get_program_id(), 1);
        let signature = Signature::from(SIGNATURE_BYTES);
        let multicastgroup = make_multicastgroup(pda_pubkey);

        client
            .expect_check_requirements()
            .with(predicate::eq(CHECK_ID_JSON | CHECK_BALANCE))
            .returning(|_| Ok(()));
        client
            .expect_get_multicastgroup()
            .with(predicate::eq(GetMulticastGroupCommand {
                pubkey_or_code: pda_pubkey.to_string(),
            }))
            .returning(move |_| Ok((pda_pubkey, multicastgroup.clone())));
        client
            .expect_update_multicastgroup()
            .with(predicate::eq(UpdateMulticastGroupCommand {
                pubkey: pda_pubkey,
                code: None,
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
                autosubscribe: Some(0x03),
                expected_code: None,
                builder_bond: None,
            }))
            .returning(move |_| Ok(signature));

        let pubkey = pda_pubkey.to_string();
        let cli = TestCli::try_parse_from([
            "test",
            "--pubkey",
            pubkey.as_str(),
            "--autosubscribe",
            "both",
        ])
        .unwrap();
        let err = TestCli::try_parse_from([
            "test",
            "--pubkey",
            pubkey.as_str(),
            "--autosubscribe",
            "all",
        ])
        .err()
        .unwrap();
        assert_eq!(err.kind(), clap::error::ErrorKind::InvalidValue);

        let mut output = Vec::new();
        let ctx = cli_context_default_for_tests();
        let res = block_on(
            cli.update
                .execute(&ctx, &client, &mut output, &mut "".as_bytes()),
        );
        assert!(res.is_ok(), "{res:?}");
        assert_eq!(String::from_utf8(output).unwrap(), EXPECTED_SIGNATURE_STR);
    }

    #[test]
    fn test_cli_multicastgroup_update_caps_sends_the_caps_it_read() {
        let mut client = create_test_client();

        let (pda_pubkey, _bump_seed) = get_multicastgroup_pda(&client.get_program_id(), 1);
        let signature = Signature::from(SIGNATURE_BYTES);
        let multicastgroup = MulticastGroup {
            private: true,
            max_publishers: 2,
            max_subscribers: 10,
            ..make_multicastgroup(pda_pubkey)
        };

        client.expect_check_requirements().returning(|_| Ok(()));
        client
            .expect_get_multicastgroup()
            .returning(move |_| Ok((pda_pubkey, multicastgroup.clone())));
        client
            .expect_update_multicastgroup()
            .with(predicate::eq(UpdateMulticastGroupCommand {
                pubkey: pda_pubkey,
                code: None,
                multicast_ip: None,
                max_bandwidth: None,
                publisher_count: None,
                subscriber_count: None,
                owner: None,
                private: None,
                max_publishers: Some(3),
                max_subscribers: None,
                feed_count: None,
                expected_private_caps_hash: Some(MulticastGroup::private_caps_hash(true, 2, 10)),
                autosubscribe: None,
                expected_code: None,
                builder_bond: None,
            }))
            .returning(move |_| Ok(signature));

        let mut output = Vec::new();
        let res = block_on(
            UpdateMulticastGroupCliCommand {
                pubkey: pda_pubkey.to_string(),
                code: None,
                multicast_ip: None,
                max_bandwidth: None,
                publisher_count: None,
                subscriber_count: None,
                owner: None,
                private: None,
                max_publishers: Some(3),
                max_subscribers: None,
                wait: false,
                yes: false,
                feed_count: None,
                autosubscribe: None,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut output,
                &mut "".as_bytes(),
            ),
        );
        assert!(res.is_ok());
        assert_eq!(String::from_utf8(output).unwrap(), EXPECTED_SIGNATURE_STR);
    }

    #[test]
    fn test_cli_multicastgroup_update_with_explicit_owner() {
        let mut client = create_test_client();

        let (pda_pubkey, _bump_seed) = get_multicastgroup_pda(&client.get_program_id(), 1);
        let explicit_owner = Pubkey::new_unique();
        let signature = Signature::from(SIGNATURE_BYTES);
        let multicastgroup = make_multicastgroup(pda_pubkey);

        client
            .expect_check_requirements()
            .with(predicate::eq(CHECK_ID_JSON | CHECK_BALANCE))
            .returning(|_| Ok(()));
        client
            .expect_get_multicastgroup()
            .with(predicate::eq(GetMulticastGroupCommand {
                pubkey_or_code: pda_pubkey.to_string(),
            }))
            .returning(move |_| Ok((pda_pubkey, multicastgroup.clone())));
        client
            .expect_update_multicastgroup()
            .with(predicate::eq(UpdateMulticastGroupCommand {
                pubkey: pda_pubkey,
                code: None,
                multicast_ip: None,
                max_bandwidth: None,
                publisher_count: None,
                subscriber_count: None,
                owner: Some(explicit_owner),
                private: None,
                max_publishers: None,
                max_subscribers: None,
                feed_count: None,
                expected_private_caps_hash: None,
                autosubscribe: None,
                expected_code: None,
                builder_bond: None,
            }))
            .returning(move |_| Ok(signature));

        let mut output = Vec::new();
        let ctx = cli_context_default_for_tests();
        let res = block_on(
            UpdateMulticastGroupCliCommand {
                pubkey: pda_pubkey.to_string(),
                code: None,
                multicast_ip: None,
                max_bandwidth: None,
                publisher_count: None,
                subscriber_count: None,
                owner: Some(explicit_owner.to_string()),
                private: None,
                max_publishers: None,
                max_subscribers: None,
                wait: false,
                yes: false,
                feed_count: None,
                autosubscribe: None,
            }
            .execute(&ctx, &client, &mut output, &mut "".as_bytes()),
        );
        assert!(res.is_ok());
        assert_eq!(String::from_utf8(output).unwrap(), EXPECTED_SIGNATURE_STR);
    }

    #[test]
    fn test_cli_multicastgroup_update_owner_me() {
        let mut client = create_test_client();

        let (pda_pubkey, _bump_seed) = get_multicastgroup_pda(&client.get_program_id(), 1);
        // The payer configured in create_test_client()
        let payer = Pubkey::from_str_const("DDddB7bhR9azxLAUEH7ZVtW168wRdreiDKhi4McDfKZt");
        let signature = Signature::from(SIGNATURE_BYTES);
        let multicastgroup = make_multicastgroup(pda_pubkey);

        client
            .expect_check_requirements()
            .with(predicate::eq(CHECK_ID_JSON | CHECK_BALANCE))
            .returning(|_| Ok(()));
        client
            .expect_get_multicastgroup()
            .with(predicate::eq(GetMulticastGroupCommand {
                pubkey_or_code: pda_pubkey.to_string(),
            }))
            .returning(move |_| Ok((pda_pubkey, multicastgroup.clone())));
        client
            .expect_update_multicastgroup()
            .with(predicate::eq(UpdateMulticastGroupCommand {
                pubkey: pda_pubkey,
                code: None,
                multicast_ip: None,
                max_bandwidth: None,
                publisher_count: None,
                subscriber_count: None,
                owner: Some(payer),
                private: None,
                max_publishers: None,
                max_subscribers: None,
                feed_count: None,
                expected_private_caps_hash: None,
                autosubscribe: None,
                expected_code: None,
                builder_bond: None,
            }))
            .returning(move |_| Ok(signature));

        let mut output = Vec::new();
        let ctx = cli_context_default_for_tests();
        let res = block_on(
            UpdateMulticastGroupCliCommand {
                pubkey: pda_pubkey.to_string(),
                code: None,
                multicast_ip: None,
                max_bandwidth: None,
                publisher_count: None,
                subscriber_count: None,
                owner: Some("me".to_string()),
                private: None,
                max_publishers: None,
                max_subscribers: None,
                wait: false,
                yes: false,
                feed_count: None,
                autosubscribe: None,
            }
            .execute(&ctx, &client, &mut output, &mut "".as_bytes()),
        );
        assert!(res.is_ok());
        assert_eq!(String::from_utf8(output).unwrap(), EXPECTED_SIGNATURE_STR);
    }

    #[test]
    fn test_cli_multicastgroup_update_private_asks_when_the_group_has_members() {
        let mut client = create_test_client();
        let (pda_pubkey, _) = get_multicastgroup_pda(&client.get_program_id(), 1);
        let multicastgroup = make_multicastgroup(pda_pubkey);
        client.expect_check_requirements().returning(|_| Ok(()));
        client
            .expect_get_multicastgroup()
            .returning(move |_| Ok((pda_pubkey, multicastgroup.clone())));
        client
            .expect_list_feed()
            .returning(|_| Ok(std::collections::HashMap::new()));
        client.expect_update_multicastgroup().never();

        let mut output = Vec::new();
        let err = block_on(
            UpdateMulticastGroupCliCommand {
                pubkey: pda_pubkey.to_string(),
                code: None,
                multicast_ip: None,
                max_bandwidth: None,
                publisher_count: None,
                subscriber_count: None,
                owner: None,
                private: Some(true),
                max_publishers: None,
                max_subscribers: None,
                wait: false,
                yes: false,
                feed_count: None,
                autosubscribe: None,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut output,
                &mut "n\n".as_bytes(),
            ),
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "the answer was not y, so nothing was changed"
        );
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "Multicast group test has 5 publisher(s) and 10 subscriber(s). Their access passes keep the multicast user counts they have now until these users disconnect.\nSet private to true? [y/N]: \n"
        );
    }

    #[test]
    fn test_cli_multicastgroup_update_private_refuses_a_group_that_a_feed_lists() {
        let mut client = create_test_client();
        let (pda_pubkey, _) = get_multicastgroup_pda(&client.get_program_id(), 1);
        let multicastgroup = make_multicastgroup(pda_pubkey);
        let feed_pk = Pubkey::new_unique();
        client.expect_check_requirements().returning(|_| Ok(()));
        client
            .expect_get_multicastgroup()
            .returning(move |_| Ok((pda_pubkey, multicastgroup.clone())));
        client.expect_list_feed().returning(move |_| {
            Ok(std::collections::HashMap::from([(
                feed_pk,
                doublezero_sdk::Feed {
                    name: "solana-shreds-full-ewr".to_string(),
                    groups: vec![pda_pubkey],
                    ..Default::default()
                },
            )]))
        });
        client.expect_update_multicastgroup().never();

        let err = block_on(
            UpdateMulticastGroupCliCommand {
                pubkey: pda_pubkey.to_string(),
                code: None,
                multicast_ip: None,
                max_bandwidth: None,
                publisher_count: None,
                subscriber_count: None,
                owner: None,
                private: Some(true),
                max_publishers: None,
                max_subscribers: None,
                wait: false,
                yes: false,
                feed_count: None,
                autosubscribe: None,
            }
            .execute(
                &cli_context_default_for_tests(),
                &client,
                &mut Vec::new(),
                &mut "y\n".as_bytes(),
            ),
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("multicast group test is listed by feed(s) solana-shreds-full-ewr ({feed_pk}). Remove it from those feeds before you mark it private")
        );
    }
}
