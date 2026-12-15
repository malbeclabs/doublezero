//! `UpdateMulticastGroup` signed by the builder of a group created on its bond. The builder may
//! change the code, with its claims, and nothing else. Everyone else needs MULTICAST_ADMIN.

use doublezero_serviceability::{
    error::DoubleZeroError,
    instructions::DoubleZeroInstruction,
    pda::{get_bond_mirror_pda, get_globalstate_pda, get_index_pda, get_permission_pda},
    processors::{
        bond_mirror::write::BondMirrorWriteArgs,
        globalstate::setfeatureflags::SetFeatureFlagsArgs,
        multicastgroup::{
            create::MulticastGroupCreateArgs,
            update::{FeedCountUpdate, MulticastGroupUpdateArgs},
        },
        permission::create::PermissionCreateArgs,
    },
    seeds::SEED_MULTICAST_GROUP,
    state::{bond_mirror::BondTier, feature_flags::FeatureFlag, permission::permission_flags},
};
use doublezero_serviceability_instruction as dzi;
use solana_program_test::*;
use solana_sdk::{
    instruction::{AccountMeta, Instruction, InstructionError},
    pubkey::Pubkey,
    signature::{Keypair, Signer},
    transaction::{Transaction, TransactionError},
};

mod test_helpers;
use test_helpers::*;

const TIER: BondTier = BondTier::UpTo1Gbps;
const MISSING_CLAIMS: &str = "A builder's rename must pass the Index accounts of the current and the new code, and the code it read";

struct Cluster {
    banks_client: BanksClient,
    program_id: Pubkey,
    foundation: Keypair,
    relayer: Keypair,
    globalstate: Pubkey,
}

fn custom(err: DoubleZeroError) -> Result<(), TransactionError> {
    Err(TransactionError::InstructionError(
        0,
        InstructionError::Custom(custom_code(err)),
    ))
}

async fn cluster() -> Cluster {
    let program_id = Pubkey::new_unique();
    let (mut banks_client, foundation, recent_blockhash) =
        init_test_with_accounts(program_id, &[]).await;
    init_globalstate_and_config(&mut banks_client, program_id, &foundation, recent_blockhash).await;
    let (globalstate, _) = get_globalstate_pda(&program_id);
    let relayer = Keypair::new();
    transfer(
        &mut banks_client,
        &foundation,
        &relayer.pubkey(),
        100_000_000,
    )
    .await;
    let mut c = Cluster {
        banks_client,
        program_id,
        foundation,
        relayer,
        globalstate,
    };
    c.set_bonded_feeds(true).await;
    let foundation = c.foundation.insecure_clone();
    let (relayer_permission, _) = get_permission_pda(&program_id, &c.relayer.pubkey());
    let ix = instruction(
        program_id,
        DoubleZeroInstruction::CreatePermission(PermissionCreateArgs {
            user_payer: c.relayer.pubkey(),
            permissions: permission_flags::BOND_ORACLE,
        }),
        vec![
            AccountMeta::new(relayer_permission, false),
            AccountMeta::new_readonly(globalstate, false),
        ],
        &foundation.pubkey(),
        &[],
    );
    c.run(&foundation, ix).await.unwrap();
    c
}

/// An instruction with the payer and the system program after `accounts`, then `tail`.
fn instruction(
    program_id: Pubkey,
    instruction: DoubleZeroInstruction,
    accounts: Vec<AccountMeta>,
    payer: &Pubkey,
    tail: &[AccountMeta],
) -> Instruction {
    Instruction::new_with_bytes(
        program_id,
        &borsh::to_vec(&instruction).unwrap(),
        [
            accounts,
            vec![
                AccountMeta::new(*payer, true),
                AccountMeta::new(solana_system_interface::program::ID, false),
            ],
            tail.to_vec(),
        ]
        .concat(),
    )
}

/// The log line of a builder refusal. `None` means a check that writes no log refused the call,
/// such as the admin check. Every builder check writes one, so the entrypoint's line of the
/// instruction is then the last program log.
///
/// The program logs reach the test only under `cargo test-sbf`, as in `multicastgroup_code_test`.
type Line = Option<String>;

