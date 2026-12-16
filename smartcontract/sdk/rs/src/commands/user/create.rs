use crate::{
    commands::{
        accesspass::get::ResolveAccessPassCommand, device::get::GetDeviceCommand,
        user::instructions_with_ip_proof,
    },
    DoubleZeroClient,
};
use doublezero_ip_proof::IpOwnershipProof;
use doublezero_serviceability::{
    pda::{get_permission_pda, get_user_pda},
    processors::user::create::UserCreateIbrlArgs,
    state::user::{UserCYOA, UserType},
};
use doublezero_serviceability_instruction::user::create_ibrl_user;
use solana_sdk::{
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
    signature::Signature,
};
use std::net::Ipv4Addr;

/// Adds the payer's Permission PDA to a `CreateIbrlUser` instruction when the payer holds a
/// Permission account, and leaves the instruction as built otherwise.
///
/// The program checks the payer's FOUNDATION, QA and SENTINEL grants on user creation through
/// this account, so a payer that holds one must send it once `RequirePermissionAccounts` is set.
/// A payer without a Permission account, which is every ordinary user, sends the layout it has
/// always sent. That layout works with every program version, while a program that predates the
/// Permission account on `CreateIbrlUser` reads the extra account as the optional tenant.
///
/// The account goes after `[payer, system]` and before the Instructions sysvar that an RFC-27
/// proof adds, because the program peels the sysvar first and then the Permission account.
///
/// The lookup skips the client's Permission account cache. That cache resets only when the same
/// client creates or deletes a Permission account, so a long-lived client would miss a grant that
/// another key made, and strict mode would then refuse the user.
fn with_payer_permission(
    client: &dyn DoubleZeroClient,
    mut ix: Instruction,
    has_ip_proof: bool,
) -> eyre::Result<Instruction> {
    let program_id = client.get_program_id();
    let (permission_pk, _) = get_permission_pda(&program_id, &client.get_payer());
    let holds_permission = client
        .get_account_uncached(permission_pk)?
        .is_some_and(|account| account.owner == program_id);
    if holds_permission {
        let at = ix.accounts.len() - usize::from(has_ip_proof);
        ix.accounts
            .insert(at, AccountMeta::new_readonly(permission_pk, false));
    }
    Ok(ix)
}

#[derive(Debug, PartialEq, Clone)]
pub struct CreateIbrlUserCommand {
    pub user_type: UserType,
    pub device_pk: Pubkey,
    pub cyoa_type: UserCYOA,
    pub client_ip: Ipv4Addr,
    pub tunnel_endpoint: Ipv4Addr,
    pub tenant_pk: Option<Pubkey>,
    /// The AccessPass to attach. `None` attaches the one that `ResolveAccessPassCommand` finds.
    pub accesspass_pk: Option<Pubkey>,
    /// RFC-27 proof that the payer originated a request from `client_ip`, obtained from the
    /// DoubleZero IP verification service. Supplying it also pulls the Instructions sysvar into
    /// the account list and a native `Ed25519SigVerify` instruction into the transaction; leaving
    /// it `None` produces the pre-RFC-27 shape, which the program accepts until
    /// `require-ip-ownership-proof` is set for the environment.
    pub ip_proof: Option<IpOwnershipProof>,
}

