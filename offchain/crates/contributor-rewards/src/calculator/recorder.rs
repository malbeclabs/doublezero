use std::{num::NonZeroU32, time::Duration};

use anyhow::{Result, bail};
use backon::{ExponentialBuilder, Retryable};
use doublezero_record::{
    ID as RECORD_PROGRAM_ID, instruction as record_instruction, state::RecordData,
};
use doublezero_sdk::record::instruction::InitializeRecordInstructions;
use governor::{Quota, RateLimiter};
use solana_client::{
    client_error::ClientError as SolanaClientError, nonblocking::rpc_client::RpcClient,
    rpc_config::RpcSendTransactionConfig,
};
use solana_commitment_config::{CommitmentConfig, CommitmentLevel};
use solana_sdk::{
    account::Account,
    instruction::Instruction,
    message::{VersionedMessage, v0::Message},
    pubkey::Pubkey,
    signature::Keypair,
    signer::Signer,
    transaction::VersionedTransaction,
};
use solana_system_interface::instruction as system_instruction;
use tracing::{info, warn};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordAccountState {
    // An earlier run created the record, so the worker only writes to it.
    Created,
    // Anyone can send lamports to the address before the record exists. That
    // leaves a system account with no data and these lamports.
    Uncreated { lamports: u64 },
}

/// Find what the record address holds, so the worker creates the record only
/// when it is absent and never writes to an account that is not a record.
pub fn check_record_account(
    record_key: &Pubkey,
    account: Option<&Account>,
    total_space: usize,
) -> Result<RecordAccountState> {
    let Some(account) = account else {
        return Ok(RecordAccountState::Uncreated { lamports: 0 });
    };

    if account.owner == RECORD_PROGRAM_ID {
        if account.data.len() != total_space {
            bail!(
                "Record {record_key} has {} bytes, but the record needs {total_space} bytes",
                account.data.len()
            );
        }
        return Ok(RecordAccountState::Created);
    }

    // Anyone can send lamports to the address. Only the base key can allocate
    // or assign it, so a system account with data did not come from a
    // transfer.
    if account.owner == solana_system_interface::program::ID && account.data.is_empty() {
        return Ok(RecordAccountState::Uncreated {
            lamports: account.lamports,
        });
    }

    bail!(
        "Record {record_key} is owned by {} with {} bytes, so it is not a record",
        account.owner,
        account.data.len()
    )
}

/// Make the instructions that create and initialize the record at `seeds`.
/// They also work when the address already holds `current_lamports`, because
/// allocate-with-seed and assign-with-seed take over a funded system account
/// where create-with-seed fails. The transfer adds only the lamports that the
/// account needs to be rent exempt.
pub fn create_record_instructions(
    payer_key: &Pubkey,
    seeds: &[&[u8]],
    space: usize,
    rent_exemption_lamports: u64,
    current_lamports: u64,
) -> Vec<Instruction> {
    let InitializeRecordInstructions {
        allocate,
        assign,
        initialize,
        total_space: _,
    } = InitializeRecordInstructions::new(payer_key, seeds, space);
    let record_key = initialize.accounts[0].pubkey;

    let mut instructions = vec![allocate, assign];
    let lamports_needed = rent_exemption_lamports.saturating_sub(current_lamports);
    if lamports_needed > 0 {
        instructions.push(system_instruction::transfer(
            payer_key,
            &record_key,
            lamports_needed,
        ));
    }
    instructions.push(initialize);
    instructions
}

pub async fn try_create_record(
    rpc_client: &RpcClient,
    payer_signer: &Keypair,
    seeds: &[&[u8]],
    space: usize,
) -> Result<Pubkey> {
    // We need to incorporate the header of the record account.
    let total_space = space + size_of::<RecordData>();

    let payer_key = payer_signer.pubkey();

    let record_key = doublezero_sdk::record::pubkey::create_record_key(&payer_key, seeds);

    let maybe_account = (|| async {
        rpc_client
            .get_account_with_commitment(&record_key, CommitmentConfig::confirmed())
            .await
    })
    .retry(&ExponentialBuilder::default().with_jitter())
    .notify(|err: &SolanaClientError, dur: Duration| {
        info!("retrying error: {:?} with sleeping {:?}", err, dur)
    })
    .await?;

    let current_lamports =
        match check_record_account(&record_key, maybe_account.value.as_ref(), total_space)? {
            RecordAccountState::Created => {
                info!("Found existing record_key: {record_key}");
                return Ok(record_key);
            }
            RecordAccountState::Uncreated { lamports } => lamports,
        };
    if current_lamports > 0 {
        // Lamports at an uncreated record address most likely come from an
        // attack, so the log uses the warn level.
        warn!("Record address {record_key} already holds {current_lamports} lamports");
    }

    let rent_exemption_lamports = (|| async {
        rpc_client
            .get_minimum_balance_for_rent_exemption(total_space)
            .await
    })
    .retry(&ExponentialBuilder::default().with_jitter())
    .notify(|err: &SolanaClientError, dur: Duration| {
        info!("retrying error: {:?} with sleeping {:?}", err, dur)
    })
    .await?;

    let instructions = create_record_instructions(
        &payer_key,
        seeds,
        space,
        rent_exemption_lamports,
        current_lamports,
    );
    let transaction = new_transaction(rpc_client, &instructions, &[payer_signer]).await?;

    // We want to confirm this transaction because we want to ensure that the
    // account is created before we write to it.
    let tx_sig = rpc_client
        .send_and_confirm_transaction(&transaction)
        .await?;
    info!("Create record tx: {tx_sig}");
    info!("Record Key: {record_key}");
    Ok(record_key)
}

