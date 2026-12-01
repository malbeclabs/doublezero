use std::net::Ipv4Addr;

use doublezero_serviceability::processors::accesspass::{
    add_feed::AddAccessPassFeedArgs, set_feeds::FeedSeatConfig,
};
use doublezero_serviceability_instruction::accesspass::add_access_pass_feed;
use solana_sdk::{pubkey::Pubkey, signature::Signature};

use crate::{commands::accesspass::set_feeds::FeedSeatProvision, DoubleZeroClient};

/// Add one feed seat to an EdgeSeat access pass, or replace the seat of a feed the pass already
/// holds. The program keeps every other seat on the pass as it is, so the caller sends only this
/// seat.
///
/// Gated on `ACCESS_PASS_ADMIN`.
#[derive(Debug, PartialEq, Clone)]
pub struct AddAccessPassFeedCommand {
    pub client_ip: Ipv4Addr,
    pub user_payer: Pubkey,
    pub seat: FeedSeatProvision,
}

impl AddAccessPassFeedCommand {
    pub fn execute(&self, client: &dyn DoubleZeroClient) -> eyre::Result<Signature> {
        client.send_transaction(add_access_pass_feed(
            &client.get_program_id(),
            &client.get_payer(),
            &self.seat.feed_key,
            AddAccessPassFeedArgs {
                client_ip: self.client_ip,
                user_payer: self.user_payer,
                seat: FeedSeatConfig {
                    max_users: self.seat.max_users,
                    max_future_users: self.seat.max_future_users,
                    anniversary_day: self.seat.anniversary_day,
                    window_end: self.seat.window_end,
                    terminates_at: self.seat.terminates_at,
                },
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        commands::accesspass::{add_feed::AddAccessPassFeedCommand, set_feeds::FeedSeatProvision},
        tests::utils::create_test_client,
        DoubleZeroClient,
    };
    use doublezero_serviceability::processors::accesspass::{
        add_feed::AddAccessPassFeedArgs, set_feeds::FeedSeatConfig,
    };
    use doublezero_serviceability_instruction::accesspass::add_access_pass_feed;
    use mockall::predicate;
    use solana_sdk::{pubkey::Pubkey, signature::Signature};
    use std::net::Ipv4Addr;

    #[test]
    fn test_commands_add_accesspass_feed_command() {
        let mut client = create_test_client();
        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let client_ip = Ipv4Addr::new(10, 0, 0, 1);
        let user_payer = Pubkey::new_unique();
        let feed_key = Pubkey::new_unique();

        let expected = add_access_pass_feed(
            &program_id,
            &payer,
            &feed_key,
            AddAccessPassFeedArgs {
                client_ip,
                user_payer,
                seat: FeedSeatConfig {
                    max_users: 2,
                    max_future_users: 3,
                    anniversary_day: 15,
                    window_end: 1_900_000_000,
                    terminates_at: 1_900_000_000,
                },
            },
        );
        client
            .expect_send_transaction()
            .with(predicate::eq(expected))
            .times(1)
            .returning(|_| Ok(Signature::new_unique()));

        let res = AddAccessPassFeedCommand {
            client_ip,
            user_payer,
            seat: FeedSeatProvision {
                feed_key,
                max_users: 2,
                max_future_users: 3,
                anniversary_day: 15,
                window_end: 1_900_000_000,
                terminates_at: 1_900_000_000,
            },
        }
        .execute(&client);
        assert!(res.is_ok());
    }
}