impl Cluster {
    /// Run `ix` and check that it fails with `err` and, as its last program log, `line`.
    async fn assert_refused(
        &mut self,
        signer: &Keypair,
        ix: Instruction,
        err: Result<(), TransactionError>,
        line: Line,
    ) {
        let blockhash = wait_for_new_blockhash(&mut self.banks_client).await;
        let mut tx = Transaction::new_with_payer(&[ix], Some(&signer.pubkey()));
        tx.sign(&[signer], blockhash);
        let outcome = self
            .banks_client
            .process_transaction_with_metadata(tx)
            .await
            .expect("banks client failed");
        assert_eq!(outcome.result, err);
        let logs = outcome.metadata.expect("metadata").log_messages;
        match line {
            // The last program log comes before "consumed" and "failed".
            Some(line) => assert_eq!(
                logs[logs.len() - 3],
                format!("Program log: {line}"),
                "{logs:#?}"
            ),
            // The entrypoint's line is the last: no builder check wrote its refusal.
            None => assert!(
                logs[logs.len() - 3].starts_with("Program log: Instruction: UpdateMulticastGroup("),
                "{logs:#?}"
            ),
        }
    }

    async fn run(&mut self, signer: &Keypair, ix: Instruction) -> Result<(), TransactionError> {
        let blockhash = wait_for_new_blockhash(&mut self.banks_client).await;
        let mut tx = Transaction::new_with_payer(&[ix], Some(&signer.pubkey()));
        tx.sign(&[signer], blockhash);
        self.banks_client
            .process_transaction_with_metadata(tx)
            .await
            .expect("banks client failed")
            .result
    }

    async fn set_bonded_feeds(&mut self, on: bool) {
        let foundation = self.foundation.insecure_clone();
        let ix = instruction(
            self.program_id,
            DoubleZeroInstruction::SetFeatureFlags(SetFeatureFlagsArgs {
                feature_flags: if on {
                    FeatureFlag::AllowBondedFeeds.to_mask()
                } else {
                    0
                },
            }),
            vec![AccountMeta::new(self.globalstate, false)],
            &foundation.pubkey(),
            &[],
        );
        self.run(&foundation, ix).await.unwrap();
    }

    async fn funded(&mut self) -> Keypair {
        let key = Keypair::new();
        transfer(
            &mut self.banks_client,
            &self.foundation,
            &key.pubkey(),
            1_000_000_000,
        )
        .await;
        key
    }

    /// A group that `builder` creates on a fresh bond of its own.
    async fn bonded_group(&mut self, builder: &Keypair, code: &str) -> (Pubkey, Pubkey) {
        let bond_ref = Pubkey::new_unique();
        let relayer = self.relayer.insecure_clone();
        let ix = instruction(
            self.program_id,
            DoubleZeroInstruction::WriteBondMirror(BondMirrorWriteArgs {
                bond_ref,
                builder: builder.pubkey(),
                tier: TIER,
                committed_rate_bits_per_sec: TIER.max_rate_bits_per_sec(),
                source_slot: 1,
            }),
            vec![
                AccountMeta::new(get_bond_mirror_pda(&self.program_id, &bond_ref).0, false),
                AccountMeta::new_readonly(self.globalstate, false),
            ],
            &relayer.pubkey(),
            &[AccountMeta::new_readonly(
                get_permission_pda(&self.program_id, &relayer.pubkey()).0,
                false,
            )],
        );
        self.run(&relayer, ix).await.unwrap();

        let index = get_globalstate(&mut self.banks_client, self.globalstate)
            .await
            .account_index
            + 1;
        let ix = dzi::multicastgroup::create_multicast_group(
            &self.program_id,
            &builder.pubkey(),
            index,
            MulticastGroupCreateArgs {
                code: code.to_string(),
                max_bandwidth: TIER.max_rate_bits_per_sec(),
                owner: builder.pubkey(),
                use_onchain_allocation: true,
                bond_ref,
            },
        );
        let group = ix.accounts[0].pubkey;
        self.run(builder, ix).await.unwrap();
        (group, bond_ref)
    }

    fn rename_ix(
        &self,
        builder: &Pubkey,
        group: Pubkey,
        bond_ref: Pubkey,
        read: &str,
        code: &str,
    ) -> Instruction {
        dzi::multicastgroup::rename_multicast_group_as_builder(
            &self.program_id,
            builder,
            &group,
            &bond_ref,
            read,
            code,
        )
    }

    async fn holder(&mut self, code: &str) -> Option<Pubkey> {
        let (key, _) = get_index_pda(&self.program_id, SEED_MULTICAST_GROUP, code);
        Some(
            get_account_data(&mut self.banks_client, key)
                .await?
                .get_index()
                .ok()?
                .pk,
        )
    }

    async fn code(&mut self, group: Pubkey) -> String {
        get_account_data(&mut self.banks_client, group)
            .await
            .expect("the group should exist")
            .get_multicastgroup()
            .unwrap()
            .code
    }
}

