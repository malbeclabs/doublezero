//! Integration tests for a transit device without a public IP (0.0.0.0): CreateDevice and
//! UpdateDevice accept it only for a transit device. CreateIbrlUser refuses any user on a transit
//! device, and UpdateDevice refuses to make a device with users a transit device.

use doublezero_serviceability::{
    error::DoubleZeroError,
    instructions::*,
    pda::*,
    processors::{
        accesspass::set::SetAccessPassArgs,
        device::{create::DeviceCreateArgs, update::DeviceUpdateArgs},
        user::create::UserCreateIbrlArgs,
    },
    resource::ResourceType,
    state::{
        accesspass::AccessPassType,
        device::*,
        user::{UserCYOA, UserType},
    },
};
use solana_program_test::*;
use solana_sdk::{
    hash::Hash,
    instruction::{AccountMeta, InstructionError},
    pubkey::Pubkey,
    signature::Keypair,
    signer::Signer,
    transaction::TransactionError,
};
use std::net::Ipv4Addr;

mod test_helpers;
use test_helpers::*;

const PUBLIC_IP: Ipv4Addr = Ipv4Addr::new(1, 2, 3, 4);

fn assert_error(result: Result<(), BanksClientError>, expected: DoubleZeroError, context: &str) {
    let name = format!("{expected:?}");
    let code = custom_code(expected);
    match result {
        Err(BanksClientError::TransactionError(TransactionError::InstructionError(
            0,
            InstructionError::Custom(got),
        ))) if got == code => {}
        _ => panic!("{context}: expected {name} (Custom({code})), got {result:?}"),
    }
}

struct Setup {
    banks_client: BanksClient,
    payer: Keypair,
    program_id: Pubkey,
    recent_blockhash: Hash,
    globalstate_pubkey: Pubkey,
    contributor_pubkey: Pubkey,
    device_pubkey: Pubkey,
    tunnel_ids_pda: Pubkey,
    dz_prefix_pda: Pubkey,
    create_accounts: Vec<AccountMeta>,
}

async fn setup() -> Setup {
    let (mut banks_client, payer, program_id, globalstate_pubkey, globalconfig_pubkey) =
        setup_program_with_globalconfig().await;
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    let (location_pubkey, exchange_pubkey, contributor_pubkey) = setup_device_prerequisites(
        &mut banks_client,
        recent_blockhash,
        program_id,
        globalstate_pubkey,
        globalconfig_pubkey,
        &payer,
    )
    .await;

    let globalstate_account = get_globalstate(&mut banks_client, globalstate_pubkey).await;
    let (device_pubkey, _) = get_device_pda(&program_id, globalstate_account.account_index + 1);
    let (tunnel_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device_pubkey, 0));
    let (dz_prefix_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device_pubkey, 0));

    Setup {
        banks_client,
        payer,
        program_id,
        recent_blockhash,
        globalstate_pubkey,
        contributor_pubkey,
        device_pubkey,
        tunnel_ids_pda,
        dz_prefix_pda,
        create_accounts: vec![
            AccountMeta::new(device_pubkey, false),
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(globalconfig_pubkey, false),
            AccountMeta::new(tunnel_ids_pda, false),
            AccountMeta::new(dz_prefix_pda, false),
        ],
    }
}

fn create_args(device_type: DeviceType, public_ip: Ipv4Addr) -> DoubleZeroInstruction {
    DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
        code: "dz1".to_string(),
        device_type,
        public_ip,
        dz_prefixes: "110.1.0.0/23".parse().unwrap(),
        metrics_publisher_pk: Pubkey::default(),
        mgmt_vrf: "mgmt".to_string(),
        desired_status: Some(DeviceDesiredStatus::Activated),
        resource_count: 2,
        agent_ip: Ipv4Addr::UNSPECIFIED,
    })
}

impl Setup {
    fn update_accounts(&self) -> Vec<AccountMeta> {
        vec![
            AccountMeta::new(self.device_pubkey, false),
            AccountMeta::new(self.contributor_pubkey, false),
            AccountMeta::new(self.globalstate_pubkey, false),
        ]
    }

    async fn try_create(
        &mut self,
        device_type: DeviceType,
        public_ip: Ipv4Addr,
    ) -> Result<(), BanksClientError> {
        try_execute_transaction(
            &mut self.banks_client,
            self.recent_blockhash,
            self.program_id,
            create_args(device_type, public_ip),
            self.create_accounts.clone(),
            &self.payer,
        )
        .await
    }

    async fn try_update(&mut self, args: DeviceUpdateArgs) -> Result<(), BanksClientError> {
        let accounts = self.update_accounts();
        try_execute_transaction(
            &mut self.banks_client,
            self.recent_blockhash,
            self.program_id,
            DoubleZeroInstruction::UpdateDevice(args),
            accounts,
            &self.payer,
        )
        .await
    }

