use std::net::Ipv4Addr;

use doublezero_serviceability::processors::accesspass::set_feed_caps::SetAccessPassFeedCapsArgs;
use doublezero_serviceability_instruction::accesspass::set_access_pass_feed_caps;
use solana_sdk::{pubkey::Pubkey, signature::Signature};

use crate::DoubleZeroClient;

/// Set the current and future caps of one feed seat on an EdgeSeat access pass. The program keeps
/// the seat's dates and live count, keeps every other seat as it is, and sets the multicast user
/// cap of the pass to the sum of the seat caps.
///
/// Gated on `ACCESS_PASS_ADMIN`.
#[derive(Debug, PartialEq, Clone)]
pub struct SetAccessPassFeedCapsCommand {
    pub client_ip: Ipv4Addr,
    pub user_payer: Pubkey,
    pub feed_key: Pubkey,
    pub max_users: u8,
    pub max_future_users: u8,
}

impl SetAccessPassFeedCapsCommand {
    pub fn execute(&self, client: &dyn DoubleZeroClient) -> eyre::Result<Signature> {
        client.send_transaction(set_access_pass_feed_caps(
            &client.get_program_id(),
            &client.get_payer(),
            SetAccessPassFeedCapsArgs {
                client_ip: self.client_ip,
                user_payer: self.user_payer,
                feed_key: self.feed_key,
                max_users: self.max_users,
                max_future_users: self.max_future_users,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        commands::accesspass::set_feed_caps::SetAccessPassFeedCapsCommand,
        tests::utils::create_test_client, DoubleZeroClient,
    };
    use doublezero_serviceability::processors::accesspass::set_feed_caps::SetAccessPassFeedCapsArgs;
    use doublezero_serviceability_instruction::accesspass::set_access_pass_feed_caps;
    use mockall::predicate;
    use solana_sdk::{pubkey::Pubkey, signature::Signature};
    use std::net::Ipv4Addr;

    #[test]
    fn test_commands_set_accesspass_feed_caps_command() {
        let mut client = create_test_client();
        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let client_ip = Ipv4Addr::new(10, 0, 0, 1);
        let user_payer = Pubkey::new_unique();
        let feed_key = Pubkey::new_unique();

        let expected = set_access_pass_feed_caps(
            &program_id,
            &payer,
            SetAccessPassFeedCapsArgs {
                client_ip,
                user_payer,
                feed_key,
                max_users: 3,
                max_future_users: 5,
            },
        );
        client
            .expect_send_transaction()
            .with(predicate::eq(expected))
            .times(1)
            .returning(|_| Ok(Signature::new_unique()));

        let res = SetAccessPassFeedCapsCommand {
            client_ip,
            user_payer,
            feed_key,
            max_users: 3,
            max_future_users: 5,
        }
        .execute(&client);
        assert!(res.is_ok());
    }
}
