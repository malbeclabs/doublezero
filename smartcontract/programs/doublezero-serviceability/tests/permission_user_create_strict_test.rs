//! User-creation privileges under `RequirePermissionAccounts`.
//!
//! `CreateIbrlUser` and `CreateSubscribeUser` let some payers skip a check: the sentinel sets a custom
//! owner, a FOUNDATION or QA holder adds a user to a device that is not activated, and a QA holder
//! skips the seat caps. `UpdateMulticastGroupRoles` lets a FOUNDATION holder act on another
//! owner's pass. These tests check that each privilege goes through `authorize()`: strict mode
//! takes it from a legacy key that holds no Permission account, and a Permission account grants
//! it.

use doublezero_serviceability::{
    entrypoint::process_instruction,
    error::DoubleZeroError,
    instructions::DoubleZeroInstruction,
    pda::{
        get_accesspass_pda, get_contributor_pda, get_device_pda, get_exchange_pda,
        get_globalconfig_pda, get_globalstate_pda, get_location_pda, get_multicastgroup_pda,
        get_permission_pda, get_resource_extension_pda, get_user_pda,
    },
    processors::{
        accesspass::set::SetAccessPassArgs,
        allowlist::qa::add::AddQaAllowlistArgs,
        contributor::create::ContributorCreateArgs,
        device::{create::DeviceCreateArgs, update::DeviceUpdateArgs},
        exchange::create::ExchangeCreateArgs,
        globalstate::{setauthority::SetAuthorityArgs, setfeatureflags::SetFeatureFlagsArgs},
        location::create::LocationCreateArgs,
        multicastgroup::{
            allowlist::publisher::add::AddMulticastGroupPubAllowlistArgs,
            create::MulticastGroupCreateArgs, subscribe::UpdateMulticastGroupRolesArgs,
        },
        permission::{create::PermissionCreateArgs, suspend::PermissionSuspendArgs},
        user::{create::UserCreateIbrlArgs, create_subscribe::UserCreateSubscribeArgs},
    },
    resource::ResourceType,
    state::{
        accesspass::AccessPassType,
        device::{DeviceStatus, DeviceType},
        feature_flags::FeatureFlag,
        permission::permission_flags,
        user::{UserCYOA, UserStatus, UserType},
    },
};
use solana_program::program_error::ProgramError;
use solana_program_test::*;
use solana_sdk::{
    instruction::{AccountMeta, InstructionError},
    pubkey::Pubkey,
    signature::{Keypair, Signer},
    transaction::TransactionError,
};
use std::net::Ipv4Addr;

mod test_helpers;
use test_helpers::*;

struct Fixture {
    banks_client: BanksClient,
    /// Foundation member that built the fixture. It holds no Permission account.
    payer: Keypair,
    program_id: Pubkey,
    globalstate: Pubkey,
    contributor: Pubkey,
    device: Pubkey,
    mgroup: Pubkey,
    user_tunnel_block: Pubkey,
    multicast_publisher_block: Pubkey,
    tunnel_ids: Pubkey,
    dz_prefix_block: Pubkey,
}

fn funded(program_test: &mut ProgramTest, key: &Keypair) {
    program_test.add_account(
        key.pubkey(),
        solana_sdk::account::Account {
            lamports: 10_000_000_000,
            data: vec![],
            owner: solana_sdk_ids::system_program::id(),
            executable: false,
            rent_epoch: 0,
        },
    );
}