impl CreateIbrlUserCommand {
    pub fn execute(&self, client: &dyn DoubleZeroClient) -> eyre::Result<(Signature, Pubkey)> {
        let accesspass_pk = match self.accesspass_pk {
            Some(accesspass_pk) => accesspass_pk,
            // ResolveAccessPassCommand prefers a shared dynamic (UNSPECIFIED) pass and falls
            // back to the exact client-IP pass, matching the onchain create_ibrl_user path.
            None => {
                ResolveAccessPassCommand {
                    client_ip: self.client_ip,
                    user_payer: client.get_payer(),
                }
                .execute(client)?
                .ok_or_else(|| eyre::eyre!("You have no Access Pass"))?
                .0
            }
        };

        let program_id = client.get_program_id();
        let (pda_pubkey, _) = get_user_pda(&program_id, &self.client_ip, self.user_type);

        let (_, device) = GetDeviceCommand {
            pubkey_or_code: self.device_pk.to_string(),
        }
        .execute(client)
        .map_err(|_| eyre::eyre!("Device not found"))?;
        let dz_prefix_count = device.dz_prefixes.len();
        if dz_prefix_count == 0 {
            return Err(eyre::eyre!(
                "Device {} has no dz_prefixes; cannot create user",
                self.device_pk
            ));
        }
        let dz_prefix_count_u8 = u8::try_from(dz_prefix_count).map_err(|_| {
            eyre::eyre!(
                "Device {} has {} dz_prefixes, exceeds u8::MAX",
                self.device_pk,
                dz_prefix_count
            )
        })?;

        let ix = create_ibrl_user(
            &program_id,
            &client.get_payer(),
            &self.device_pk,
            &accesspass_pk,
            dz_prefix_count_u8,
            self.tenant_pk,
            UserCreateIbrlArgs {
                user_type: self.user_type,
                cyoa_type: self.cyoa_type,
                client_ip: self.client_ip,
                tunnel_endpoint: self.tunnel_endpoint,
                dz_prefix_count: dz_prefix_count_u8,
                ip_proof: self.ip_proof,
            },
        );

        let signature = match &self.ip_proof {
            Some(proof) => {
                let mut instructions = instructions_with_ip_proof(
                    client,
                    proof,
                    &client.get_payer(),
                    &self.client_ip,
                    self.user_type as u8,
                    ix,
                )?;
                // The Ed25519 verification comes first and `CreateIbrlUser` last.
                if let Some(create) = instructions.pop() {
                    instructions.push(with_payer_permission(client, create, true)?);
                }
                client.send_instructions(instructions)?
            }
            None => client.send_transaction(with_payer_permission(client, ix, false)?)?,
        };

        Ok((signature, pda_pubkey))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        commands::user::create::CreateIbrlUserCommand,
        tests::utils::{create_test_client, create_test_client_with_ip_verifier},
        DoubleZeroClient,
    };
    use doublezero_ip_proof::IpOwnershipProof;
    use doublezero_serviceability::{
        pda::{get_accesspass_pda, get_permission_pda},
        processors::user::create::UserCreateIbrlArgs,
        state::{
            accesspass::{AccessPass, AccessPassStatus, AccessPassType},
            accountdata::AccountData,
            accounttype::AccountType,
            device::Device,
            user::{UserCYOA, UserType},
        },
    };
    use doublezero_serviceability_instruction::{
        ip_proof::with_ed25519_verification, user::create_ibrl_user,
    };
    use mockall::predicate;
    use solana_sdk::{
        account::Account,
        instruction::AccountMeta,
        pubkey::Pubkey,
        signature::{Keypair, Signature},
        signer::Signer,
    };
    use std::net::Ipv4Addr;

