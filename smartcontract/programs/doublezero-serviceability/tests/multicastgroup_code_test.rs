//! Each multicast group claims its code with an Index account, so no two groups share a code in
//! any ASCII case. The admin path of `CreateMulticastGroup`, a code change in
//! `UpdateMulticastGroup` and `DeleteMulticastGroup` claim, move and give back the code. The bond
//! path is covered by `multicastgroup_bonded_create_test`.

use doublezero_serviceability::{
    error::DoubleZeroError,
    instructions::DoubleZeroInstruction,
    pda::{get_index_pda, get_multicastgroup_pda},
    processors::multicastgroup::{
        create::MulticastGroupCreateArgs, delete::MulticastGroupDeleteArgs,
        update::MulticastGroupUpdateArgs,
    },
    seeds::SEED_MULTICAST_GROUP,
    state::accounttype::AccountType,
};
use doublezero_serviceability_instruction as dzi;
use solana_program_test::*;
use solana_sdk::{
    instruction::{Instruction, InstructionError},
    pubkey::Pubkey,
    signature::{Keypair, Signer},
    transaction::{Transaction, TransactionError},
};

mod test_helpers;
use test_helpers::*;

struct Cluster {
    banks_client: BanksClient,
    foundation: Keypair,
    program_id: Pubkey,
    globalstate: Pubkey,
}

async fn cluster() -> Cluster {
    let (banks_client, foundation, program_id, globalstate, _) =
        setup_program_with_globalconfig().await;
    Cluster {
        banks_client,
        foundation,
        program_id,
        globalstate,
    }
}

const ALREADY_TAKEN: TransactionError =
    TransactionError::InstructionError(0, InstructionError::AccountAlreadyInitialized);

fn custom(err: DoubleZeroError) -> TransactionError {
    TransactionError::InstructionError(0, InstructionError::Custom(custom_code(err)))
}

impl Cluster {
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

    /// `run`, with the program logs.
    async fn run_logs(
        &mut self,
        signer: &Keypair,
        ix: Instruction,
    ) -> (Result<(), TransactionError>, Vec<String>) {
        let blockhash = wait_for_new_blockhash(&mut self.banks_client).await;
        let mut tx = Transaction::new_with_payer(&[ix], Some(&signer.pubkey()));
        tx.sign(&[signer], blockhash);
        let outcome = self
            .banks_client
            .process_transaction_with_metadata(tx)
            .await
            .expect("banks client failed");
        (
            outcome.result,
            outcome.metadata.expect("metadata").log_messages,
        )
    }

    /// Rename `group`, holding `stored`, to `code` with the right pair of Index accounts, but with
    /// `stale` as the code the caller read. Assert the stale-code refusal by its log line, because
    /// other checks also give `InvalidArgument`.
    async fn assert_stale_rename_fails(
        &mut self,
        group: Pubkey,
        stored: &str,
        code: &str,
        stale: &str,
    ) {
        let mut ix = self.rename_ix(group, code, stored);
        ix.data = borsh::to_vec(&DoubleZeroInstruction::UpdateMulticastGroup(
            MulticastGroupUpdateArgs {
                code: Some(code.to_string()),
                expected_code: Some(stale.to_string()),
                ..Default::default()
            },
        ))
        .unwrap();
        let foundation = self.foundation.insecure_clone();
        let (result, logs) = self.run_logs(&foundation, ix).await;
        assert_eq!(result, Err(custom(DoubleZeroError::InvalidArgument)));
        // The last program log before "consumed" and "failed".
        assert_eq!(
            logs[logs.len() - 3],
            format!(
                "Program log: Multicast group {group} has the code {stored}, not {stale}. Read the group again"
            ),
            "{logs:#?}"
        );
        assert_eq!(self.code(group).await, stored);
    }

    /// Create a group as a client from before this change, which claims no code.
    async fn create_without_claim(&mut self, code: &str) -> Pubkey {
        let foundation = self.foundation.insecure_clone();
        let (mut ix, group) = self.create_ix(&foundation.pubkey(), code).await;
        ix.accounts.pop();
        self.run(&foundation, ix).await.unwrap();
        group
    }

    /// The `CreateMulticastGroup` a current client sends, and the group it creates.
    async fn create_ix(&mut self, payer: &Pubkey, code: &str) -> (Instruction, Pubkey) {
        let index = get_globalstate(&mut self.banks_client, self.globalstate)
            .await
            .account_index
            + 1;
        let ix = dzi::multicastgroup::create_multicast_group(
            &self.program_id,
            payer,
            index,
            MulticastGroupCreateArgs {
                code: code.to_string(),
                max_bandwidth: 1_000,
                owner: *payer,
                use_onchain_allocation: true,
                bond_ref: Pubkey::default(),
            },
        );
        (ix, get_multicastgroup_pda(&self.program_id, index).0)
    }