pub async fn write_record_chunks(
    rpc_client: &RpcClient,
    payer_signer: &Keypair,
    record_key: &Pubkey,
    data: &[u8],
    rps_limit: u32,
) -> Result<()> {
    // One byte more and the transaction is too large.
    // CHUNK_SIZE is set to 1,013 bytes to stay well within Solana's transaction size limits.
    // This ensures each chunk + transaction overhead remains under the maximum transaction size,
    // avoiding rejection due to tx size boundaries.
    const CHUNK_SIZE: usize = 1_013;

    let payer_key = payer_signer.pubkey();

    let num_chunks = data.len() / CHUNK_SIZE + 1;

    // Create rate limiter from settings
    let rate_limiter = RateLimiter::direct(Quota::per_second(
        NonZeroU32::new(rps_limit).expect("RPS limit must be > 0"),
    ));
    for (i, chunk) in data.chunks(CHUNK_SIZE).enumerate() {
        // Apply rate limiting before sending each chunk
        rate_limiter.until_ready().await;

        let chunk_len = chunk.len();
        let offset = i * CHUNK_SIZE;

        let write_ix = record_instruction::write(record_key, &payer_key, offset as u64, chunk);
        let transaction = new_transaction(rpc_client, &[write_ix], &[payer_signer]).await?;

        let tx_sig = rpc_client
            .send_transaction_with_config(
                &transaction,
                RpcSendTransactionConfig {
                    // TODO: We should be able to get away with skipping
                    // preflight all together. We do not need to simulate each
                    // write instruction.
                    skip_preflight: false,
                    preflight_commitment: Some(CommitmentLevel::Processed),
                    ..Default::default()
                },
            )
            .await?;

        info!(
            "Write record chunk {}/{} to {}; tx: {tx_sig}",
            i + 1,
            num_chunks,
            offset + chunk_len
        );
    }

    Ok(())
}

/// Convenience method to create a versioned transaction with instructions and
/// signers. This method assumes the first signer is the transaction payer.
pub async fn new_transaction(
    rpc_client: &RpcClient,
    instructions: &[Instruction],
    signers: &[&Keypair],
) -> Result<VersionedTransaction> {
    // NOTE: Fetching the latest blockhash can fail, so there should be a retry
    // mechanism here.
    //
    // But another solution would be to have a separate thread that periodically
    // fetches the latest blockhash and caches it. Blockhashes are good for up
    // to 100 (or more?) slots.
    let recent_blockhash = (|| async { rpc_client.get_latest_blockhash().await })
        .retry(&ExponentialBuilder::default().with_jitter())
        .notify(|err: &SolanaClientError, dur: Duration| {
            info!("retrying error: {:?} with sleeping {:?}", err, dur)
        })
        .await?;

    let message = Message::try_compile(&signers[0].pubkey(), instructions, &[], recent_blockhash)?;

    VersionedTransaction::try_new(VersionedMessage::V0(message), signers).map_err(Into::into)
}

/// Write `data` to the record at `seeds`, creating it if needed, and wait for
/// every write to reach the client's commitment, so a read that follows sees
/// it. An existing record must already be `data.len()` bytes long.
pub async fn try_write_record_confirmed(
    rpc_client: &RpcClient,
    payer_signer: &Keypair,
    seeds: &[&[u8]],
    data: &[u8],
) -> Result<Pubkey> {
    let payer_key = payer_signer.pubkey();
    let record_key = doublezero_sdk::record::pubkey::create_record_key(&payer_key, seeds);
    let total_space = data.len() + size_of::<RecordData>();

    let account = rpc_client
        .get_account_with_commitment(&record_key, rpc_client.commitment())
        .await?
        .value;
    if let RecordAccountState::Uncreated { lamports } =
        check_record_account(&record_key, account.as_ref(), total_space)?
    {
        if lamports > 0 {
            warn!("Record address {record_key} already holds {lamports} lamports");
        }
        let rent_exemption_lamports = rpc_client
            .get_minimum_balance_for_rent_exemption(total_space)
            .await?;
        let instructions = create_record_instructions(
            &payer_key,
            seeds,
            data.len(),
            rent_exemption_lamports,
            lamports,
        );
        let transaction = new_transaction(rpc_client, &instructions, &[payer_signer]).await?;
        rpc_client
            .send_and_confirm_transaction(&transaction)
            .await?;
    }

    for chunk in doublezero_sdk::record::instruction::write_record_chunks(&payer_key, seeds, data) {
        let transaction =
            new_transaction(rpc_client, &[chunk.instruction], &[payer_signer]).await?;
        rpc_client
            .send_and_confirm_transaction(&transaction)
            .await?;
    }

    Ok(record_key)
}

pub async fn write_serialized_to_ledger(
    rpc_client: &RpcClient,
    payer_signer: &Keypair,
    seeds: &[&[u8]],
    serialized: &[u8],
    data_type: &str,
    rps_limit: u32,
) -> Result<Pubkey> {
    info!(
        "Writing {} to ledger ({} bytes)",
        data_type,
        serialized.len()
    );

    // Create the record account
    let record_key = try_create_record(rpc_client, payer_signer, seeds, serialized.len()).await?;

    // Write the data in chunks
    write_record_chunks(rpc_client, payer_signer, &record_key, serialized, rps_limit).await?;

    info!("Successfully wrote {} to {}", data_type, record_key);
    Ok(record_key)
}
