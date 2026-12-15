use std::net::Ipv4Addr;

use doublezero_serviceability::processors::multicastgroup::allowlist::publisher::remove::RemoveMulticastGroupPubAllowlistArgs;
use doublezero_serviceability_instruction::multicastgroup::remove_multicast_group_pub_allowlist;
use solana_sdk::{pubkey::Pubkey, signature::Signature};

use crate::{
    commands::multicastgroup::{
        allowlist::resolve_publisher_removal_pda, get::GetMulticastGroupCommand,
    },
    DoubleZeroClient,
};

#[derive(Debug, PartialEq, Clone)]
pub struct RemoveMulticastGroupPubAllowlistCommand {
    pub pubkey_or_code: String,
    pub client_ip: Ipv4Addr,
    pub user_payer: Pubkey,
    pub access_pass: Option<Pubkey>,
}

impl RemoveMulticastGroupPubAllowlistCommand {
    pub fn execute(&self, client: &dyn DoubleZeroClient) -> eyre::Result<Signature> {
        let (mgroup_pubkey, _mgroup) = GetMulticastGroupCommand {
            pubkey_or_code: self.pubkey_or_code.clone(),
        }
        .execute(client)?;

        let accesspass_pk = resolve_publisher_removal_pda(
            client,
            &mgroup_pubkey,
            &self.client_ip,
            &self.user_payer,
            self.access_pass,
        )?;

        client.send_transaction(remove_multicast_group_pub_allowlist(
            &client.get_program_id(),
            &client.get_payer(),
            &mgroup_pubkey,
            &accesspass_pk,
            RemoveMulticastGroupPubAllowlistArgs {
                client_ip: self.client_ip,
                user_payer: self.user_payer,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        commands::multicastgroup::allowlist::publisher::remove::RemoveMulticastGroupPubAllowlistCommand,
        tests::utils::create_test_client, DoubleZeroClient,
    };
    use doublezero_serviceability::{
        pda::get_accesspass_pda,
        processors::multicastgroup::allowlist::publisher::remove::RemoveMulticastGroupPubAllowlistArgs,
        state::{
            accountdata::AccountData,
            accounttype::AccountType,
            multicastgroup::{MulticastGroup, MulticastGroupStatus},
        },
    };
    use doublezero_serviceability_instruction::multicastgroup::remove_multicast_group_pub_allowlist;
    use mockall::predicate;
    use solana_sdk::{pubkey::Pubkey, signature::Signature};
    use std::net::Ipv4Addr;

    #[test]
    fn test_commands_multicastgroup_allowlist_publisher_remove() {
        let mut client = create_test_client();

        let pubkey = Pubkey::new_unique();
        let mgroup = MulticastGroup {
            account_type: AccountType::MulticastGroup,
            index: 1,
            bump_seed: 1,
            owner: Pubkey::new_unique(),
            tenant_pk: Pubkey::new_unique(),
            multicast_ip: [239, 1, 1, 1].into(),
            max_bandwidth: 1000,
            status: MulticastGroupStatus::Activated,
            code: "test_code".to_string(),
            publisher_count: 5,
            subscriber_count: 10,
            bond_ref: Pubkey::default(),
            private: false,
            max_publishers: 0,
            max_subscribers: 0,
            feed_count: 0,
            autosubscribe: 0,
        };

        let cloned_mgroup = mgroup.clone();
        client
            .expect_get()
            .with(predicate::eq(pubkey))
            .returning(move |_| Ok(AccountData::MulticastGroup(cloned_mgroup.clone())));
        // AccessPass PDA lookups in resolve_accesspass_pda — no account found, use static PDA
        client
            .expect_get()
            .returning(|_| Err(eyre::eyre!("account not found")));
        let cloned_mgroup = mgroup.clone();
        client
            .expect_gets()
            .with(predicate::eq(AccountType::MulticastGroup))
            .returning(move |_| {
                let mut map = std::collections::HashMap::new();
                map.insert(pubkey, AccountData::MulticastGroup(cloned_mgroup.clone()));
                Ok(map)
            });
        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let client_ip: Ipv4Addr = [192, 168, 1, 1].into();
        // `user_payer` is deliberately distinct from the group pubkey so the assertion below
        // catches a swap between the mgroup and user_payer account metas.
        let user_payer = Pubkey::new_unique();
        // No dynamic (`0.0.0.0`) pass is seeded above, so resolve_accesspass_pda falls back to
        // the static PDA.
        let (accesspass_pk, _) = get_accesspass_pda(&program_id, &client_ip, &user_payer);
        let expected = remove_multicast_group_pub_allowlist(
            &program_id,
            &payer,
            &pubkey,
            &accesspass_pk,
            RemoveMulticastGroupPubAllowlistArgs {
                client_ip,
                user_payer,
            },
        );
        client
            .expect_send_transaction()
            .with(predicate::eq(expected))
            .returning(|_| Ok(Signature::new_unique()));

        // remove publisher with valid code
        let res = RemoveMulticastGroupPubAllowlistCommand {
            pubkey_or_code: "test_code".to_string(),
            client_ip,
            user_payer,
            access_pass: None,
        }
        .execute(&client);
        assert!(res.is_ok());

        // error attempting to remove publisher with code containing invalid char
        let res = RemoveMulticastGroupPubAllowlistCommand {
            pubkey_or_code: "test^code".to_string(),
            client_ip,
            user_payer,
            access_pass: None,
        }
        .execute(&client);
        assert!(res.is_err());
    }
}