/// GlobalState and GlobalConfig, one activated device with room for 128 users, and one
/// activated multicast group. `signers` are funded so they can pay for their own transactions.
async fn setup(signers: &[&Keypair]) -> Fixture {
    let program_id = Pubkey::new_unique();
    let mut program_test = ProgramTest::new(
        "doublezero_serviceability",
        program_id,
        processor!(process_instruction),
    );
    program_test.set_compute_max_units(1_000_000);
    for key in signers {
        funded(&mut program_test, key);
    }
    let (mut banks_client, payer, recent_blockhash) = program_test.start().await;

    let (globalstate, _) = get_globalstate_pda(&program_id);
    let (globalconfig, _) = get_globalconfig_pda(&program_id);
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    let gs = get_globalstate(&mut banks_client, globalstate).await;
    let (location, _) = get_location_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateLocation(LocationCreateArgs {
            code: "test".to_string(),
            name: "Test Location".to_string(),
            country: "us".to_string(),
            lat: 0.0,
            lng: 0.0,
            loc_id: 0,
        }),
        vec![
            AccountMeta::new(location, false),
            AccountMeta::new(globalstate, false),
        ],
        &payer,
    )
    .await;

    let gs = get_globalstate(&mut banks_client, globalstate).await;
    let (exchange, _) = get_exchange_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateExchange(ExchangeCreateArgs {
            code: "test".to_string(),
            name: "Test Exchange".to_string(),
            lat: 0.0,
            lng: 0.0,
            reserved: 0,
        }),
        vec![
            AccountMeta::new(exchange, false),
            AccountMeta::new(globalconfig, false),
            AccountMeta::new(globalstate, false),
        ],
        &payer,
    )
    .await;

    let gs = get_globalstate(&mut banks_client, globalstate).await;
    let (contributor, _) = get_contributor_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateContributor(ContributorCreateArgs {
            code: "test".to_string(),
        }),
        vec![
            AccountMeta::new(contributor, false),
            AccountMeta::new(payer.pubkey(), false),
            AccountMeta::new(globalstate, false),
        ],
        &payer,
    )
    .await;

    let gs = get_globalstate(&mut banks_client, globalstate).await;
    let (device, _) = get_device_pda(&program_id, gs.account_index + 1);
    let (tunnel_ids, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::TunnelIds(device, 0));
    let (dz_prefix_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DzPrefixBlock(device, 0));
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateDevice(DeviceCreateArgs {
            code: "test-dev".to_string(),
            device_type: DeviceType::Hybrid,
            public_ip: [100, 0, 0, 1].into(),
            dz_prefixes: "110.1.0.0/24".parse().unwrap(),
            metrics_publisher_pk: Pubkey::default(),
            mgmt_vrf: "mgmt".to_string(),
            desired_status: None,
            resource_count: 2,
            agent_ip: Ipv4Addr::UNSPECIFIED,
        }),
        vec![
            AccountMeta::new(device, false),
            AccountMeta::new(contributor, false),
            AccountMeta::new(location, false),
            AccountMeta::new(exchange, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(globalconfig, false),
            AccountMeta::new(tunnel_ids, false),
            AccountMeta::new(dz_prefix_block, false),
        ],
        &payer,
    )
    .await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
            max_users: Some(128),
            ..DeviceUpdateArgs::default()
        }),
        vec![
            AccountMeta::new(device, false),
            AccountMeta::new(contributor, false),
            AccountMeta::new(location, false),
            AccountMeta::new(location, false),
            AccountMeta::new(globalstate, false),
        ],
        &payer,
    )
    .await;

    let gs = get_globalstate(&mut banks_client, globalstate).await;
    let (mgroup, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "group1".to_string(),
            max_bandwidth: 1000,
            owner: payer.pubkey(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(mgroup, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    Fixture {
        banks_client,
        payer,
        program_id,
        globalstate,
        contributor,
        device,
        mgroup,
        user_tunnel_block: get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock).0,
        multicast_publisher_block: get_resource_extension_pda(
            &program_id,
            ResourceType::MulticastPublisherBlock,
        )
        .0,
        tunnel_ids,
        dz_prefix_block,
    }
}

impl Fixture {
    async fn send(&mut self, instruction: DoubleZeroInstruction, accounts: Vec<AccountMeta>) {
        let recent_blockhash = self.banks_client.get_latest_blockhash().await.unwrap();
        execute_transaction(
            &mut self.banks_client,
            recent_blockhash,
            self.program_id,
            instruction,
            accounts,
            &self.payer,
        )
        .await;
    }

    async fn grant(&mut self, user_payer: Pubkey, permissions: u128) {
        let (permission, _) = get_permission_pda(&self.program_id, &user_payer);
        let globalstate = self.globalstate;
        self.send(
            DoubleZeroInstruction::CreatePermission(PermissionCreateArgs {
                user_payer,
                permissions,
            }),
            vec![
                AccountMeta::new(permission, false),
                AccountMeta::new_readonly(globalstate, false),
            ],
        )
        .await;
    }

    async fn set_access_pass(&mut self, owner: Pubkey, client_ip: Ipv4Addr) -> Pubkey {
        self.set_access_pass_with(owner, client_ip, false).await
    }

    /// An access pass that `allow_multiple_ip` makes reusable across addresses, so it attests
    /// no address and waives no RFC-27 proof.
    async fn set_reusable_access_pass(&mut self, owner: Pubkey, client_ip: Ipv4Addr) -> Pubkey {
        self.set_access_pass_with(owner, client_ip, true).await
    }

    async fn set_access_pass_with(
        &mut self,
        owner: Pubkey,
        client_ip: Ipv4Addr,
        allow_multiple_ip: bool,
    ) -> Pubkey {
        let (accesspass, _) = get_accesspass_pda(&self.program_id, &client_ip, &owner);
        let globalstate = self.globalstate;
        self.send(
            DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
                accesspass_type: AccessPassType::Prepaid,
                client_ip,
                last_access_epoch: 9999,
                allow_multiple_ip,
                max_unicast_users: 1,
                max_public_multicast_users: 1,
                private_group_users: 0,
            }),
            vec![
                AccountMeta::new(accesspass, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(owner, false),
            ],
        )
        .await;
        accesspass
    }

    async fn drain_device(&mut self) {
        let (device, contributor, globalstate) = (self.device, self.contributor, self.globalstate);
        self.send(
            DoubleZeroInstruction::UpdateDevice(DeviceUpdateArgs {
                status: Some(DeviceStatus::Drained),
                ..DeviceUpdateArgs::default()
            }),
            vec![
                AccountMeta::new(device, false),
                AccountMeta::new(contributor, false),
                AccountMeta::new(globalstate, false),
            ],
        )
        .await;
    }

    async fn set_device_caps(&mut self, caps: DeviceUpdateArgs) {
        let (device, contributor, globalstate) = (self.device, self.contributor, self.globalstate);
        self.send(
            DoubleZeroInstruction::UpdateDevice(caps),
            vec![
                AccountMeta::new(device, false),
                AccountMeta::new(contributor, false),
                AccountMeta::new(globalstate, false),
            ],
        )
        .await;
    }

    /// Puts `client_ip` on the multicast group's publisher allowlist for `owner`'s pass.
    async fn allow_publisher(&mut self, owner: Pubkey, client_ip: Ipv4Addr, accesspass: Pubkey) {
        let (mgroup, globalstate) = (self.mgroup, self.globalstate);
        self.send(
            DoubleZeroInstruction::AddMulticastGroupPubAllowlist(
                AddMulticastGroupPubAllowlistArgs {
                    client_ip,
                    user_payer: owner,
                },
            ),
            vec![
                AccountMeta::new(mgroup, false),
                AccountMeta::new(accesspass, false),
                AccountMeta::new(globalstate, false),
                AccountMeta::new(owner, false),
            ],
        )
        .await;
    }

    async fn add_qa(&mut self, key: Pubkey) {
        let globalstate = self.globalstate;
        self.send(
            DoubleZeroInstruction::AddQaAllowlist(AddQaAllowlistArgs { pubkey: key }),
            vec![AccountMeta::new(globalstate, false)],
        )
        .await;
    }

    async fn set_sentinel(&mut self, key: Pubkey) {
        let globalstate = self.globalstate;
        self.send(
            DoubleZeroInstruction::SetAuthority(SetAuthorityArgs {
                activator_authority_pk: None,
                sentinel_authority_pk: Some(key),
                health_oracle_pk: None,
                feed_authority_pk: None,
                ip_verifier_authority_pk: None,
            }),
            vec![AccountMeta::new(globalstate, false)],
        )
        .await;
    }

    async fn enable_strict_mode(&mut self) {
        self.set_feature_flags(FeatureFlag::RequirePermissionAccounts.to_mask())
            .await;
    }

    async fn set_feature_flags(&mut self, feature_flags: u128) {
        let globalstate = self.globalstate;
        self.send(
            DoubleZeroInstruction::SetFeatureFlags(SetFeatureFlagsArgs { feature_flags }),
            vec![AccountMeta::new(globalstate, false)],
        )
        .await;
    }

    async fn suspend_permission(&mut self, user_payer: Pubkey) {
        let (permission, _) = get_permission_pda(&self.program_id, &user_payer);
        let globalstate = self.globalstate;
        self.send(
            DoubleZeroInstruction::SuspendPermission(PermissionSuspendArgs {}),
            vec![
                AccountMeta::new(permission, false),
                AccountMeta::new_readonly(globalstate, false),
            ],
        )
        .await;
    }

    fn permission_meta(&self, key: &Pubkey) -> Vec<AccountMeta> {
        vec![AccountMeta::new_readonly(
            get_permission_pda(&self.program_id, key).0,
            false,
        )]
    }

    /// `CreateIbrlUser` for an IBRL user at `client_ip`, paid and owned by `signer`, with `extra`
    /// after `[payer, system]`.
    async fn create_ibrl_user(
        &mut self,
        signer: &Keypair,
        client_ip: Ipv4Addr,
        accesspass: Pubkey,
        extra: &[AccountMeta],
    ) -> Result<(), TransactionError> {
        let (user, _) = get_user_pda(&self.program_id, &client_ip, UserType::IBRL);
        try_execute_and_get_error(
            &mut self.banks_client,
            self.program_id,
            DoubleZeroInstruction::CreateIbrlUser(UserCreateIbrlArgs {
                client_ip,
                user_type: UserType::IBRL,
                cyoa_type: UserCYOA::GREOverDIA,
                tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
                dz_prefix_count: 1,
                ip_proof: None,
            }),
            vec![
                AccountMeta::new(user, false),
                AccountMeta::new(self.device, false),
                AccountMeta::new(accesspass, false),
                AccountMeta::new(self.globalstate, false),
                AccountMeta::new(self.user_tunnel_block, false),
                AccountMeta::new(self.multicast_publisher_block, false),
                AccountMeta::new(self.tunnel_ids, false),
                AccountMeta::new(self.dz_prefix_block, false),
            ],
            signer,
            extra,
        )
        .await
    }

    /// `CreateSubscribeUser` for a multicast publisher at `client_ip` owned by `owner`, paid by
    /// `signer`, with `extra` after `[payer, system]`.
    async fn create_publisher_for(
        &mut self,
        signer: &Keypair,
        owner: Pubkey,
        client_ip: Ipv4Addr,
        accesspass: Pubkey,
        extra: &[AccountMeta],
    ) -> Result<(), TransactionError> {
        let (user, _) = get_user_pda(&self.program_id, &client_ip, UserType::Multicast);
        try_execute_and_get_error(
            &mut self.banks_client,
            self.program_id,
            DoubleZeroInstruction::CreateSubscribeUser(UserCreateSubscribeArgs {
                user_type: UserType::Multicast,
                cyoa_type: UserCYOA::GREOverDIA,
                client_ip,
                publisher: true,
                subscriber: false,
                tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
                dz_prefix_count: 1,
                owner,
                ip_proof: None,
                extra_group_count: 0,
            }),
            vec![
                AccountMeta::new(user, false),
                AccountMeta::new(self.device, false),
                AccountMeta::new(self.mgroup, false),
                AccountMeta::new(accesspass, false),
                AccountMeta::new(self.globalstate, false),
                AccountMeta::new(self.user_tunnel_block, false),
                AccountMeta::new(self.multicast_publisher_block, false),
                AccountMeta::new(self.tunnel_ids, false),
                AccountMeta::new(self.dz_prefix_block, false),
            ],
            signer,
            extra,
        )
        .await
    }

    async fn user_status(&mut self, client_ip: Ipv4Addr, user_type: UserType) -> UserStatus {
        let (user, _) = get_user_pda(&self.program_id, &client_ip, user_type);
        get_account_data(&mut self.banks_client, user)
            .await
            .expect("user should exist")
            .get_user()
            .unwrap()
            .status
    }
}