    async fn device(&mut self) -> Device {
        get_device(&mut self.banks_client, self.device_pubkey)
            .await
            .expect("Device not found")
    }
}

#[tokio::test]
async fn test_transit_device_create_without_public_ip() {
    let mut s = setup().await;
    s.try_create(DeviceType::Transit, Ipv4Addr::UNSPECIFIED)
        .await
        .unwrap();

    let device = s.device().await;
    assert_eq!(device.device_type, DeviceType::Transit);
    assert_eq!(device.public_ip, Ipv4Addr::UNSPECIFIED);
}

#[tokio::test]
async fn test_hybrid_and_edge_device_create_require_public_ip() {
    let mut s = setup().await;
    for device_type in [DeviceType::Hybrid, DeviceType::Edge] {
        let result = s.try_create(device_type, Ipv4Addr::UNSPECIFIED).await;
        assert_error(
            result,
            DoubleZeroError::InvalidPublicIp,
            &format!("CreateDevice {device_type} without public IP"),
        );
    }
    let device_account = s.banks_client.get_account(s.device_pubkey).await.unwrap();
    assert!(device_account.is_none(), "no device may be created");
}

#[tokio::test]
async fn test_transit_device_update_removes_and_restores_public_ip() {
    let mut s = setup().await;
    s.try_create(DeviceType::Transit, PUBLIC_IP).await.unwrap();
    let created = s.device().await;

    // Remove: 0.0.0.0 is stored and nothing else changes.
    s.try_update(DeviceUpdateArgs {
        public_ip: Some(Ipv4Addr::UNSPECIFIED),
        ..DeviceUpdateArgs::default()
    })
    .await
    .unwrap();
    assert_eq!(
        s.device().await,
        Device {
            public_ip: Ipv4Addr::UNSPECIFIED,
            ..created.clone()
        }
    );

    // Restore it.
    s.try_update(DeviceUpdateArgs {
        public_ip: Some(PUBLIC_IP),
        ..DeviceUpdateArgs::default()
    })
    .await
    .unwrap();
    assert_eq!(s.device().await, created);
}

#[tokio::test]
async fn test_device_update_refuses_hybrid_without_public_ip() {
    let mut s = setup().await;
    s.try_create(DeviceType::Hybrid, PUBLIC_IP).await.unwrap();

    // A hybrid device cannot drop its public IP.
    let result = s
        .try_update(DeviceUpdateArgs {
            public_ip: Some(Ipv4Addr::UNSPECIFIED),
            ..DeviceUpdateArgs::default()
        })
        .await;
    assert_error(
        result,
        DoubleZeroError::InvalidPublicIp,
        "UpdateDevice hybrid public_ip 0.0.0.0",
    );
    assert_eq!(s.device().await.public_ip, PUBLIC_IP);
}

#[tokio::test]
async fn test_device_update_refuses_transit_to_hybrid_without_public_ip() {
    let mut s = setup().await;
    s.try_create(DeviceType::Transit, Ipv4Addr::UNSPECIFIED)
        .await
        .unwrap();

    // A transit device without a public IP cannot become a hybrid or edge device.
    for device_type in [DeviceType::Hybrid, DeviceType::Edge] {
        let result = s
            .try_update(DeviceUpdateArgs {
                device_type: Some(device_type),
                ..DeviceUpdateArgs::default()
            })
            .await;
        assert_error(
            result,
            DoubleZeroError::InvalidPublicIp,
            &format!("UpdateDevice to {device_type} without public IP"),
        );
    }

    // It can when the same update sets a public IP.
    s.try_update(DeviceUpdateArgs {
        device_type: Some(DeviceType::Hybrid),
        public_ip: Some(PUBLIC_IP),
        ..DeviceUpdateArgs::default()
    })
    .await
    .unwrap();
    let device = s.device().await;
    assert_eq!(
        (device.device_type, device.public_ip),
        (DeviceType::Hybrid, PUBLIC_IP)
    );
}