#[tokio::test]
async fn test_a_builder_renames_its_own_group() {
    let mut c = cluster().await;
    let builder = c.funded().await;
    let (group, bond_ref) = c.bonded_group(&builder, "alpha").await;

    let ix = c.rename_ix(&builder.pubkey(), group, bond_ref, "alpha", "beta");
    c.run(&builder, ix).await.unwrap();
    assert_eq!(c.code(group).await, "beta");
    assert_eq!(c.holder("beta").await, Some(group));
    assert_eq!(c.holder("alpha").await, None);

    // The old code is free for a new group, and the new one is taken.
    let (other, other_bond) = c.bonded_group(&builder, "alpha").await;
    assert_eq!(c.holder("alpha").await, Some(other));
    let ix = c.rename_ix(&builder.pubkey(), other, other_bond, "alpha", "BETA");
    // The builder checks pass, and the Index create refuses the taken code without a log.
    c.assert_refused(
        &builder,
        ix,
        Err(TransactionError::InstructionError(
            0,
            InstructionError::AccountAlreadyInitialized,
        )),
        None,
    )
    .await;
    assert_eq!(c.code(other).await, "alpha");
}

#[tokio::test]
async fn test_a_builder_cannot_rename_another_builders_group() {
    let mut c = cluster().await;
    let builder = c.funded().await;
    let other = c.funded().await;
    let (group, bond_ref) = c.bonded_group(&builder, "alpha").await;

    let ix = c.rename_ix(&other.pubkey(), group, bond_ref, "alpha", "beta");
    c.assert_refused(&other, ix, custom(DoubleZeroError::NotAllowed), None)
        .await;
    assert_eq!(c.code(group).await, "alpha");
}

#[tokio::test]
async fn test_a_builder_can_change_only_the_code() {
    let mut c = cluster().await;
    let builder = c.funded().await;
    let (group, bond_ref) = c.bonded_group(&builder, "alpha").await;
    let mirror = AccountMeta::new_readonly(get_bond_mirror_pda(&c.program_id, &bond_ref).0, false);

    let changes = [
        MulticastGroupUpdateArgs {
            max_bandwidth: Some(1),
            ..Default::default()
        },
        MulticastGroupUpdateArgs {
            publisher_count: Some(1),
            ..Default::default()
        },
        MulticastGroupUpdateArgs {
            subscriber_count: Some(1),
            ..Default::default()
        },
        MulticastGroupUpdateArgs {
            owner: Some(Pubkey::new_unique()),
            ..Default::default()
        },
        MulticastGroupUpdateArgs {
            private: Some(true),
            ..Default::default()
        },
        MulticastGroupUpdateArgs {
            max_publishers: Some(1),
            ..Default::default()
        },
        MulticastGroupUpdateArgs {
            max_subscribers: Some(1),
            ..Default::default()
        },
        MulticastGroupUpdateArgs {
            autosubscribe: Some(1),
            ..Default::default()
        },
        MulticastGroupUpdateArgs {
            multicast_ip: Some([239, 0, 0, 9].into()),
            ..Default::default()
        },
        MulticastGroupUpdateArgs {
            feed_count: Some(FeedCountUpdate {
                expected: 0,
                new: 1,
            }),
            ..Default::default()
        },
        MulticastGroupUpdateArgs {
            expected_private_caps_hash: Some([0; 32]),
            ..Default::default()
        },
    ];
    for change in changes {
        // With the code as well, so the change rides on a rename the builder may make.
        let mut ix = dzi::multicastgroup::update_multicast_group(
            &c.program_id,
            &builder.pubkey(),
            &group,
            "alpha",
            MulticastGroupUpdateArgs {
                code: Some("beta".to_string()),
                ..change.clone()
            },
        );
        ix.accounts.push(mirror.clone());
        c.assert_refused(
            &builder,
            ix,
            custom(DoubleZeroError::NotAllowed),
            Some("A group's builder can change its code and nothing else".to_string()),
        )
        .await;
    }
    assert_eq!(c.code(group).await, "alpha");
}

#[tokio::test]
async fn test_a_builder_rename_must_pass_its_claims() {
    let mut c = cluster().await;
    let builder = c.funded().await;
    let (group, bond_ref) = c.bonded_group(&builder, "alpha").await;

    // Without the two Index accounts: the permission, the mirror and nothing else.
    let mut ix = c.rename_ix(&builder.pubkey(), group, bond_ref, "alpha", "beta");
    let mirror = ix.accounts.pop().unwrap();
    ix.accounts.truncate(ix.accounts.len() - 2);
    ix.accounts.push(mirror);
    c.assert_refused(
        &builder,
        ix,
        custom(DoubleZeroError::MulticastGroupCodeClaimMissing),
        Some(MISSING_CLAIMS.to_string()),
    )
    .await;

    // Without the code it read.
    let mut ix = c.rename_ix(&builder.pubkey(), group, bond_ref, "alpha", "beta");
    let mut data = MulticastGroupUpdateArgs {
        code: Some("beta".to_string()),
        ..Default::default()
    };
    data.expected_code = None;
    ix.data = borsh::to_vec(&DoubleZeroInstruction::UpdateMulticastGroup(data)).unwrap();
    c.assert_refused(
        &builder,
        ix,
        custom(DoubleZeroError::MulticastGroupCodeClaimMissing),
        Some(MISSING_CLAIMS.to_string()),
    )
    .await;

    // A code longer than 32 bytes, as at create.
    let ix = c.rename_ix(&builder.pubkey(), group, bond_ref, "alpha", &"a".repeat(33));
    c.assert_refused(
        &builder,
        ix,
        custom(DoubleZeroError::CodeTooLong),
        Some("Multicast group code is 33 bytes, more than 32".to_string()),
    )
    .await;
    assert_eq!(c.code(group).await, "alpha");
    assert_eq!(c.holder("alpha").await, Some(group));
}