fn program_error(err: DoubleZeroError) -> Result<(), TransactionError> {
    let ProgramError::Custom(code) = ProgramError::from(err) else {
        unreachable!("DoubleZeroError converts to ProgramError::Custom");
    };
    Err(TransactionError::InstructionError(
        0,
        InstructionError::Custom(code),
    ))
}

/// A client that appends the payer's still-uninitialized Permission PDA to `CreateIbrlUser` keeps the
/// user it always got: the program peels the PDA by address before it counts the accounts that
/// mark an optional tenant.
#[tokio::test]
async fn test_create_user_accepts_trailing_uninitialized_permission_pda() {
    let mut fx = setup(&[]).await;
    let payer = fx.payer.insecure_clone();
    let client_ip = Ipv4Addr::new(100, 0, 0, 10);
    let accesspass = fx.set_access_pass(payer.pubkey(), client_ip).await;

    let extra = fx.permission_meta(&payer.pubkey());
    assert_eq!(
        fx.create_ibrl_user(&payer, client_ip, accesspass, &extra)
            .await,
        Ok(())
    );
    assert_eq!(
        fx.user_status(client_ip, UserType::IBRL).await,
        UserStatus::Activated
    );
}

/// The QA allowlist lets a key add a user to a drained device while strict mode is off. Strict
/// mode takes that from a key without a Permission account, and a QA Permission account gives it
/// back.
#[tokio::test]
async fn test_create_user_drained_device_qa_needs_permission_in_strict_mode() {
    let legacy_qa = Keypair::new();
    let permission_qa = Keypair::new();
    let mut fx = setup(&[&legacy_qa, &permission_qa]).await;

    let legacy_ip_off = Ipv4Addr::new(100, 0, 0, 11);
    let legacy_ip_on = Ipv4Addr::new(100, 0, 0, 12);
    let permission_ip = Ipv4Addr::new(100, 0, 0, 13);
    fx.add_qa(legacy_qa.pubkey()).await;
    fx.grant(permission_qa.pubkey(), permission_flags::QA).await;
    let pass_off = fx.set_access_pass(legacy_qa.pubkey(), legacy_ip_off).await;
    let pass_on = fx.set_access_pass(legacy_qa.pubkey(), legacy_ip_on).await;
    let permission_pass = fx
        .set_access_pass(permission_qa.pubkey(), permission_ip)
        .await;
    fx.drain_device().await;

    // Strict mode off: the legacy QA key still adds a user to the drained device.
    let extra = fx.permission_meta(&legacy_qa.pubkey());
    assert_eq!(
        fx.create_ibrl_user(&legacy_qa, legacy_ip_off, pass_off, &extra)
            .await,
        Ok(())
    );

    fx.enable_strict_mode().await;

    // Strict mode on: the legacy QA key no longer may.
    assert_eq!(
        fx.create_ibrl_user(&legacy_qa, legacy_ip_on, pass_on, &extra)
            .await,
        program_error(DoubleZeroError::InvalidStatus)
    );

    // A QA Permission account may, and only when the client sends it.
    assert_eq!(
        fx.create_ibrl_user(&permission_qa, permission_ip, permission_pass, &[])
            .await,
        program_error(DoubleZeroError::InvalidStatus)
    );
    let extra = fx.permission_meta(&permission_qa.pubkey());
    assert_eq!(
        fx.create_ibrl_user(&permission_qa, permission_ip, permission_pass, &extra)
            .await,
        Ok(())
    );
    assert_eq!(
        fx.user_status(permission_ip, UserType::IBRL).await,
        UserStatus::Activated
    );
}