    async fn create(&mut self, code: &str) -> Result<Pubkey, TransactionError> {
        let foundation = self.foundation.insecure_clone();
        let (ix, group) = self.create_ix(&foundation.pubkey(), code).await;
        self.run(&foundation, ix).await.map(|()| group)
    }

    fn rename_ix(&self, group: Pubkey, code: &str, read: &str) -> Instruction {
        self.rename_ix_by(&self.foundation.pubkey(), group, code, read)
    }

    fn rename_ix_by(&self, payer: &Pubkey, group: Pubkey, code: &str, read: &str) -> Instruction {
        dzi::multicastgroup::update_multicast_group(
            &self.program_id,
            payer,
            &group,
            read,
            MulticastGroupUpdateArgs {
                code: Some(code.to_string()),
                ..Default::default()
            },
        )
    }

    async fn rename(
        &mut self,
        group: Pubkey,
        code: &str,
        read: &str,
    ) -> Result<(), TransactionError> {
        let foundation = self.foundation.insecure_clone();
        let ix = self.rename_ix(group, code, read);
        self.run(&foundation, ix).await
    }

    fn delete_ix(&self, payer: &Pubkey, group: Pubkey, code: &str) -> Instruction {
        dzi::multicastgroup::delete_multicast_group(
            &self.program_id,
            payer,
            &group,
            &self.foundation.pubkey(),
            code,
            MulticastGroupDeleteArgs::default(),
        )
    }

    /// The group that claims `code`, or `None` when no group claims it.
    async fn holder(&mut self, code: &str) -> Option<Pubkey> {
        let (key, _) = get_index_pda(&self.program_id, SEED_MULTICAST_GROUP, code);
        let index = get_account_data(&mut self.banks_client, key)
            .await?
            .get_index()
            .ok()?;
        assert_eq!(index.entity_account_type, AccountType::MulticastGroup);
        assert_eq!(index.key, code.to_ascii_lowercase());
        Some(index.pk)
    }

    async fn code(&mut self, group: Pubkey) -> String {
        get_account_data(&mut self.banks_client, group)
            .await
            .expect("the group should exist")
            .get_multicastgroup()
            .unwrap()
            .code
    }

    async fn stranger(&mut self) -> Keypair {
        let stranger = Keypair::new();
        transfer(
            &mut self.banks_client,
            &self.foundation,
            &stranger.pubkey(),
            1_000_000_000,
        )
        .await;
        stranger
    }
}

#[tokio::test]
async fn test_an_admin_create_claims_the_code_in_any_case() {
    let mut c = cluster().await;
    let alpha = c.create("Alpha").await.unwrap();
    assert_eq!(c.holder("alpha").await, Some(alpha));

    for code in ["Alpha", "ALPHA", "alpha"] {
        assert_eq!(c.create(code).await, Err(ALREADY_TAKEN), "{code}");
    }
}

#[tokio::test]
async fn test_an_older_client_creates_without_a_claim() {
    let mut c = cluster().await;
    let foundation = c.foundation.insecure_clone();
    let (mut ix, group) = c.create_ix(&foundation.pubkey(), "alpha").await;
    // A client from before this change ends at the Permission account.
    ix.accounts.pop();
    c.run(&foundation, ix).await.unwrap();
    assert_eq!(c.code(group).await, "alpha");
    assert_eq!(c.holder("alpha").await, None);

    // A change of case with the Index account claims the code for the group.
    c.rename(group, "ALPHA", "alpha").await.unwrap();
    assert_eq!(c.holder("alpha").await, Some(group));
    assert_eq!(c.create("alpha").await, Err(ALREADY_TAKEN));
}

#[tokio::test]
async fn test_a_rename_moves_the_claim() {
    let mut c = cluster().await;
    let group = c.create("alpha").await.unwrap();
    c.rename(group, "gamma", "alpha").await.unwrap();
    assert_eq!(c.code(group).await, "gamma");
    assert_eq!(c.holder("gamma").await, Some(group));
    assert_eq!(c.holder("alpha").await, None);

    // The old code is free, and the new one is taken.
    let other = c.create("alpha").await.unwrap();
    assert_eq!(c.holder("alpha").await, Some(other));
    assert_eq!(c.create("Gamma").await, Err(ALREADY_TAKEN));
}