#[tokio::test]
async fn test_a_builder_rename_needs_bonded_feeds() {
    let mut c = cluster().await;
    let builder = c.funded().await;
    let (group, bond_ref) = c.bonded_group(&builder, "alpha").await;
    c.set_bonded_feeds(false).await;

    let ix = c.rename_ix(&builder.pubkey(), group, bond_ref, "alpha", "beta");
    c.assert_refused(&builder, ix, custom(DoubleZeroError::NotAllowed), None)
        .await;
    assert_eq!(c.code(group).await, "alpha");
}

#[tokio::test]
async fn test_a_stranger_and_an_admin_keep_their_answers() {
    let mut c = cluster().await;
    let builder = c.funded().await;
    let stranger = c.funded().await;
    let (group, bond_ref) = c.bonded_group(&builder, "alpha").await;
    let (_, _) = c.bonded_group(&builder, "taken").await;

    // A stranger gets NotAllowed, even for a taken code.
    let ix = c.rename_ix(&stranger.pubkey(), group, bond_ref, "alpha", "taken");
    c.assert_refused(&stranger, ix, custom(DoubleZeroError::NotAllowed), None)
        .await;

    // The admin renames the builder's group with PR 1's account list, without the mirror.
    let foundation = c.foundation.insecure_clone();
    let ix = dzi::multicastgroup::update_multicast_group(
        &c.program_id,
        &foundation.pubkey(),
        &group,
        "alpha",
        MulticastGroupUpdateArgs {
            code: Some("gamma".to_string()),
            max_bandwidth: Some(1_000),
            ..Default::default()
        },
    );
    c.run(&foundation, ix).await.unwrap();
    assert_eq!(c.code(group).await, "gamma");
    assert_eq!(c.holder("gamma").await, Some(group));
    assert_eq!(c.holder("alpha").await, None);
}

#[tokio::test]
async fn test_a_new_owner_stops_the_builder() {
    let mut c = cluster().await;
    let builder = c.funded().await;
    let new_owner = c.funded().await;
    let (group, bond_ref) = c.bonded_group(&builder, "alpha").await;

    let foundation = c.foundation.insecure_clone();
    let ix = dzi::multicastgroup::update_multicast_group(
        &c.program_id,
        &foundation.pubkey(),
        &group,
        "",
        MulticastGroupUpdateArgs {
            owner: Some(new_owner.pubkey()),
            ..Default::default()
        },
    );
    c.run(&foundation, ix).await.unwrap();

    // The builder no longer owns the group, and the new owner is not the bond's builder. Both
    // take the admin path, which refuses them.
    for signer in [&builder, &new_owner] {
        let ix = c.rename_ix(&signer.pubkey(), group, bond_ref, "alpha", "beta");
        c.assert_refused(signer, ix, custom(DoubleZeroError::NotAllowed), None)
            .await;
    }
    assert_eq!(c.code(group).await, "alpha");
}

#[tokio::test]
async fn test_a_builder_cannot_rename_a_suspended_group() {
    let mut c = cluster().await;
    let builder = c.funded().await;
    let (group, bond_ref) = c.bonded_group(&builder, "alpha").await;

    let foundation = c.foundation.insecure_clone();
    let ix = dzi::multicastgroup::suspend_multicast_group(
        &c.program_id,
        &foundation.pubkey(),
        &group,
        doublezero_serviceability::processors::multicastgroup::suspend::MulticastGroupSuspendArgs {},
    );
    c.run(&foundation, ix).await.unwrap();

    let ix = c.rename_ix(&builder.pubkey(), group, bond_ref, "alpha", "beta");
    c.assert_refused(
        &builder,
        ix,
        custom(DoubleZeroError::NotAllowed),
        Some("Multicast group alpha is suspended, so its builder cannot change it".to_string()),
    )
    .await;
    assert_eq!(c.code(group).await, "alpha");
}