    #[test]
    fn test_commands_user_create() {
        let mut client = create_test_client();

        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let device_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        let (accesspass_pubkey, _) = get_accesspass_pda(&program_id, &client_ip, &payer);
        let accesspass = AccessPass {
            account_type: AccountType::AccessPass,
            bump_seed: 0,
            accesspass_type: AccessPassType::Prepaid,
            client_ip,
            user_payer: payer,
            last_access_epoch: 0,
            connection_count: 0,
            status: AccessPassStatus::Requested,
            owner: payer,
            mgroup_pub_allowlist: vec![],
            mgroup_sub_allowlist: vec![],
            tenant_allowlist: vec![],
            flags: 0,
            unicast_user_count: 0,
            max_unicast_users: 1,
            public_multicast_user_count: 0,
            max_public_multicast_users: 1,
        };
        client
            .expect_get()
            .with(predicate::eq(accesspass_pubkey))
            .returning(move |_| Ok(AccountData::AccessPass(accesspass.clone())));

        // ResolveAccessPassCommand checks the UNSPECIFIED (dynamic) PDA first; no pass
        // exists there, so it falls back to the exact-IP PDA above.
        let (dynamic_accesspass_pubkey, _) =
            get_accesspass_pda(&program_id, &Ipv4Addr::UNSPECIFIED, &payer);
        client
            .expect_get()
            .with(predicate::eq(dynamic_accesspass_pubkey))
            .returning(|_| Err(eyre::eyre!("account not found")));

        let device = Device {
            account_type: AccountType::Device,
            dz_prefixes: "10.0.0.0/24".parse().unwrap(),
            ..Default::default()
        };
        client
            .expect_get()
            .with(predicate::eq(device_pk))
            .returning(move |_| Ok(AccountData::Device(device.clone())));

        let expected = create_ibrl_user(
            &program_id,
            &payer,
            &device_pk,
            &accesspass_pubkey,
            1,
            None,
            UserCreateIbrlArgs {
                user_type: UserType::IBRLWithAllocatedIP,
                cyoa_type: UserCYOA::GREOverDIA,
                client_ip,
                tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
                dz_prefix_count: 1,
                ip_proof: None,
            },
        );
        expect_permission_account(&mut client, false);
        client
            .expect_send_transaction()
            .with(predicate::eq(expected))
            .returning(|_| Ok(Signature::new_unique()));

        let res = CreateIbrlUserCommand {
            user_type: UserType::IBRLWithAllocatedIP,
            device_pk,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            tenant_pk: None,
            accesspass_pk: None,
            ip_proof: None,
        }
        .execute(&client);

        assert!(res.is_ok());
    }

    /// A selected pass is attached as given. The mock holds no pass, so a lookup would panic.
    #[test]
    fn test_commands_user_create_with_selected_accesspass() {
        let mut client = create_test_client();

        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let device_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);
        let (accesspass_pk, _) = get_accesspass_pda(&program_id, &client_ip, &payer);

        let device = Device {
            account_type: AccountType::Device,
            dz_prefixes: "10.0.0.0/24".parse().unwrap(),
            ..Default::default()
        };
        client
            .expect_get()
            .with(predicate::eq(device_pk))
            .returning(move |_| Ok(AccountData::Device(device.clone())));

        let expected = create_ibrl_user(
            &program_id,
            &payer,
            &device_pk,
            &accesspass_pk,
            1,
            None,
            UserCreateIbrlArgs {
                user_type: UserType::IBRLWithAllocatedIP,
                cyoa_type: UserCYOA::GREOverDIA,
                client_ip,
                tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
                dz_prefix_count: 1,
                ip_proof: None,
            },
        );
        expect_permission_account(&mut client, false);
        client
            .expect_send_transaction()
            .with(predicate::eq(expected))
            .returning(|_| Ok(Signature::new_unique()));