#[tokio::test]
async fn test_a_rename_to_a_held_code_fails() {
    let mut c = cluster().await;
    let alpha = c.create("alpha").await.unwrap();
    let beta = c.create("beta").await.unwrap();
    assert_eq!(c.rename(beta, "ALPHA", "beta").await, Err(ALREADY_TAKEN));
    assert_eq!(c.code(beta).await, "beta");
    assert_eq!(c.holder("alpha").await, Some(alpha));
    assert_eq!(c.holder("beta").await, Some(beta));
}

#[tokio::test]
async fn test_a_rename_with_a_stale_code_fails() {
    let mut c = cluster().await;
    let group = c.create("alpha").await.unwrap();
    c.rename(group, "gamma", "alpha").await.unwrap();
    // A caller that read `alpha` before the rename sends it back to `alpha`.
    c.assert_stale_rename_fails(group, "gamma", "alpha", "alpha")
        .await;
    assert_eq!(c.holder("gamma").await, Some(group));
    assert_eq!(c.holder("alpha").await, None);
}

#[tokio::test]
async fn test_a_rename_takes_both_index_accounts_or_neither() {
    let mut c = cluster().await;
    let group = c.create("alpha").await.unwrap();
    let foundation = c.foundation.insecure_clone();
    for drop in [1, 2] {
        let mut ix = c.rename_ix(group, "gamma", "alpha");
        ix.accounts.remove(ix.accounts.len() - drop);
        assert_eq!(
            c.run(&foundation, ix).await,
            Err(custom(DoubleZeroError::InvalidArgument))
        );
    }
    // Neither, as an older client sends: the group changes its code and keeps its claim.
    let mut ix = c.rename_ix(group, "gamma", "alpha");
    ix.accounts.truncate(ix.accounts.len() - 2);
    c.run(&foundation, ix).await.unwrap();
    assert_eq!(c.code(group).await, "gamma");
    assert_eq!(c.holder("alpha").await, Some(group));
}

#[tokio::test]
async fn test_a_delete_gives_the_code_back() {
    let mut c = cluster().await;
    let group = c.create("alpha").await.unwrap();
    let foundation = c.foundation.insecure_clone();
    let ix = c.delete_ix(&foundation.pubkey(), group, "alpha");
    c.run(&foundation, ix).await.unwrap();
    assert_eq!(c.holder("alpha").await, None);

    let other = c.create("ALPHA").await.unwrap();
    assert_eq!(c.holder("alpha").await, Some(other));
}

#[tokio::test]
async fn test_a_stranger_gets_not_allowed_before_any_claim_check() {
    let mut c = cluster().await;
    let group = c.create("alpha").await.unwrap();
    let stranger = c.stranger().await;
    let not_allowed = Err(custom(DoubleZeroError::NotAllowed));

    let (ix, _) = c.create_ix(&stranger.pubkey(), "alpha").await;
    assert_eq!(c.run(&stranger, ix).await, not_allowed);

    // A taken code, so a claim check would answer AccountAlreadyInitialized.
    c.create("beta").await.unwrap();
    let ix = c.rename_ix_by(&stranger.pubkey(), group, "beta", "alpha");
    assert_eq!(c.run(&stranger, ix).await, not_allowed);

    let ix = c.delete_ix(&stranger.pubkey(), group, "alpha");
    assert_eq!(c.run(&stranger, ix).await, not_allowed);
    assert_eq!(c.holder("alpha").await, Some(group));
}

#[tokio::test]
async fn test_a_code_longer_than_32_bytes_is_refused() {
    let mut c = cluster().await;
    let long = "a".repeat(33);
    let too_long = custom(DoubleZeroError::CodeTooLong);
    assert_eq!(c.create(&long).await, Err(too_long.clone()));

    // 32 bytes is the most a code holds, and the group claims it.
    let max = "B".repeat(32);
    let group = c.create(&max).await.unwrap();
    assert_eq!(c.holder(&max).await, Some(group));

    assert_eq!(c.rename(group, &long, &max).await, Err(too_long));
    assert_eq!(c.code(group).await, max);
    assert_eq!(c.holder(&max).await, Some(group));
}

