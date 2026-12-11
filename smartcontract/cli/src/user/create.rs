use crate::{
    doublezerocommand::CliCommand,
    helpers::parse_pubkey,
    requirements::{CHECK_BALANCE, CHECK_ID_JSON},
    validators::validate_pubkey_or_code,
};
use clap::Args;
use doublezero_cli_core::CliContext;
use doublezero_sdk::{
    commands::{
        accesspass::get::ResolveAccessPassCommand,
        device::get::GetDeviceCommand,
        tenant::get::GetTenantCommand,
        user::{create::CreateIbrlUserCommand, get::GetUserCommand},
    },
    UserCYOA, UserType,
};
use solana_sdk::pubkey::Pubkey;
use std::{io::Write, net::Ipv4Addr};

#[derive(Args, Debug)]
pub struct CreateIbrlUserCliCommand {
    /// Device Pubkey or code to associate with the user
    #[arg(long, value_parser = validate_pubkey_or_code)]
    pub device: String,
    /// Client IP address in IPv4 format
    #[arg(long)]
    pub client_ip: Ipv4Addr,
    /// Allocate a new address for the user
    #[arg(short, long, default_value_t = false)]
    pub allocate_addr: bool,
    /// Tenant Pubkey or code (optional)
    #[arg(long, value_parser = validate_pubkey_or_code)]
    pub tenant: Option<String>,
    /// Wait for the user to be activated
    #[arg(short, long, default_value_t = false)]
    pub wait: bool,
}

