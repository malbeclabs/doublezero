use crate::{
    commands::multicastgroup::{get::GetMulticastGroupCommand, validate_group_code},
    DoubleZeroClient,
};
use doublezero_serviceability::processors::multicastgroup::update::{
    FeedCountUpdate, MulticastGroupUpdateArgs,
};
use doublezero_serviceability_instruction::multicastgroup::update_multicast_group;
use solana_sdk::{pubkey::Pubkey, signature::Signature};
use std::net::Ipv4Addr;

#[derive(Debug, PartialEq, Clone)]
pub struct UpdateMulticastGroupCommand {
    pub pubkey: Pubkey,
    pub code: Option<String>,
    pub multicast_ip: Option<Ipv4Addr>,
    pub max_bandwidth: Option<u64>,
    pub publisher_count: Option<u32>,
    pub subscriber_count: Option<u32>,
    pub owner: Option<Pubkey>,
    pub private: Option<bool>,
    pub max_publishers: Option<u32>,
    pub max_subscribers: Option<u32>,
    pub feed_count: Option<FeedCountUpdate>,
    pub expected_private_caps_hash: Option<[u8; 32]>,
    pub autosubscribe: Option<u8>,
    /// The group's code as the caller read it. When `code` is set and this is `None`, the command
    /// reads the group to find it. The program refuses the rename when the code differs.
    pub expected_code: Option<String>,
}

impl UpdateMulticastGroupCommand {
    pub fn execute(&self, client: &dyn DoubleZeroClient) -> eyre::Result<Signature> {
        let code = self
            .code
            .as_ref()
            .map(|code| validate_group_code(code))
            .transpose()?;

        // A code change moves the group's code claim, so the program needs the current code. The
        // update pins the read code, so a rename in between fails rather than being undone.
        let read_code = match (&code, &self.expected_code) {
            (Some(_), Some(expected)) => expected.clone(),
            (Some(_), None) => {
                GetMulticastGroupCommand {
                    pubkey_or_code: self.pubkey.to_string(),
                }
                .execute(client)?
                .1
                .code
            }
            (None, _) => String::new(),
        };

        // The builder decides whether the multicast_group_block resource extension is needed and
        // sets `use_onchain_allocation` from `multicast_ip.is_some()`.
        client.send_transaction(update_multicast_group(
            &client.get_program_id(),
            &client.get_payer(),
            &self.pubkey,
            &read_code,
            MulticastGroupUpdateArgs {
                code,
                multicast_ip: self.multicast_ip,
                max_bandwidth: self.max_bandwidth,
                publisher_count: self.publisher_count,
                subscriber_count: self.subscriber_count,
                use_onchain_allocation: self.multicast_ip.is_some(),
                owner: self.owner,
                private: self.private,
                max_publishers: self.max_publishers,
                max_subscribers: self.max_subscribers,
                feed_count: self.feed_count,
                expected_private_caps_hash: self.expected_private_caps_hash,
                autosubscribe: self.autosubscribe,
                expected_code: None,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        commands::multicastgroup::update::UpdateMulticastGroupCommand,
        tests::utils::create_test_client, DoubleZeroClient,
    };
    use doublezero_serviceability::{
        pda::get_location_pda,
        processors::multicastgroup::update::MulticastGroupUpdateArgs,
        state::{accountdata::AccountData, multicastgroup::MulticastGroup},
    };
    use doublezero_serviceability_instruction::multicastgroup::update_multicast_group;
    use mockall::predicate;
    use solana_sdk::signature::Signature;

    #[test]
    fn test_commands_multicastgroup_update_with_multicast_ip() {
        let mut client = create_test_client();

        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let (pda_pubkey, _) = get_location_pda(&program_id, 1);
        // A code change reads the group's current code, so the program can move its claim.
        client
            .expect_get()
            .with(predicate::eq(pda_pubkey))
            .returning(|_| {
                Ok(AccountData::MulticastGroup(MulticastGroup {
                    code: "old_group".to_string(),
                    ..Default::default()
                }))
            });

        let expected = update_multicast_group(
            &program_id,
            &payer,
            &pda_pubkey,
            "old_group",
            MulticastGroupUpdateArgs {
                code: Some("test_group".to_string()),
                multicast_ip: Some("239.0.0.1".parse().unwrap()),
                max_bandwidth: Some(1000),
                publisher_count: Some(10),
                subscriber_count: Some(100),
                use_onchain_allocation: true,
                owner: None,
                private: None,
                max_publishers: None,
                max_subscribers: None,
                feed_count: None,
                expected_private_caps_hash: None,
                autosubscribe: None,
                expected_code: None,
            },
        );
        client
            .expect_send_transaction()
            .with(predicate::eq(expected))
            .returning(|_| Ok(Signature::new_unique()));

        let update_command = UpdateMulticastGroupCommand {
            pubkey: pda_pubkey,
            code: Some("test_group".to_string()),
            multicast_ip: Some("239.0.0.1".parse().unwrap()),
            max_bandwidth: Some(1000),
            publisher_count: Some(10),
            subscriber_count: Some(100),
            owner: None,
            private: None,
            max_publishers: None,
            max_subscribers: None,
            feed_count: None,
            expected_private_caps_hash: None,
            autosubscribe: None,
            expected_code: None,
        };

        let update_invalid_command = UpdateMulticastGroupCommand {
            code: Some("test/group".to_string()),
            ..update_command.clone()
        };

        let res = update_command.execute(&client);
        assert!(res.is_ok());

        let res = update_invalid_command.execute(&client);
        assert!(res.is_err());
    }

    #[test]
    fn test_commands_multicastgroup_update_without_multicast_ip() {
        let mut client = create_test_client();

        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let (pda_pubkey, _) = get_location_pda(&program_id, 1);

        let expected = update_multicast_group(
            &program_id,
            &payer,
            &pda_pubkey,
            "",
            MulticastGroupUpdateArgs {
                code: None,
                multicast_ip: None,
                max_bandwidth: Some(2000),
                publisher_count: None,
                subscriber_count: None,
                use_onchain_allocation: false,
                owner: None,
                private: None,
                max_publishers: None,
                max_subscribers: None,
                feed_count: None,
                expected_private_caps_hash: None,
                autosubscribe: None,
                expected_code: None,
            },
        );
        client
            .expect_send_transaction()
            .with(predicate::eq(expected))
            .returning(|_| Ok(Signature::new_unique()));

        let res = UpdateMulticastGroupCommand {
            pubkey: pda_pubkey,
            code: None,
            multicast_ip: None,
            max_bandwidth: Some(2000),
            publisher_count: None,
            subscriber_count: None,
            owner: None,
            private: None,
            max_publishers: None,
            max_subscribers: None,
            feed_count: None,
            expected_private_caps_hash: None,
            autosubscribe: None,
            expected_code: None,
        }
        .execute(&client);
        assert!(res.is_ok());
    }
}