#[tokio::test]
async fn test_a_code_with_a_non_ascii_character_is_refused() {
    let mut c = cluster().await;
    let invalid = custom(DoubleZeroError::InvalidAccountCode);

    // A Cyrillic `а` (U+0430) looks like a Latin `a`, but the code claim would treat it as a
    // different code. Only ASCII codes are accepted.
    let alpha = c.create("alpha").await.unwrap();
    for look_alike in ["\u{0430}lpha", "alph\u{0430}", "caf\u{00e9}"] {
        assert_eq!(
            c.create(look_alike).await,
            Err(invalid.clone()),
            "{look_alike}"
        );
    }

    // A rename into a look-alike is refused too, and the group keeps its code and claim.
    assert_eq!(c.rename(alpha, "\u{0430}lpha", "alpha").await, Err(invalid));
    assert_eq!(c.code(alpha).await, "alpha");
    assert_eq!(c.holder("alpha").await, Some(alpha));
}

#[tokio::test]
async fn test_an_update_to_the_same_code_claims_it() {
    let mut c = cluster().await;
    let foundation = c.foundation.insecure_clone();
    let (mut ix, group) = c.create_ix(&foundation.pubkey(), "alpha").await;
    ix.accounts.pop();
    c.run(&foundation, ix).await.unwrap();
    assert_eq!(c.holder("alpha").await, None);

    // `migrate group-code` sends this update to claim the code of an existing group.
    c.rename(group, "alpha", "alpha").await.unwrap();
    assert_eq!(c.holder("alpha").await, Some(group));
    // A second time is a no-op.
    c.rename(group, "alpha", "alpha").await.unwrap();
    assert_eq!(c.holder("alpha").await, Some(group));
    // A stale read of the code fails, so the claim cannot follow an old code.
    c.assert_stale_rename_fails(group, "alpha", "beta", "beta")
        .await;
    assert_eq!(c.holder("alpha").await, Some(group));
}

#[tokio::test]
async fn test_a_delete_with_a_stale_code_fails() {
    let mut c = cluster().await;
    let group = c.create("alpha").await.unwrap();
    c.rename(group, "gamma", "alpha").await.unwrap();
    let foundation = c.foundation.insecure_clone();

    // A caller that read `alpha` before the rename sends the Index account of `alpha`.
    let ix = c.delete_ix(&foundation.pubkey(), group, "alpha");
    let (result, logs) = c.run_logs(&foundation, ix).await;
    assert_eq!(result, Err(custom(DoubleZeroError::InvalidArgument)));
    let (alpha_index, _) = get_index_pda(&c.program_id, SEED_MULTICAST_GROUP, "alpha");
    assert_eq!(
        logs[logs.len() - 3],
        format!(
            "Program log: Account {alpha_index} is not the Index account of the code gamma. Read the group again"
        ),
        "{logs:#?}"
    );
    assert_eq!(c.code(group).await, "gamma");
    assert_eq!(c.holder("gamma").await, Some(group));

    let ix = c.delete_ix(&foundation.pubkey(), group, "gamma");
    c.run(&foundation, ix).await.unwrap();
    assert_eq!(c.holder("gamma").await, None);
}

/// Two groups share `mg01-lon` from before this change, and only one holds the claim. A delete
/// or a rename of the other group leaves the claim alone.
#[tokio::test]
async fn test_a_shared_code_keeps_the_claim_of_its_holder() {
    let mut c = cluster().await;
    let foundation = c.foundation.insecure_clone();
    let holder = c.create_without_claim("mg01-lon").await;
    let renamed = c.create_without_claim("mg01-lon").await;
    let deleted = c.create_without_claim("mg01-lon").await;
    c.rename(holder, "mg01-lon", "mg01-lon").await.unwrap();
    assert_eq!(c.holder("mg01-lon").await, Some(holder));

    c.rename(renamed, "mg02-lon", "mg01-lon").await.unwrap();
    assert_eq!(c.holder("mg01-lon").await, Some(holder));
    assert_eq!(c.holder("mg02-lon").await, Some(renamed));

    let ix = c.delete_ix(&foundation.pubkey(), deleted, "mg01-lon");
    c.run(&foundation, ix).await.unwrap();
    assert_eq!(c.holder("mg01-lon").await, Some(holder));
}

#[tokio::test]
async fn test_a_case_only_rename_keeps_the_claim() {
    let mut c = cluster().await;
    let group = c.create("MG01-LON").await.unwrap();
    assert_eq!(c.holder("mg01-lon").await, Some(group));
    c.rename(group, "mg01-lon", "MG01-LON").await.unwrap();
    assert_eq!(c.code(group).await, "mg01-lon");
    assert_eq!(c.holder("mg01-lon").await, Some(group));
}
