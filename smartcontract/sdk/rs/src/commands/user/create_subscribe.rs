use doublezero_ip_proof::IpOwnershipProof;
use doublezero_serviceability::{
    pda::get_user_pda,
    processors::user::create_subscribe::UserCreateSubscribeArgs,
    state::{
        multicastgroup::MulticastGroupStatus,
        user::{UserCYOA, UserType},
    },
};
use doublezero_serviceability_instruction::{compute_budget_prelude, user::create_subscribe_user};
use eyre::Context;
use solana_sdk::{
    instruction::Instruction, message::Message, pubkey::Pubkey, signature::Signature,
};
use std::net::Ipv4Addr;

use crate::{
    commands::{
        accesspass::get::ResolveAccessPassCommand, device::get::GetDeviceCommand,
        feed::get::GetFeedCommand, multicastgroup::get::GetMulticastGroupCommand,
        user::instructions_with_ip_proof,
    },
    DoubleZeroClient,
};

/// Solana's transaction wire-size limit (`solana_packet::PACKET_DATA_SIZE`, not
/// re-exported by the SDK crates this one depends on).
const PACKET_DATA_SIZE: usize = 1232;

/// The bytes that one more group or feed adds to the transaction: its 32-byte key and its
/// one-byte index in the instruction.
const BYTES_PER_EXTRA_ACCOUNT: usize = 33;

#[derive(Debug, PartialEq, Clone)]
pub struct CreateSubscribeUserCommand {
    pub user_type: UserType,
    pub device_pk: Pubkey,
    pub cyoa_type: UserCYOA,
    pub client_ip: Ipv4Addr,
    /// Multicast groups the user is subscribed to at creation, atomically in one
    /// transaction. Must be non-empty; the first entry is the instruction's primary
    /// group and the rest ride as extra group accounts. The publisher/subscriber
    /// flags apply to every group.
    pub mgroup_pks: Vec<Pubkey>,
    pub publisher: bool,
    pub subscriber: bool,
    pub tunnel_endpoint: Ipv4Addr,
    /// Custom owner pubkey (foundation allowlist only). When set, the access pass
    /// is looked up for this owner instead of the payer.
    pub owner: Option<Pubkey>,
    /// Feed accounts for the EdgeSeat metro gate. Each feed must be on the pass, serve the
    /// device's exchange and list at least one target multicast group. The user takes a seat
    /// on each feed.
    pub feed_pks: Vec<Pubkey>,
    /// The AccessPass to attach. `None` attaches the one that `ResolveAccessPassCommand` finds
    /// for the owner.
    pub accesspass_pk: Option<Pubkey>,
    /// RFC-27 proof that the user's owner originated a request from `client_ip`, obtained from the
    /// DoubleZero IP verification service. Supplying it also pulls the Instructions sysvar into
    /// the account list and a native `Ed25519SigVerify` instruction into the transaction; leaving
    /// it `None` produces the pre-RFC-27 shape, which the program accepts until
    /// `require-ip-ownership-proof` is set for the environment.
    ///
    /// On the `owner` override path the proof must name that owner, not the payer: the program
    /// binds it to the user's effective owner.
    pub ip_proof: Option<IpOwnershipProof>,
}

#[derive(Debug, PartialEq, Clone)]
pub struct CreatedSubscribeUser {
    pub signature: Signature,
    pub user_pk: Pubkey,
    /// The feeds that did not fit the transaction, in the order given. The caller sends them
    /// with `SubscribeFeedCommand` after the user activates. A feed that went in with part of
    /// its groups is also in this list.
    pub remaining_feed_pks: Vec<Pubkey>,
}

struct BuiltTransaction {
    instructions: Vec<Instruction>,
    user_pk: Pubkey,
    size: usize,
    group_count: usize,
    feed_count: usize,
    dz_prefix_count: usize,
}

#[derive(Debug, PartialEq)]
struct FeedCreatePlan {
    group_pks: Vec<Pubkey>,
    feed_pks: Vec<Pubkey>,
    remaining_feed_pks: Vec<Pubkey>,
}