impl Setup {
    /// Sets an access pass for `client_ip` and returns the IBRL user PDA and the
    /// CreateIbrlUser accounts for it.
    async fn user_accounts(&mut self, client_ip: Ipv4Addr) -> (Pubkey, Vec<AccountMeta>) {
        let (accesspass_pubkey, _) =
            get_accesspass_pda(&self.program_id, &client_ip, &self.payer.pubkey());
        execute_transaction(
            &mut self.banks_client,
            self.recent_blockhash,
            self.program_id,
            DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
                accesspass_type: AccessPassType::Prepaid,
                client_ip,
                last_access_epoch: 9999,
                allow_multiple_ip: false,
                max_unicast_users: 1,
                max_public_multicast_users: 1,
                private_group_users: 0,
            }),
            vec![
                AccountMeta::new(accesspass_pubkey, false),
                AccountMeta::new(self.globalstate_pubkey, false),
                AccountMeta::new(self.payer.pubkey(), false),
            ],
            &self.payer,
        )
        .await;

        let (user_pubkey, _) = get_user_pda(&self.program_id, &client_ip, UserType::IBRL);
        let (user_tunnel_block_pda, _, _) =
            get_resource_extension_pda(&self.program_id, ResourceType::UserTunnelBlock);
        let (multicast_publisher_block_pda, _, _) =
            get_resource_extension_pda(&self.program_id, ResourceType::MulticastPublisherBlock);
        (
            user_pubkey,
            vec![
                AccountMeta::new(user_pubkey, false),
                AccountMeta::new(self.device_pubkey, false),
                AccountMeta::new(accesspass_pubkey, false),
                AccountMeta::new(self.globalstate_pubkey, false),
                AccountMeta::new(user_tunnel_block_pda, false),
                AccountMeta::new(multicast_publisher_block_pda, false),
                AccountMeta::new(self.tunnel_ids_pda, false),
                AccountMeta::new(self.dz_prefix_pda, false),
            ],
        )
    }

    async fn try_create_user(
        &mut self,
        client_ip: Ipv4Addr,
        accounts: Vec<AccountMeta>,
    ) -> Result<(), BanksClientError> {
        try_execute_transaction(
            &mut self.banks_client,
            self.recent_blockhash,
            self.program_id,
            DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
                client_ip,
                user_type: UserType::IBRL,
                cyoa_type: UserCYOA::GREOverDIA,
                tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
                dz_prefix_count: 1,
                ip_proof: None,
            }),
            accounts,
            &self.payer,
        )
        .await
    }
}

#[tokio::test]
async fn test_user_create_refuses_transit_device() {
    let mut s = setup().await;
    // The payer is on the QA and foundation allowlists, so max_users = 0 does not stop it.
    let globalstate = get_globalstate(&mut s.banks_client, s.globalstate_pubkey).await;
    assert!(globalstate.qa_allowlist.contains(&s.payer.pubkey()));
    assert!(globalstate.foundation_allowlist.contains(&s.payer.pubkey()));

    for public_ip in [Ipv4Addr::UNSPECIFIED, PUBLIC_IP] {
        s.try_create(DeviceType::Transit, public_ip).await.unwrap();
        assert_eq!(s.device().await.max_users, 0);

        let client_ip: Ipv4Addr = [100, 0, 0, 1].into();
        let (user_pubkey, accounts) = s.user_accounts(client_ip).await;
        let result = s.try_create_user(client_ip, accounts.clone()).await;
        assert_error(
            result,
            DoubleZeroError::UserOnTransitDevice,
            &format!("CreateIbrlUser on a transit device with public IP {public_ip}"),
        );
        let user_account = s.banks_client.get_account(user_pubkey).await.unwrap();
        assert!(user_account.is_none(), "no user may be created");

        if public_ip.is_unspecified() {
            // Start again with a transit device that has a public IP.
            s = setup().await;
            continue;
        }

        // The same payer and accounts succeed once the device is a hybrid device: the device
        // type is the only thing that refused the user.
        s.try_update(DeviceUpdateArgs {
            device_type: Some(DeviceType::Hybrid),
            ..DeviceUpdateArgs::default()
        })
        .await
        .unwrap();
        s.try_create_user(client_ip, accounts).await.unwrap();
        assert_eq!(s.device().await.users_count, 1);

        // A device with users cannot become a transit device.
        let result = s
            .try_update(DeviceUpdateArgs {
                device_type: Some(DeviceType::Transit),
                ..DeviceUpdateArgs::default()
            })
            .await;
        assert_error(
            result,
            DoubleZeroError::UserOnTransitDevice,
            "UpdateDevice to transit with a user",
        );

        // Zeroing the user count in the same update does not get around it: the check reads
        // the stored count. The payer is privileged, so it may set users_count.
        let result = s
            .try_update(DeviceUpdateArgs {
                device_type: Some(DeviceType::Transit),
                users_count: Some(0),
                unicast_users_count: Some(0),
                ..DeviceUpdateArgs::default()
            })
            .await;
        assert_error(
            result,
            DoubleZeroError::UserOnTransitDevice,
            "UpdateDevice to transit that also zeroes users_count",
        );
        let device = s.device().await;
        assert_eq!(
            (device.device_type, device.users_count),
            (DeviceType::Hybrid, 1)
        );
    }
}
