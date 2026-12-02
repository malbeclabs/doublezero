use std::net::Ipv4Addr;

use doublezero_serviceability::processors::accesspass::remove_feed::RemoveAccessPassFeedArgs;
use doublezero_serviceability_instruction::accesspass::remove_access_pass_feed;
use solana_sdk::{pubkey::Pubkey, signature::Signature};

use crate::DoubleZeroClient;

/// Remove the seat of one feed from an EdgeSeat access pass. The program keeps every other seat
/// on the pass as it is and reads no dates, so an ended seat never blocks the removal. The feed
/// is named by its key, so its account need not exist.
///
/// Gated on `ACCESS_PASS_ADMIN`.
#[derive(Debug, PartialEq, Clone)]
pub struct RemoveAccessPassFeedCommand {
    pub client_ip: Ipv4Addr,
    pub user_payer: Pubkey,
    pub feed_key: Pubkey,
}

impl RemoveAccessPassFeedCommand {
    pub fn execute(&self, client: &dyn DoubleZeroClient) -> eyre::Result<Signature> {
        client.send_transaction(remove_access_pass_feed(
            &client.get_program_id(),
            &client.get_payer(),
            RemoveAccessPassFeedArgs {
                client_ip: self.client_ip,
                user_payer: self.user_payer,
                feed_key: self.feed_key,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        commands::accesspass::remove_feed::RemoveAccessPassFeedCommand,
        tests::utils::create_test_client, DoubleZeroClient,
    };
    use doublezero_serviceability::processors::accesspass::remove_feed::RemoveAccessPassFeedArgs;
    use doublezero_serviceability_instruction::accesspass::remove_access_pass_feed;
    use mockall::predicate;
    use solana_sdk::{pubkey::Pubkey, signature::Signature};
    use std::net::Ipv4Addr;

    #[test]
    fn test_commands_remove_accesspass_feed_command() {
        let mut client = create_test_client();
        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let client_ip = Ipv4Addr::new(10, 0, 0, 1);
        let user_payer = Pubkey::new_unique();
        let feed_key = Pubkey::new_unique();

        let expected = remove_access_pass_feed(
            &program_id,
            &payer,
            RemoveAccessPassFeedArgs {
                client_ip,
                user_payer,
                feed_key,
            },
        );
        client
            .expect_send_transaction()
            .with(predicate::eq(expected))
            .times(1)
            .returning(|_| Ok(Signature::new_unique()));

        let res = RemoveAccessPassFeedCommand {
            client_ip,
            user_payer,
            feed_key,
        }
        .execute(&client);
        assert!(res.is_ok());
    }
}