        let res = CreateIbrlUserCommand {
            accesspass_pk: Some(accesspass_pk),
            ..command(client_ip, device_pk, None)
        }
        .execute(&client);
        assert!(res.is_ok(), "{res:?}");
    }

    /// The RFC-27 path. The proof rides in the args (which is what makes the builder append the
    /// Instructions sysvar) and the transaction gains the Ed25519 instruction the program looks
    /// for, with the verifier key read from GlobalState rather than supplied by the caller.
    #[test]
    fn test_commands_user_create_with_ip_proof() {
        let verifier = Keypair::new();
        let mut client = create_test_client_with_ip_verifier(verifier.pubkey());

        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let device_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        seed_accesspass_and_device(&mut client, program_id, payer, device_pk, client_ip);

        let proof = proof_for(&verifier, payer, client_ip);
        let expected_create = create_ibrl_user(
            &program_id,
            &payer,
            &device_pk,
            &get_accesspass_pda(&program_id, &client_ip, &payer).0,
            1,
            None,
            UserCreateIbrlArgs {
                user_type: UserType::IBRLWithAllocatedIP,
                cyoa_type: UserCYOA::GREOverDIA,
                client_ip,
                tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
                dz_prefix_count: 1,
                ip_proof: Some(proof),
            },
        );
        let expected =
            with_ed25519_verification(&verifier.pubkey(), &proof, expected_create.clone()).to_vec();
        expect_permission_account(&mut client, false);
        client
            .expect_send_instructions()
            .with(predicate::eq(expected))
            .returning(|_| Ok(Signature::new_unique()));

        let res = command(client_ip, device_pk, Some(proof)).execute(&client);
        assert!(res.is_ok(), "{res:?}");
    }

    /// An unconfigured verifier key is a local failure, not a paid-for transaction that the
    /// program rejects with `IpVerifierNotConfigured`.
    #[test]
    fn test_commands_user_create_with_ip_proof_rejects_unset_verifier() {
        let mut client = create_test_client();

        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let device_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        seed_accesspass_and_device(&mut client, program_id, payer, device_pk, client_ip);

        let err = command(
            client_ip,
            device_pk,
            Some(proof_for(&Keypair::new(), payer, client_ip)),
        )
        .execute(&client)
        .expect_err("an unset verifier key must not produce a transaction");
        assert!(
            err.to_string().contains("No IP verifier authority"),
            "{err}"
        );
    }

    /// A proof issued for someone else can never validate, so it must not reach the chain.
    #[test]
    fn test_commands_user_create_with_ip_proof_rejects_foreign_payer() {
        let mut client = create_test_client_with_ip_verifier(Pubkey::new_unique());

        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let device_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        seed_accesspass_and_device(&mut client, program_id, payer, device_pk, client_ip);

        let foreign = proof_for(&Keypair::new(), Pubkey::new_unique(), client_ip);
        let err = command(client_ip, device_pk, Some(foreign))
            .execute(&client)
            .expect_err("a proof naming another payer must not produce a transaction");
        assert!(err.to_string().contains("was issued for"), "{err}");
    }

    /// A proof for a different address pins a different User PDA than the one being created, so
    /// the program would reject it.
    #[test]
    fn test_commands_user_create_with_ip_proof_rejects_mismatched_client_ip() {
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);
        assert_proof_rejected(client_ip, |proof| {
            proof.client_ip = Ipv4Addr::new(198, 51, 100, 4)
        });
    }

    /// Same for the connection type: the User PDA is `f(client_ip, user_type)`, so a proof issued
    /// for one type does not authorize another on the same address.
    #[test]
    fn test_commands_user_create_with_ip_proof_rejects_mismatched_user_type() {
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);
        assert_proof_rejected(client_ip, |proof| {
            proof.user_type = UserType::Multicast as u8
        });
    }

    /// Mocks the lookup of the payer's Permission account: an account the program owns when
    /// `present`, no account otherwise.
    fn expect_permission_account(client: &mut crate::MockDoubleZeroClient, present: bool) {
        let program_id = client.get_program_id();
        let (permission_pk, _) = get_permission_pda(&program_id, &client.get_payer());
        client
            .expect_get_account_uncached()
            .with(predicate::eq(permission_pk))
            .returning(move |_| {
                Ok(present.then(|| Account {
                    lamports: 1,
                    data: vec![0; 8],
                    owner: program_id,
                    executable: false,
                    rent_epoch: 0,
                }))
            });
    }

    fn create_args(client_ip: Ipv4Addr, ip_proof: Option<IpOwnershipProof>) -> UserCreateIbrlArgs {
        UserCreateIbrlArgs {
            user_type: UserType::IBRLWithAllocatedIP,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            dz_prefix_count: 1,
            ip_proof,
        }
    }

    /// A payer that holds a Permission account sends it after `[payer, system]`, so the program
    /// can read its FOUNDATION, QA and SENTINEL grants.
    #[test]
    fn test_commands_user_create_permission_holder_sends_permission_account() {
        let mut client = create_test_client();

        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let device_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);
        seed_accesspass_and_device(&mut client, program_id, payer, device_pk, client_ip);
        expect_permission_account(&mut client, true);

        let mut expected = create_ibrl_user(
            &program_id,
            &payer,
            &device_pk,
            &get_accesspass_pda(&program_id, &client_ip, &payer).0,
            1,
            None,
            create_args(client_ip, None),
        );
        expected.accounts.push(AccountMeta::new_readonly(
            get_permission_pda(&program_id, &payer).0,
            false,
        ));
        client
            .expect_send_transaction()
            .with(predicate::eq(expected))
            .returning(|_| Ok(Signature::new_unique()));

        let res = command(client_ip, device_pk, None).execute(&client);
        assert!(res.is_ok(), "{res:?}");
    }

    /// With an RFC-27 proof the Permission account goes before the Instructions sysvar, because
    /// the program peels the sysvar first.
    #[test]
    fn test_commands_user_create_permission_holder_with_ip_proof() {
        let verifier = Keypair::new();
        let mut client = create_test_client_with_ip_verifier(verifier.pubkey());

        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let device_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);
        seed_accesspass_and_device(&mut client, program_id, payer, device_pk, client_ip);
        expect_permission_account(&mut client, true);

        let proof = proof_for(&verifier, payer, client_ip);
        let mut expected_create = create_ibrl_user(
            &program_id,
            &payer,
            &device_pk,
            &get_accesspass_pda(&program_id, &client_ip, &payer).0,
            1,
            None,
            create_args(client_ip, Some(proof)),
        );
        let sysvar = expected_create.accounts.pop().unwrap();
        assert_eq!(sysvar.pubkey, solana_program::sysvar::instructions::ID);
        expected_create.accounts.push(AccountMeta::new_readonly(
            get_permission_pda(&program_id, &payer).0,
            false,
        ));
        expected_create.accounts.push(sysvar);
        let expected =
            with_ed25519_verification(&verifier.pubkey(), &proof, expected_create).to_vec();
        client
            .expect_send_instructions()
            .with(predicate::eq(expected))
            .returning(|_| Ok(Signature::new_unique()));

        let res = command(client_ip, device_pk, Some(proof)).execute(&client);
        assert!(res.is_ok(), "{res:?}");
    }

    /// Builds an otherwise valid request whose proof has been bent by `mutate`, and asserts the
    /// command refuses it before any transaction is sent.
    fn assert_proof_rejected(client_ip: Ipv4Addr, mutate: impl FnOnce(&mut IpOwnershipProof)) {
        let verifier = Keypair::new();
        let mut client = create_test_client_with_ip_verifier(verifier.pubkey());

        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let device_pk = Pubkey::new_unique();

        seed_accesspass_and_device(&mut client, program_id, payer, device_pk, client_ip);

        let mut proof = proof_for(&verifier, payer, client_ip);
        mutate(&mut proof);

        let err = command(client_ip, device_pk, Some(proof))
            .execute(&client)
            .expect_err("a mismatched proof must not produce a transaction");
        assert!(err.to_string().contains("was issued for"), "{err}");
    }

    /// A proof signed by a key that is no longer the onchain verifier can never validate. The
    /// precompile would reject the transaction in the leader, and with `skip_preflight` that is
    /// silent — no logs, no program error, just a confirmation timeout — so it has to fail here.
    #[test]
    fn test_commands_user_create_with_ip_proof_rejects_a_rotated_verifier_key() {
        let mut client = create_test_client_with_ip_verifier(Keypair::new().pubkey());

        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let device_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        seed_accesspass_and_device(&mut client, program_id, payer, device_pk, client_ip);

        // Signed by the key GlobalState held before the rotation.
        let stale = proof_for(&Keypair::new(), payer, client_ip);
        let err = command(client_ip, device_pk, Some(stale))
            .execute(&client)
            .expect_err("a proof signed by another key must not produce a transaction");
        assert!(err.to_string().contains("does not verify"), "{err}");
    }

    /// A proof from a newer verification service than this client understands: `signed_message`
    /// would build v1 bytes over a v2 proof, so the message the program reconstructs and the one
    /// the precompile verifies are unrelated.
    #[test]
    fn test_commands_user_create_with_ip_proof_rejects_unsupported_version() {
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);
        let verifier = Keypair::new();
        let mut client = create_test_client_with_ip_verifier(verifier.pubkey());

        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let device_pk = Pubkey::new_unique();

        seed_accesspass_and_device(&mut client, program_id, payer, device_pk, client_ip);

        let mut proof = proof_for(&verifier, payer, client_ip);
        proof.version = 2;

        let err = command(client_ip, device_pk, Some(proof))
            .execute(&client)
            .expect_err("an unsupported proof version must not produce a transaction");
        assert!(err.to_string().contains("version 2"), "{err}");
    }

    fn command(
        client_ip: Ipv4Addr,
        device_pk: Pubkey,
        ip_proof: Option<IpOwnershipProof>,
    ) -> CreateIbrlUserCommand {
        CreateIbrlUserCommand {
            user_type: UserType::IBRLWithAllocatedIP,
            device_pk,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            tenant_pk: None,
            accesspass_pk: None,
            ip_proof,
        }
    }

    /// A proof the command will accept: signed by `verifier`, naming `payer` and `client_ip`.
    fn proof_for(verifier: &Keypair, payer: Pubkey, client_ip: Ipv4Addr) -> IpOwnershipProof {
        doublezero_ip_proof::sign(
            verifier,
            &payer,
            &client_ip,
            931,
            UserType::IBRLWithAllocatedIP as u8,
        )
    }

    /// The reads every path through `execute` performs: the exact-IP access pass (after the
    /// dynamic PDA misses) and the device, for its `dz_prefixes`.
    fn seed_accesspass_and_device(
        client: &mut crate::MockDoubleZeroClient,
        program_id: Pubkey,
        payer: Pubkey,
        device_pk: Pubkey,
        client_ip: Ipv4Addr,
    ) {
        let (accesspass_pubkey, _) = get_accesspass_pda(&program_id, &client_ip, &payer);
        let accesspass = AccessPass {
            account_type: AccountType::AccessPass,
            bump_seed: 0,
            accesspass_type: AccessPassType::Prepaid,
            client_ip,
            user_payer: payer,
            last_access_epoch: 0,
            connection_count: 0,
            status: AccessPassStatus::Requested,
            owner: payer,
            mgroup_pub_allowlist: vec![],
            mgroup_sub_allowlist: vec![],
            tenant_allowlist: vec![],
            flags: 0,
            unicast_user_count: 0,
            max_unicast_users: 1,
            public_multicast_user_count: 0,
            max_public_multicast_users: 1,
        };
        client
            .expect_get()
            .with(predicate::eq(accesspass_pubkey))
            .returning(move |_| Ok(AccountData::AccessPass(accesspass.clone())));

        let (dynamic_accesspass_pubkey, _) =
            get_accesspass_pda(&program_id, &Ipv4Addr::UNSPECIFIED, &payer);
        client
            .expect_get()
            .with(predicate::eq(dynamic_accesspass_pubkey))
            .returning(|_| Err(eyre::eyre!("account not found")));

        let device = Device {
            account_type: AccountType::Device,
            dz_prefixes: "10.0.0.0/24".parse().unwrap(),
            ..Default::default()
        };
        client
            .expect_get()
            .with(predicate::eq(device_pk))
            .returning(move |_| Ok(AccountData::Device(device.clone())));
    }
}