impl CreateSubscribeUserCommand {
    /// When the transaction with every group and feed is over the size limit, the command sends
    /// the feeds that fit, and returns the rest in `remaining_feed_pks`.
    pub fn execute(&self, client: &dyn DoubleZeroClient) -> eyre::Result<CreatedSubscribeUser> {
        let mgroup_pks = self.unique_mgroup_pks()?;
        for mgroup_pk in &mgroup_pks {
            let (_, mgroup) = GetMulticastGroupCommand {
                pubkey_or_code: mgroup_pk.to_string(),
            }
            .execute(client)
            .wrap_err_with(|| format!("MulticastGroup not found ({mgroup_pk})"))?;

            if mgroup.status != MulticastGroupStatus::Activated {
                eyre::bail!("MulticastGroup not active ({mgroup_pk})");
            }
        }

        let mut built = self.build(client, &mgroup_pks, &self.feed_pks)?;
        let mut remaining_feed_pks = Vec::new();
        if built.size > PACKET_DATA_SIZE && !self.feed_pks.is_empty() {
            let accounts = mgroup_pks.len() + self.feed_pks.len();
            let over = built.size - PACKET_DATA_SIZE;
            let plan = plan_feed_create(
                &self.feed_groups(client, &mgroup_pks)?,
                &mgroup_pks,
                accounts.saturating_sub(over.div_ceil(BYTES_PER_EXTRA_ACCOUNT)),
            )?;
            built = self.build(client, &plan.group_pks, &plan.feed_pks)?;
            remaining_feed_pks = plan.remaining_feed_pks;
        }
        if built.size > PACKET_DATA_SIZE {
            let over = built.size - PACKET_DATA_SIZE;
            eyre::bail!(
                "subscribing {} multicast groups at create builds a {}-byte transaction, \
                 over the {PACKET_DATA_SIZE}-byte limit ({} dz_prefix account(s) \
                 and {} feed(s) ride along); at most {} group(s) fit; subscribe the rest via \
                 UpdateMulticastGroupRolesCommand after activation",
                built.group_count,
                built.size,
                built.dz_prefix_count,
                built.feed_count,
                built
                    .group_count
                    .saturating_sub(over.div_ceil(BYTES_PER_EXTRA_ACCOUNT)),
            );
        }

        let signature = match built.instructions.len() {
            // No proof: the pre-RFC-27 single-instruction send, byte for byte.
            1 => client.send_transaction(built.instructions.pop().expect("length checked"))?,
            _ => client.send_instructions(built.instructions)?,
        };

        Ok(CreatedSubscribeUser {
            signature,
            user_pk: built.user_pk,
            remaining_feed_pks,
        })
    }

    /// For each feed, the groups of `mgroup_pks` that the feed lists.
    fn feed_groups(
        &self,
        client: &dyn DoubleZeroClient,
        mgroup_pks: &[Pubkey],
    ) -> eyre::Result<Vec<(Pubkey, Vec<Pubkey>)>> {
        self.feed_pks
            .iter()
            .map(|feed_pk| {
                let (_, feed) = GetFeedCommand {
                    pubkey_or_code: feed_pk.to_string(),
                    exchange: None,
                }
                .execute(client)
                .wrap_err_with(|| format!("Feed not found ({feed_pk})"))?;
                let groups = mgroup_pks
                    .iter()
                    .filter(|pk| feed.groups.contains(pk))
                    .copied()
                    .collect();
                Ok((*feed_pk, groups))
            })
            .collect()
    }

    fn unique_mgroup_pks(&self) -> eyre::Result<Vec<Pubkey>> {
        // Deduplicate while preserving order: the processor rejects duplicate group
        // accounts in a batch.
        let mut mgroup_pks: Vec<Pubkey> = Vec::with_capacity(self.mgroup_pks.len());
        for pk in &self.mgroup_pks {
            if !mgroup_pks.contains(pk) {
                mgroup_pks.push(*pk);
            }
        }
        if mgroup_pks.is_empty() {
            eyre::bail!("At least one multicast group is required");
        }
        // `extra_group_count` is a u8 on the wire, so more extras cannot even be
        // encoded. The real bound is the transaction size, which `build` measures.
        if mgroup_pks.len() > usize::from(u8::MAX) + 1 {
            eyre::bail!(
                "{} multicast groups can never fit one transaction; subscribe the rest via UpdateMulticastGroupRolesCommand",
                mgroup_pks.len()
            );
        }
        Ok(mgroup_pks)
    }