/// The sentinel authority sets a custom owner only through a Permission account in strict mode,
/// and a foundation member strips the roles of another owner's user only through one.
#[tokio::test]
async fn test_custom_owner_and_foreign_roles_need_permission_in_strict_mode() {
    let sentinel = Keypair::new();
    let mut fx = setup(&[&sentinel]).await;
    let payer = fx.payer.insecure_clone();
    let owner = Pubkey::new_unique();
    let client_ip = Ipv4Addr::new(100, 0, 0, 20);

    fx.set_sentinel(sentinel.pubkey()).await;
    let accesspass = fx.set_access_pass(owner, client_ip).await;
    let (mgroup, globalstate) = (fx.mgroup, fx.globalstate);
    fx.send(
        DoubleZeroInstruction::AddMulticastGroupPubAllowlist(AddMulticastGroupPubAllowlistArgs {
            client_ip,
            user_payer: owner,
        }),
        vec![
            AccountMeta::new(mgroup, false),
            AccountMeta::new(accesspass, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(owner, false),
        ],
    )
    .await;
    fx.enable_strict_mode().await;

    // The sentinel authority without a Permission account may not set a custom owner.
    let sentinel_permission = fx.permission_meta(&sentinel.pubkey());
    assert_eq!(
        fx.create_publisher_for(
            &sentinel,
            owner,
            client_ip,
            accesspass,
            &sentinel_permission
        )
        .await,
        program_error(DoubleZeroError::NotAllowed)
    );

    // With a SENTINEL Permission account it may. The foundation member keeps PERMISSION_ADMIN
    // under strict mode, so it still grants accounts.
    fx.grant(sentinel.pubkey(), permission_flags::SENTINEL)
        .await;
    assert_eq!(
        fx.create_publisher_for(
            &sentinel,
            owner,
            client_ip,
            accesspass,
            &sentinel_permission
        )
        .await,
        Ok(())
    );
    assert_eq!(
        fx.user_status(client_ip, UserType::Multicast).await,
        UserStatus::Activated
    );

    // A foundation member without a Permission account may not strip the roles of a user on
    // another owner's pass.
    let (user, _) = get_user_pda(&fx.program_id, &client_ip, UserType::Multicast);
    let remove_roles =
        DoubleZeroInstruction::UpdateMulticastGroupRoles(UpdateMulticastGroupRolesArgs {
            client_ip,
            publisher: false,
            subscriber: false,
            use_onchain_allocation: true,
            extra_group_count: 0,
        });
    let accounts = vec![
        AccountMeta::new(fx.mgroup, false),
        AccountMeta::new(accesspass, false),
        AccountMeta::new(user, false),
        AccountMeta::new(fx.globalstate, false),
        AccountMeta::new(fx.multicast_publisher_block, false),
    ];
    let payer_permission = fx.permission_meta(&payer.pubkey());
    assert_eq!(
        try_execute_and_get_error(
            &mut fx.banks_client,
            fx.program_id,
            remove_roles.clone(),
            accounts.clone(),
            &payer,
            &payer_permission,
        )
        .await,
        program_error(DoubleZeroError::NotAllowed)
    );

    // With a FOUNDATION Permission account it may.
    fx.grant(payer.pubkey(), permission_flags::FOUNDATION).await;
    assert_eq!(
        try_execute_and_get_error(
            &mut fx.banks_client,
            fx.program_id,
            remove_roles,
            accounts,
            &payer,
            &payer_permission,
        )
        .await,
        Ok(())
    );
    let user = get_account_data(&mut fx.banks_client, user)
        .await
        .expect("user should exist")
        .get_user()
        .unwrap();
    assert!(user.publishers.is_empty());
}

/// With both `RequireIpOwnershipProof` and strict mode on, only an activated SENTINEL grant waives
/// a missing proof on a pass that attests no address. The legacy sentinel key, a suspended grant
/// and a USER_ADMIN grant do not.
#[tokio::test]
async fn test_sentinel_proof_waiver_needs_permission_in_strict_mode() {
    let sentinel = Keypair::new();
    let user_admin = Keypair::new();
    let mut fx = setup(&[&sentinel, &user_admin]).await;

    let ips: Vec<Ipv4Addr> = (30..32).map(|n| Ipv4Addr::new(100, 0, 0, n)).collect();
    let admin_ip = Ipv4Addr::new(100, 0, 0, 33);
    fx.set_sentinel(sentinel.pubkey()).await;
    let mut passes = Vec::new();
    for ip in &ips {
        passes.push(fx.set_reusable_access_pass(sentinel.pubkey(), *ip).await);
    }
    let admin_pass = fx
        .set_reusable_access_pass(user_admin.pubkey(), admin_ip)
        .await;
    fx.grant(user_admin.pubkey(), permission_flags::USER_ADMIN)
        .await;
    fx.set_feature_flags(
        FeatureFlag::RequireIpOwnershipProof.to_mask()
            | FeatureFlag::RequirePermissionAccounts.to_mask(),
    )
    .await;

    let sentinel_permission = fx.permission_meta(&sentinel.pubkey());

    // The legacy sentinel key without a Permission account: the proof is required.
    assert_eq!(
        fx.create_ibrl_user(&sentinel, ips[0], passes[0], &sentinel_permission)
            .await,
        program_error(DoubleZeroError::IpOwnershipProofRequired)
    );

    // An activated SENTINEL grant waives it, but only when the client sends the account.
    fx.grant(sentinel.pubkey(), permission_flags::SENTINEL)
        .await;
    assert_eq!(
        fx.create_ibrl_user(&sentinel, ips[0], passes[0], &[]).await,
        program_error(DoubleZeroError::IpOwnershipProofRequired)
    );
    assert_eq!(
        fx.create_ibrl_user(&sentinel, ips[0], passes[0], &sentinel_permission)
            .await,
        Ok(())
    );
    assert_eq!(
        fx.user_status(ips[0], UserType::IBRL).await,
        UserStatus::Activated
    );

    // A suspended SENTINEL grant does not.
    fx.suspend_permission(sentinel.pubkey()).await;
    assert_eq!(
        fx.create_ibrl_user(&sentinel, ips[1], passes[1], &sentinel_permission)
            .await,
        program_error(DoubleZeroError::IpOwnershipProofRequired)
    );

    // USER_ADMIN alone does not.
    let admin_permission = fx.permission_meta(&user_admin.pubkey());
    assert_eq!(
        fx.create_ibrl_user(&user_admin, admin_ip, admin_pass, &admin_permission)
            .await,
        program_error(DoubleZeroError::IpOwnershipProofRequired)
    );
}

/// A QA key skips a full device's seat cap and its multicast publisher cap while strict mode is
/// off. Strict mode takes both from a key without a Permission account, and a QA Permission
/// account gives them back. A foundation member keeps SetFeatureFlags under strict mode, so the
/// test turns strict mode off to change the caps.
#[tokio::test]
async fn test_seat_caps_qa_bypass_needs_permission_in_strict_mode() {
    let legacy_qa = Keypair::new();
    let permission_qa = Keypair::new();
    let mut fx = setup(&[&legacy_qa, &permission_qa]).await;
    let payer = fx.payer.insecure_clone();
    fx.add_qa(legacy_qa.pubkey()).await;
    fx.grant(permission_qa.pubkey(), permission_flags::QA).await;
    let legacy_extra = fx.permission_meta(&legacy_qa.pubkey());
    let permission_extra = fx.permission_meta(&permission_qa.pubkey());

    // The seat cap: one user fills a device with room for one.
    let filler_ip = Ipv4Addr::new(100, 0, 0, 40);
    let legacy_ip = Ipv4Addr::new(100, 0, 0, 41);
    let permission_ip = Ipv4Addr::new(100, 0, 0, 42);
    let filler_pass = fx.set_access_pass(payer.pubkey(), filler_ip).await;
    let legacy_pass = fx.set_access_pass(legacy_qa.pubkey(), legacy_ip).await;
    let permission_pass = fx
        .set_access_pass(permission_qa.pubkey(), permission_ip)
        .await;
    assert_eq!(
        fx.create_ibrl_user(&payer, filler_ip, filler_pass, &[])
            .await,
        Ok(())
    );
    fx.set_device_caps(DeviceUpdateArgs {
        max_users: Some(1),
        ..DeviceUpdateArgs::default()
    })
    .await;
    fx.enable_strict_mode().await;

    assert_eq!(
        fx.create_ibrl_user(&legacy_qa, legacy_ip, legacy_pass, &legacy_extra)
            .await,
        program_error(DoubleZeroError::MaxUsersExceeded)
    );
    assert_eq!(
        fx.create_ibrl_user(&permission_qa, permission_ip, permission_pass, &[])
            .await,
        program_error(DoubleZeroError::MaxUsersExceeded)
    );
    assert_eq!(
        fx.create_ibrl_user(
            &permission_qa,
            permission_ip,
            permission_pass,
            &permission_extra
        )
        .await,
        Ok(())
    );

    // The publisher cap: one publisher fills a device that allows one. Each payer owns its own
    // publisher, so it sends the default owner and needs no SENTINEL or USER_ADMIN.
    fx.set_feature_flags(0).await;
    let filler_ip = Ipv4Addr::new(100, 0, 0, 43);
    let legacy_ip = Ipv4Addr::new(100, 0, 0, 44);
    let permission_ip = Ipv4Addr::new(100, 0, 0, 45);
    let mut passes = Vec::new();
    for (owner, ip) in [
        (payer.pubkey(), filler_ip),
        (legacy_qa.pubkey(), legacy_ip),
        (permission_qa.pubkey(), permission_ip),
    ] {
        let pass = fx.set_access_pass(owner, ip).await;
        fx.allow_publisher(owner, ip, pass).await;
        passes.push(pass);
    }
    fx.set_device_caps(DeviceUpdateArgs {
        max_users: Some(128),
        max_multicast_publishers: Some(1),
        ..DeviceUpdateArgs::default()
    })
    .await;
    assert_eq!(
        fx.create_publisher_for(&payer, Pubkey::default(), filler_ip, passes[0], &[])
            .await,
        Ok(())
    );
    fx.enable_strict_mode().await;

    assert_eq!(
        fx.create_publisher_for(
            &legacy_qa,
            Pubkey::default(),
            legacy_ip,
            passes[1],
            &legacy_extra
        )
        .await,
        program_error(DoubleZeroError::MaxMulticastPublishersExceeded)
    );
    assert_eq!(
        fx.create_publisher_for(
            &permission_qa,
            Pubkey::default(),
            permission_ip,
            passes[2],
            &permission_extra
        )
        .await,
        Ok(())
    );
    assert_eq!(
        fx.user_status(permission_ip, UserType::Multicast).await,
        UserStatus::Activated
    );
}