impl CreateIbrlUserCliCommand {
    pub async fn execute<C: CliCommand, W: Write>(
        self,
        _ctx: &CliContext,
        client: &C,
        out: &mut W,
    ) -> eyre::Result<()> {
        // Check requirements
        client.check_requirements(CHECK_ID_JSON | CHECK_BALANCE)?;

        let device_pk = match parse_pubkey(&self.device) {
            Some(pk) => pk,
            None => {
                let (pubkey, _) = client
                    .get_device(GetDeviceCommand {
                        pubkey_or_code: self.device.clone(),
                    })
                    .map_err(|_| eyre::eyre!("Device not found"))?;
                pubkey
            }
        };

        let accesspass = client
            .resolve_accesspass(ResolveAccessPassCommand {
                client_ip: self.client_ip,
                user_payer: client.get_payer(),
            })?
            .map(|(_, ap)| ap)
            .ok_or_else(|| {
                eyre::eyre!(
                    "No valid AccessPass found for IP: {} user_payer: {}",
                    self.client_ip,
                    client.get_payer()
                )
            })?;

        // Determine tenant: 1) from CLI argument, 2) from config file, 3) from access pass allowlist
        let tenant = self.tenant.or_else(|| {
            accesspass
                .tenant_allowlist
                .first()
                .filter(|pk| **pk != Pubkey::default())
                .map(|pk| pk.to_string())
        });

        let tenant_pk = match tenant {
            None => None,
            Some(tenant_str) => match parse_pubkey(&tenant_str) {
                Some(pk) => Some(pk),
                None => {
                    let (pubkey, _) = client
                        .get_tenant(GetTenantCommand {
                            pubkey_or_code: tenant_str.clone(),
                        })
                        .map_err(|_| eyre::eyre!("Tenant not found"))?;
                    Some(pubkey)
                }
            },
        };

        let (signature, pubkey) = client.create_ibrl_user(CreateIbrlUserCommand {
            user_type: if self.allocate_addr {
                UserType::IBRLWithAllocatedIP
            } else {
                UserType::IBRL
            },
            device_pk,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip: self.client_ip,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            tenant_pk,
            accesspass_pk: None,
            ip_proof: None,
        })?;
        writeln!(out, "Signature: {signature}",)?;

        if self.wait {
            let (_, user) = client.get_user(GetUserCommand { pubkey })?;
            writeln!(out, "Status: {0}", user.status)?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use doublezero_cli_core::testing::{block_on, cli_context_default_for_tests};

    use crate::{
        doublezerocommand::CliCommand,
        requirements::{CHECK_BALANCE, CHECK_ID_JSON},
    };
    use doublezero_sdk::{
        commands::{
            accesspass::get::ResolveAccessPassCommand, device::get::GetDeviceCommand,
            user::create::CreateIbrlUserCommand,
        },
        AccountType, Device, DeviceStatus, DeviceType, UserCYOA, UserType,
    };
    use doublezero_serviceability::{
        pda::{get_accesspass_pda, get_user_old_pda},
        state::accesspass::{AccessPass, AccessPassStatus, AccessPassType},
    };
    use mockall::predicate;
    use solana_sdk::{pubkey::Pubkey, signature::Signature};
    use std::net::Ipv4Addr;

    use crate::{tests::utils::create_test_client, user::create::CreateIbrlUserCliCommand};

    #[test]
    fn test_cli_user_create() {
        let mut client = create_test_client();

        let (pda_pubkey, _bump_seed) = get_user_old_pda(&client.get_program_id(), 1);
        let signature = Signature::from([
            120, 138, 162, 185, 59, 209, 241, 157, 71, 157, 74, 131, 4, 87, 54, 28, 38, 180, 222,
            82, 64, 62, 61, 62, 22, 46, 17, 203, 187, 136, 62, 43, 11, 38, 235, 17, 239, 82, 240,
            139, 130, 217, 227, 214, 9, 242, 141, 223, 94, 29, 184, 110, 62, 32, 87, 137, 63, 139,
            100, 221, 20, 137, 4, 5,
        ]);

        let contributor_pk = Pubkey::from_str_const("HQ3UUt18uJqKaQFJhgV9zaTdQxUZjNrsKFgoEDquBkcx");
        let device_pubkey = Pubkey::from_str_const("11111115RidqCHAoz6dzmXxGcfWLNzevYqNpaRAUo");
        let device = Device {
            account_type: AccountType::Device,
            index: 1,
            bump_seed: 255,
            reference_count: 0,
            code: "device1".to_string(),
            contributor_pk,
            location_pk: Pubkey::new_unique(),
            exchange_pk: Pubkey::new_unique(),
            device_type: DeviceType::Hybrid,
            public_ip: [10, 0, 0, 1].into(),
            dz_prefixes: "10.0.0.1/24,11.0.0.1/24".parse().unwrap(),
            owner: device_pubkey,
            status: DeviceStatus::Activated,
            metrics_publisher_pk: Pubkey::new_unique(),
            mgmt_vrf: "default".to_string(),
            interfaces: vec![],
            max_users: 255,
            users_count: 0,
            device_health: doublezero_serviceability::state::device::DeviceHealth::ReadyForUsers,
            desired_status:
                doublezero_serviceability::state::device::DeviceDesiredStatus::Activated,
            unicast_users_count: 0,
            multicast_subscribers_count: 0,
            max_unicast_users: 0,
            max_multicast_subscribers: 0,
            reserved_seats: 0,
            multicast_publishers_count: 0,
            max_multicast_publishers: 0,
            ..Default::default()
        };

        client
            .expect_check_requirements()
            .with(predicate::eq(CHECK_ID_JSON | CHECK_BALANCE))
            .returning(|_| Ok(()));
        client
            .expect_get_device()
            .with(predicate::eq(GetDeviceCommand {
                pubkey_or_code: "device1".to_string(),
            }))
            .returning(move |_| Ok((device_pubkey, device.clone())));

        let client_ip: Ipv4Addr = [100, 0, 0, 1].into();
        let user_payer = client.get_payer();
        let (accesspass_pubkey, _) =
            get_accesspass_pda(&client.get_program_id(), &client_ip, &user_payer);
        let accesspass = AccessPass {
            account_type: AccountType::AccessPass,
            bump_seed: 255,
            accesspass_type: AccessPassType::Prepaid,
            client_ip,
            user_payer,
            last_access_epoch: 10,
            connection_count: 0,
            status: AccessPassStatus::Connected,
            mgroup_pub_allowlist: vec![],
            mgroup_sub_allowlist: vec![],
            tenant_allowlist: vec![],
            owner: client.get_payer(),
            flags: 0,
            unicast_user_count: 0,
            max_unicast_users: 1,
            public_multicast_user_count: 0,
            max_public_multicast_users: 1,
        };
        client
            .expect_resolve_accesspass()
            .with(predicate::eq(ResolveAccessPassCommand {
                client_ip,
                user_payer,
            }))
            .returning(move |_| Ok(Some((accesspass_pubkey, accesspass.clone()))));

        client
            .expect_create_ibrl_user()
            .with(predicate::eq(CreateIbrlUserCommand {
                user_type: UserType::IBRL,
                device_pk: device_pubkey,
                cyoa_type: UserCYOA::GREOverDIA,
                client_ip: [100, 0, 0, 1].into(),
                tenant_pk: None,
                tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
                accesspass_pk: None,
                ip_proof: None,
            }))
            .times(1)
            .returning(move |_| Ok((signature, pda_pubkey)));

        /*****************************************************************************************************/
        let mut output = Vec::new();
        let ctx = cli_context_default_for_tests();
        let res = block_on(
            CreateIbrlUserCliCommand {
                device: "device1".to_string(),
                client_ip: [100, 0, 0, 1].into(),
                allocate_addr: false,
                tenant: None,
                wait: false,
            }
            .execute(&ctx, &client, &mut output),
        );
        assert!(res.is_ok());
        let output_str = String::from_utf8(output).unwrap();
        assert_eq!(
            output_str,"Signature: 3QnHBSdd4doEF6FgpLCejqEw42UQjfvNhQJwoYDSpoBszpCCqVft4cGoneDCnZ6Ez3ujzavzUu85u6F79WtLhcsv\n"
        );
    }
}