    fn build(
        &self,
        client: &dyn DoubleZeroClient,
        mgroup_pks: &[Pubkey],
        feed_pks: &[Pubkey],
    ) -> eyre::Result<BuiltTransaction> {
        let (first_mgroup_pk, extra_mgroup_pks) = mgroup_pks
            .split_first()
            .ok_or_else(|| eyre::eyre!("At least one multicast group is required"))?;

        // When a custom owner is set, look up the access pass for that owner
        let accesspass_payer = self.owner.unwrap_or_else(|| client.get_payer());

        let accesspass_pk = match self.accesspass_pk {
            Some(accesspass_pk) => accesspass_pk,
            // ResolveAccessPassCommand prefers a shared dynamic (UNSPECIFIED) pass and falls
            // back to the exact client-IP pass, matching the onchain user create processors.
            None => {
                ResolveAccessPassCommand {
                    client_ip: self.client_ip,
                    user_payer: accesspass_payer,
                }
                .execute(client)?
                .ok_or_else(|| eyre::eyre!("No Access Pass found for owner"))?
                .0
            }
        };

        let program_id = client.get_program_id();
        let (pda_pubkey, _) = get_user_pda(&program_id, &self.client_ip, self.user_type);

        let (_, device) = GetDeviceCommand {
            pubkey_or_code: self.device_pk.to_string(),
        }
        .execute(client)
        .wrap_err_with(|| format!("Device not found ({})", self.device_pk))?;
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

        let ix = create_subscribe_user(
            &program_id,
            &client.get_payer(),
            &self.device_pk,
            first_mgroup_pk,
            &accesspass_pk,
            dz_prefix_count_u8,
            extra_mgroup_pks,
            feed_pks,
            UserCreateSubscribeArgs {
                user_type: self.user_type,
                cyoa_type: self.cyoa_type,
                client_ip: self.client_ip,
                publisher: self.publisher,
                subscriber: self.subscriber,
                tunnel_endpoint: self.tunnel_endpoint,
                dz_prefix_count: dz_prefix_count_u8,
                owner: self.owner.unwrap_or_default(),
                ip_proof: self.ip_proof,
                extra_group_count: 0, // derived by the builder from extra_mgroup_pks
            },
        );

        // Pair the creation with the Ed25519 instruction that proves its proof before measuring:
        // RFC-27 adds that instruction and two account keys to the same transaction, so the size
        // has to be judged against what actually goes on the wire.
        let instructions = match &self.ip_proof {
            // `accesspass_payer` is the user's effective owner — the same key the program binds
            // the proof to.
            Some(proof) => instructions_with_ip_proof(
                client,
                proof,
                &accesspass_payer,
                &self.client_ip,
                self.user_type as u8,
                ix,
            )?,
            None => vec![ix],
        };

        // Unlike a role update, this transaction also carries the device, one account
        // per device dz_prefix, and the feeds, so no fixed group cap can bound
        // it (16 groups fit a role update but overflow a create on a five-prefix
        // device with a feed). Measure the wire size of the exact transaction
        // send_transaction builds; the builder has already appended the payer's
        // Permission PDA, so it is counted.
        let [cu_limit, heap_frame] = compute_budget_prelude();
        let mut all_instructions = vec![cu_limit, heap_frame];
        all_instructions.extend(instructions.iter().cloned());
        let message = Message::new(&all_instructions, Some(&client.get_payer()));
        let size = 1
            + 64 * usize::from(message.header.num_required_signatures)
            + message.serialize().len();

        Ok(BuiltTransaction {
            instructions,
            user_pk: pda_pubkey,
            size,
            group_count: mgroup_pks.len(),
            feed_count: feed_pks.len(),
            dz_prefix_count,
        })
    }
}

/// The create carries the groups that no feed lists, then whole feeds in order while at most
/// `max_accounts` group and feed accounts fit. It stops at the first feed that does not fit. If
/// no feed fits whole, the create carries the first feed with the groups that fit.
fn plan_feed_create(
    feeds: &[(Pubkey, Vec<Pubkey>)],
    mgroup_pks: &[Pubkey],
    max_accounts: usize,
) -> eyre::Result<FeedCreatePlan> {
    let mut plan = FeedCreatePlan {
        group_pks: mgroup_pks
            .iter()
            .filter(|pk| !feeds.iter().any(|(_, groups)| groups.contains(pk)))
            .copied()
            .collect(),
        feed_pks: Vec::new(),
        remaining_feed_pks: Vec::new(),
    };
    for (index, (feed_pk, groups)) in feeds.iter().enumerate() {
        let new_groups: Vec<Pubkey> = groups
            .iter()
            .filter(|group| !plan.group_pks.contains(group))
            .copied()
            .collect();
        let used = plan.group_pks.len() + plan.feed_pks.len();
        if used + 1 + new_groups.len() <= max_accounts {
            plan.feed_pks.push(*feed_pk);
            plan.group_pks.extend(new_groups);
            continue;
        }
        if plan.feed_pks.is_empty() {
            let room = max_accounts.saturating_sub(used + 1);
            if room == 0 {
                eyre::bail!("feed {feed_pk} with one multicast group does not fit one transaction");
            }
            plan.feed_pks.push(*feed_pk);
            plan.group_pks.extend(new_groups.into_iter().take(room));
        }
        plan.remaining_feed_pks
            .extend(feeds[index..].iter().map(|(pk, _)| *pk));
        break;
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use crate::{
        commands::user::create_subscribe::{
            plan_feed_create, CreateSubscribeUserCommand, FeedCreatePlan,
        },
        tests::utils::{create_test_client, create_test_client_with_ip_verifier},
        DoubleZeroClient,
    };
    use doublezero_ip_proof::IpOwnershipProof;
    use doublezero_serviceability::{
        pda::{get_accesspass_pda, get_permission_pda},
        processors::user::create_subscribe::UserCreateSubscribeArgs,
        state::{
            accesspass::{AccessPass, AccessPassStatus, AccessPassType},
            accountdata::AccountData,
            accounttype::AccountType,
            device::Device,
            feed::Feed,
            multicastgroup::{MulticastGroup, MulticastGroupStatus},
            user::{UserCYOA, UserType},
        },
    };
    use doublezero_serviceability_instruction::{
        compute_budget_prelude, ip_proof::with_ed25519_verification, user::create_subscribe_user,
    };
    use mockall::predicate;
    use solana_sdk::{
        message::Message,
        pubkey::Pubkey,
        signature::{Keypair, Signature},
        signer::Signer,
    };
    use std::net::Ipv4Addr;

    #[test]
    fn test_commands_user_create_subscribe() {
        let mut client = create_test_client();

        let program_id = client.get_program_id();
        let payer = client.get_payer();
        let device_pk = Pubkey::new_unique();
        let mgroup_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        let mgroup = MulticastGroup {
            status: MulticastGroupStatus::Activated,
            ..Default::default()
        };
        client
            .expect_get()
            .with(predicate::eq(mgroup_pk))
            .returning(move |_| Ok(AccountData::MulticastGroup(mgroup.clone())));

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

        let expected = create_subscribe_user(
            &program_id,
            &payer,
            &device_pk,
            &mgroup_pk,
            &accesspass_pubkey,
            1,
            &[],
            &[],
            UserCreateSubscribeArgs {
                user_type: UserType::IBRLWithAllocatedIP,
                cyoa_type: UserCYOA::GREOverDIA,
                client_ip,
                publisher: true,
                subscriber: false,
                tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
                dz_prefix_count: 1,
                owner: Pubkey::default(),
                ip_proof: None,
                extra_group_count: 0,
            },
        );
        client
            .expect_send_transaction()
            .with(predicate::eq(expected))
            .returning(|_| Ok(Signature::new_unique()));

        let res = CreateSubscribeUserCommand {
            user_type: UserType::IBRLWithAllocatedIP,
            device_pk,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip,
            mgroup_pks: vec![mgroup_pk],
            publisher: true,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            owner: None,
            feed_pks: vec![],
            accesspass_pk: None,
            ip_proof: None,
        }
        .execute(&client);

        assert!(res.is_ok());
    }

    /// Mock the lookups a create with `mgroup_pks` needs: every group Activated, the
    /// access pass at the exact-IP PDA, and a device advertising `dz_prefixes`.
    ///
    /// `accesspass_owner` is the key the pass belongs to — the payer, or the `--owner`
    /// override on the foundation-allowlist path.
    fn expect_create_lookups(
        client: &mut crate::MockDoubleZeroClient,
        accesspass_owner: Pubkey,
        mgroup_pks: &[Pubkey],
        device_pk: Pubkey,
        client_ip: Ipv4Addr,
        dz_prefixes: &str,
    ) {
        let program_id = client.get_program_id();

        for mgroup_pk in mgroup_pks.iter().copied() {
            let mgroup = MulticastGroup {
                status: MulticastGroupStatus::Activated,
                ..Default::default()
            };
            client
                .expect_get()
                .with(predicate::eq(mgroup_pk))
                .returning(move |_| Ok(AccountData::MulticastGroup(mgroup.clone())));
        }

        let (accesspass_pubkey, _) = get_accesspass_pda(&program_id, &client_ip, &accesspass_owner);
        let accesspass = AccessPass {
            account_type: AccountType::AccessPass,
            bump_seed: 0,
            accesspass_type: AccessPassType::Prepaid,
            client_ip,
            user_payer: accesspass_owner,
            last_access_epoch: 0,
            connection_count: 0,
            status: AccessPassStatus::Requested,
            owner: accesspass_owner,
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
            get_accesspass_pda(&program_id, &Ipv4Addr::UNSPECIFIED, &accesspass_owner);
        client
            .expect_get()
            .with(predicate::eq(dynamic_accesspass_pubkey))
            .returning(|_| Err(eyre::eyre!("account not found")));

        let device = Device {
            account_type: AccountType::Device,
            dz_prefixes: dz_prefixes.parse().unwrap(),
            ..Default::default()
        };
        client
            .expect_get()
            .with(predicate::eq(device_pk))
            .returning(move |_| Ok(AccountData::Device(device.clone())));
    }

    const FIVE_PREFIXES: &str = "10.0.0.0/24,10.0.1.0/24,10.0.2.0/24,10.0.3.0/24,10.0.4.0/24";

    /// A batch a role update would accept (16 groups) overflows the create
    /// transaction on a five-prefix device. With no feed to send later, the SDK
    /// refuses it with the measured size, before anything is sent.
    #[test]
    fn test_commands_user_create_subscribe_rejects_a_batch_over_the_size_limit() {
        let mut client = create_test_client();
        let device_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);
        let mgroup_pks: Vec<Pubkey> = (0..16).map(|_| Pubkey::new_unique()).collect();
        let payer = client.get_payer();
        expect_create_lookups(
            &mut client,
            payer,
            &mgroup_pks,
            device_pk,
            client_ip,
            FIVE_PREFIXES,
        );
        client.expect_send_transaction().times(0);

        let err = CreateSubscribeUserCommand {
            user_type: UserType::Multicast,
            device_pk,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip,
            mgroup_pks,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            owner: None,
            feed_pks: vec![],
            accesspass_pk: None,
            ip_proof: None,
        }
        .execute(&client)
        .unwrap_err();
        assert!(
            err.to_string().contains("1232-byte limit"),
            "unexpected error: {err}"
        );
    }

    /// The daemon folds at most eight groups into a create (`MAX_CREATE_GROUPS`);
    /// that batch fits even on a five-prefix device with a feed.
    #[test]
    fn test_commands_user_create_subscribe_max_daemon_fold_fits_the_size_limit() {
        let mut client = create_test_client();
        let device_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);
        let mgroup_pks: Vec<Pubkey> = (0..8).map(|_| Pubkey::new_unique()).collect();
        let payer = client.get_payer();
        expect_create_lookups(
            &mut client,
            payer,
            &mgroup_pks,
            device_pk,
            client_ip,
            FIVE_PREFIXES,
        );
        client
            .expect_send_transaction()
            .times(1)
            .returning(|_| Ok(Signature::new_unique()));

        let res = CreateSubscribeUserCommand {
            user_type: UserType::Multicast,
            device_pk,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip,
            mgroup_pks,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            owner: None,
            feed_pks: vec![Pubkey::new_unique()],
            accesspass_pk: None,
            ip_proof: None,
        }
        .execute(&client);
        assert!(res.is_ok(), "{res:?}");
    }

    /// The size check counts the Permission PDA the builder appends exactly once: a
    /// 14-group batch on a five-prefix device with a feed measures 1223 bytes, Permission
    /// account included, and is sent rather than rejected for headroom it does not need.
    #[test]
    fn test_commands_user_create_subscribe_accepts_a_batch_near_the_size_limit() {
        let mut client = create_test_client();
        let device_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);
        let mgroup_pks: Vec<Pubkey> = (0..14).map(|_| Pubkey::new_unique()).collect();
        let payer = client.get_payer();
        let (permission_pk, _) = get_permission_pda(&client.get_program_id(), &payer);
        expect_create_lookups(
            &mut client,
            payer,
            &mgroup_pks,
            device_pk,
            client_ip,
            FIVE_PREFIXES,
        );
        client
            .expect_send_transaction()
            .times(1)
            .returning(move |ix| {
                assert_eq!(ix.accounts.last().unwrap().pubkey, permission_pk);
                let [cu_limit, heap_frame] = compute_budget_prelude();
                let message = Message::new(&[cu_limit, heap_frame, ix], Some(&payer));
                let tx_size = 1
                    + 64 * usize::from(message.header.num_required_signatures)
                    + message.serialize().len();
                assert!(
                    (1200..=1232).contains(&tx_size),
                    "expected a near-limit transaction, got {tx_size} bytes"
                );
                Ok(Signature::new_unique())
            });

        let res = CreateSubscribeUserCommand {
            user_type: UserType::Multicast,
            device_pk,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip,
            mgroup_pks,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            owner: None,
            feed_pks: vec![Pubkey::new_unique()],
            accesspass_pk: None,
            ip_proof: None,
        }
        .execute(&client);
        assert!(res.is_ok(), "{res:?}");
    }

    #[test]
    fn test_commands_user_create_subscribe_sends_the_selected_access_pass() {
        let mut client = create_test_client();
        let device_pk = Pubkey::new_unique();
        let mgroup_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);
        let selected_pk = Pubkey::new_unique();
        let mgroup = MulticastGroup {
            status: MulticastGroupStatus::Activated,
            ..Default::default()
        };
        client
            .expect_get()
            .with(predicate::eq(mgroup_pk))
            .returning(move |_| Ok(AccountData::MulticastGroup(mgroup.clone())));
        let device = Device {
            account_type: AccountType::Device,
            dz_prefixes: "10.0.0.0/24".parse().unwrap(),
            ..Default::default()
        };
        client
            .expect_get()
            .with(predicate::eq(device_pk))
            .returning(move |_| Ok(AccountData::Device(device.clone())));
        client
            .expect_send_transaction()
            .times(1)
            .returning(move |ix| {
                assert_eq!(ix.accounts[3].pubkey, selected_pk);
                Ok(Signature::new_unique())
            });

        let res = CreateSubscribeUserCommand {
            user_type: UserType::Multicast,
            device_pk,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip,
            mgroup_pks: vec![mgroup_pk],
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            owner: None,
            feed_pks: vec![Pubkey::new_unique()],
            accesspass_pk: Some(selected_pk),
            ip_proof: None,
        }
        .execute(&client);
        assert!(res.is_ok(), "{res:?}");
    }

    fn expect_feed(client: &mut crate::MockDoubleZeroClient, feed_pk: Pubkey, groups: &[Pubkey]) {
        let feed = Feed {
            account_type: AccountType::Feed,
            groups: groups.to_vec(),
            ..Default::default()
        };
        client
            .expect_get()
            .with(predicate::eq(feed_pk))
            .returning(move |_| Ok(AccountData::Feed(feed.clone())));
    }

    fn expected_feed_create(
        client: &crate::MockDoubleZeroClient,
        device_pk: Pubkey,
        client_ip: Ipv4Addr,
        group_pks: &[Pubkey],
        feed_pks: &[Pubkey],
    ) -> solana_sdk::instruction::Instruction {
        let program_id = client.get_program_id();
        let payer = client.get_payer();
        create_subscribe_user(
            &program_id,
            &payer,
            &device_pk,
            &group_pks[0],
            &get_accesspass_pda(&program_id, &client_ip, &payer).0,
            5,
            &group_pks[1..],
            feed_pks,
            UserCreateSubscribeArgs {
                user_type: UserType::Multicast,
                cyoa_type: UserCYOA::GREOverDIA,
                client_ip,
                publisher: false,
                subscriber: true,
                tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
                dz_prefix_count: 5,
                owner: Pubkey::default(),
                ip_proof: None,
                extra_group_count: 0,
            },
        )
    }

    fn feed_command(
        device_pk: Pubkey,
        client_ip: Ipv4Addr,
        mgroup_pks: Vec<Pubkey>,
        feed_pks: Vec<Pubkey>,
    ) -> CreateSubscribeUserCommand {
        CreateSubscribeUserCommand {
            user_type: UserType::Multicast,
            device_pk,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip,
            mgroup_pks,
            publisher: false,
            subscriber: true,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            owner: None,
            feed_pks,
            accesspass_pk: None,
            ip_proof: None,
        }
    }

    // On a five-prefix device, 15 group and feed accounts fit. Shreds with 10 groups takes 11, so
    // kalshi with 5 groups does not fit and comes back for SubscribeFeed.
    #[test]
    fn test_commands_user_create_subscribe_returns_the_feeds_that_do_not_fit() {
        let mut client = create_test_client();
        let device_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);
        let mgroup_pks: Vec<Pubkey> = (0..15).map(|_| Pubkey::new_unique()).collect();
        let (shreds, kalshi) = (Pubkey::new_unique(), Pubkey::new_unique());
        let payer = client.get_payer();
        expect_create_lookups(
            &mut client,
            payer,
            &mgroup_pks,
            device_pk,
            client_ip,
            FIVE_PREFIXES,
        );
        expect_feed(&mut client, shreds, &mgroup_pks[..10]);
        expect_feed(&mut client, kalshi, &mgroup_pks[10..]);
        let expected =
            expected_feed_create(&client, device_pk, client_ip, &mgroup_pks[..10], &[shreds]);
        client
            .expect_send_transaction()
            .times(1)
            .with(predicate::eq(expected))
            .returning(|_| Ok(Signature::new_unique()));

        let created = feed_command(device_pk, client_ip, mgroup_pks, vec![shreds, kalshi])
            .execute(&client)
            .unwrap();

        assert_eq!(created.remaining_feed_pks, vec![kalshi]);
    }

    // Shreds with 15 groups needs 16 accounts, so the create carries shreds with 14 groups, and
    // shreds comes back for SubscribeFeed to add the 15th group.
    #[test]
    fn test_commands_user_create_subscribe_sends_part_of_a_feed_that_does_not_fit() {
        let mut client = create_test_client();
        let device_pk = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);
        let mgroup_pks: Vec<Pubkey> = (0..15).map(|_| Pubkey::new_unique()).collect();
        let shreds = Pubkey::new_unique();
        let payer = client.get_payer();
        expect_create_lookups(
            &mut client,
            payer,
            &mgroup_pks,
            device_pk,
            client_ip,
            FIVE_PREFIXES,
        );
        expect_feed(&mut client, shreds, &mgroup_pks);
        let expected =
            expected_feed_create(&client, device_pk, client_ip, &mgroup_pks[..14], &[shreds]);
        client
            .expect_send_transaction()
            .times(1)
            .with(predicate::eq(expected))
            .returning(|_| Ok(Signature::new_unique()));

        let created = feed_command(device_pk, client_ip, mgroup_pks, vec![shreds])
            .execute(&client)
            .unwrap();

        assert_eq!(created.remaining_feed_pks, vec![shreds]);
    }

    #[test]
    fn test_plan_feed_create_takes_every_feed_that_fits() {
        let (shreds, kalshi) = (Pubkey::new_unique(), Pubkey::new_unique());
        let (g0, g1, g2) = (
            Pubkey::new_unique(),
            Pubkey::new_unique(),
            Pubkey::new_unique(),
        );
        let feeds = vec![(shreds, vec![g0, g1]), (kalshi, vec![g1, g2])];

        let plan = plan_feed_create(&feeds, &[g0, g1, g2], 5).unwrap();

        assert_eq!(
            plan,
            FeedCreatePlan {
                group_pks: vec![g0, g1, g2],
                feed_pks: vec![shreds, kalshi],
                remaining_feed_pks: vec![],
            }
        );
    }

    // Kalshi needs 2 more accounts and only 1 is left, so kalshi and every later feed wait for
    // SubscribeFeed, even when a later feed would fit.
    #[test]
    fn test_plan_feed_create_stops_at_the_first_feed_that_does_not_fit() {
        let (shreds, kalshi, wombat) = (
            Pubkey::new_unique(),
            Pubkey::new_unique(),
            Pubkey::new_unique(),
        );
        let (g0, g1, g2) = (
            Pubkey::new_unique(),
            Pubkey::new_unique(),
            Pubkey::new_unique(),
        );
        let feeds = vec![
            (shreds, vec![g0, g1]),
            (kalshi, vec![g2]),
            (wombat, vec![g0]),
        ];

        let plan = plan_feed_create(&feeds, &[g0, g1, g2], 4).unwrap();

        assert_eq!(
            plan,
            FeedCreatePlan {
                group_pks: vec![g0, g1],
                feed_pks: vec![shreds],
                remaining_feed_pks: vec![kalshi, wombat],
            }
        );
    }

    #[test]
    fn test_plan_feed_create_sends_part_of_a_first_feed_that_does_not_fit() {
        let shreds = Pubkey::new_unique();
        let groups: Vec<Pubkey> = (0..4).map(|_| Pubkey::new_unique()).collect();
        let feeds = vec![(shreds, groups.clone())];

        let plan = plan_feed_create(&feeds, &groups, 3).unwrap();

        assert_eq!(
            plan,
            FeedCreatePlan {
                group_pks: groups[..2].to_vec(),
                feed_pks: vec![shreds],
                remaining_feed_pks: vec![shreds],
            }
        );
    }

    #[test]
    fn test_plan_feed_create_keeps_the_groups_that_no_feed_lists() {
        let shreds = Pubkey::new_unique();
        let (g0, g1, g2) = (
            Pubkey::new_unique(),
            Pubkey::new_unique(),
            Pubkey::new_unique(),
        );
        let feeds = vec![(shreds, vec![g1, g2])];

        let plan = plan_feed_create(&feeds, &[g0, g1, g2], 3).unwrap();

        assert_eq!(
            plan,
            FeedCreatePlan {
                group_pks: vec![g0, g1],
                feed_pks: vec![shreds],
                remaining_feed_pks: vec![shreds],
            }
        );
    }

    #[test]
    fn test_plan_feed_create_refuses_when_one_group_and_one_feed_do_not_fit() {
        let shreds = Pubkey::new_unique();
        let g0 = Pubkey::new_unique();
        let feeds = vec![(shreds, vec![g0])];

        let err = plan_feed_create(&feeds, &[g0], 1).unwrap_err();

        assert_eq!(
            err.to_string(),
            format!("feed {shreds} with one multicast group does not fit one transaction")
        );
    }

    /// The RFC-27 path on the `--owner` override: the access pass, and therefore the proof, belong
    /// to the owner, not the payer. The program binds the proof to the user's effective owner, so
    /// a proof naming the payer here would be rejected onchain.
    #[test]
    fn test_commands_user_create_subscribe_with_ip_proof_for_the_owner() {
        let verifier = Keypair::new();
        let mut client = create_test_client_with_ip_verifier(verifier.pubkey());

        let program_id = client.get_program_id();
        let device_pk = Pubkey::new_unique();
        let mgroup_pk = Pubkey::new_unique();
        let owner = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        expect_create_lookups(
            &mut client,
            owner,
            &[mgroup_pk],
            device_pk,
            client_ip,
            "10.0.0.0/24",
        );

        let proof = proof_for(&verifier, owner, client_ip);
        let expected_create = create_subscribe_user(
            &program_id,
            &client.get_payer(),
            &device_pk,
            &mgroup_pk,
            &get_accesspass_pda(&program_id, &client_ip, &owner).0,
            1,
            &[],
            &[],
            UserCreateSubscribeArgs {
                user_type: UserType::IBRLWithAllocatedIP,
                cyoa_type: UserCYOA::GREOverDIA,
                client_ip,
                publisher: true,
                subscriber: false,
                tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
                dz_prefix_count: 1,
                owner,
                ip_proof: Some(proof),
                extra_group_count: 0,
            },
        );
        let expected =
            with_ed25519_verification(&verifier.pubkey(), &proof, expected_create).to_vec();
        client
            .expect_send_instructions()
            .with(predicate::eq(expected))
            .returning(|_| Ok(Signature::new_unique()));

        let res =
            command(client_ip, device_pk, mgroup_pk, Some(owner), Some(proof)).execute(&client);
        assert!(res.is_ok(), "{res:?}");
    }

    /// On the override path a proof naming the payer instead of the owner is exactly the mistake
    /// the local check exists to catch.
    #[test]
    fn test_commands_user_create_subscribe_with_ip_proof_rejects_payer_bound_proof() {
        let verifier = Keypair::new();
        let mut client = create_test_client_with_ip_verifier(verifier.pubkey());

        let payer = client.get_payer();
        let device_pk = Pubkey::new_unique();
        let mgroup_pk = Pubkey::new_unique();
        let owner = Pubkey::new_unique();
        let client_ip = Ipv4Addr::new(192, 168, 1, 10);

        expect_create_lookups(
            &mut client,
            owner,
            &[mgroup_pk],
            device_pk,
            client_ip,
            "10.0.0.0/24",
        );

        let err = command(
            client_ip,
            device_pk,
            mgroup_pk,
            Some(owner),
            Some(proof_for(&verifier, payer, client_ip)),
        )
        .execute(&client)
        .expect_err("a proof bound to the payer must not be sent for an owner-override user");
        assert!(err.to_string().contains("was issued for"), "{err}");
    }

    fn command(
        client_ip: Ipv4Addr,
        device_pk: Pubkey,
        mgroup_pk: Pubkey,
        owner: Option<Pubkey>,
        ip_proof: Option<IpOwnershipProof>,
    ) -> CreateSubscribeUserCommand {
        CreateSubscribeUserCommand {
            user_type: UserType::IBRLWithAllocatedIP,
            device_pk,
            cyoa_type: UserCYOA::GREOverDIA,
            client_ip,
            mgroup_pks: vec![mgroup_pk],
            publisher: true,
            subscriber: false,
            tunnel_endpoint: Ipv4Addr::UNSPECIFIED,
            owner,
            feed_pks: vec![],
            accesspass_pk: None,
            ip_proof,
        }
    }

    /// A proof the command will accept: signed by `verifier`, naming the user's effective owner.
    fn proof_for(verifier: &Keypair, owner: Pubkey, client_ip: Ipv4Addr) -> IpOwnershipProof {
        doublezero_ip_proof::sign(
            verifier,
            &owner,
            &client_ip,
            931,
            UserType::IBRLWithAllocatedIP as u8,
        )
    }
}
