// Tests that the worker creates its record when someone sent lamports to the
// record address first. Anyone can compute the address, so an attacker can
// fund it before the worker runs.

use doublezero_contributor_rewards::calculator::recorder::{
    RecordAccountState, check_record_account, create_record_instructions,
};
use doublezero_record::{
    ID as RECORD_PROGRAM_ID, processor::process_instruction, state::RecordData,
};
use doublezero_sdk::record::{
    instruction::write_record_chunks, pubkey::create_record_key, state::read_record_data,
};
use solana_program_test::{BanksClient, ProgramTest, processor};
use solana_sdk::{
    account::Account,
    hash::Hash,
    instruction::Instruction,
    pubkey::Pubkey,
    rent::Rent,
    signature::{Keypair, Signer},
    transaction::Transaction,
};

const SEEDS: &[&[u8]] = &[
    b"dz_contributor_rewards",
    &42_u64.to_le_bytes(),
    b"shapley_output",
];

async fn send(
    banks: &mut BanksClient,
    payer: &Keypair,
    blockhash: Hash,
    instructions: &[Instruction],
) {
    let transaction = Transaction::new_signed_with_payer(
        instructions,
        Some(&payer.pubkey()),
        &[payer],
        blockhash,
    );
    banks.process_transaction(transaction).await.unwrap();
}

// This helper does the same steps as `try_create_record` and
// `try_write_record_confirmed` on a `BanksClient`, because those functions
// need an `RpcClient`. Thus the tests do not cover the code in those functions
// that calls `check_record_account` and returns early for a created record.
async fn create_and_write(
    banks: &mut BanksClient,
    payer: &Keypair,
    blockhash: Hash,
    data: &[u8],
) -> Pubkey {
    let record_key = create_record_key(&payer.pubkey(), SEEDS);
    let total_space = size_of::<RecordData>() + data.len();
    let account = banks.get_account(record_key).await.unwrap();
    let current_lamports =
        match check_record_account(&record_key, account.as_ref(), total_space).unwrap() {
            RecordAccountState::Created => panic!("record must not exist yet"),
            RecordAccountState::Uncreated { lamports } => lamports,
        };

    let rent = Rent::default().minimum_balance(total_space);
    let instructions =
        create_record_instructions(&payer.pubkey(), SEEDS, data.len(), rent, current_lamports);
    send(banks, payer, blockhash, &instructions).await;

    for chunk in write_record_chunks(&payer.pubkey(), SEEDS, data) {
        send(banks, payer, blockhash, &[chunk.instruction]).await;
    }
    record_key
}

async fn assert_record(banks: &mut BanksClient, payer: &Keypair, record_key: Pubkey, data: &[u8]) {
    let account = banks.get_account(record_key).await.unwrap().unwrap();
    let total_space = size_of::<RecordData>() + data.len();
    assert_eq!(account.owner, RECORD_PROGRAM_ID);
    assert!(account.lamports >= Rent::default().minimum_balance(total_space));
    assert_eq!(
        check_record_account(&record_key, Some(&account), total_space).unwrap(),
        RecordAccountState::Created
    );
    let (header, body) = read_record_data(&account.data).unwrap();
    assert_eq!(header.authority, payer.pubkey());
    assert_eq!(body, data);
}

fn program_test() -> ProgramTest {
    ProgramTest::new(
        "doublezero_record",
        RECORD_PROGRAM_ID,
        processor!(process_instruction),
    )
}

#[tokio::test]
async fn test_creates_record_at_an_empty_address() {
    let (mut banks, payer, blockhash) = program_test().start().await;
    let data = vec![7; 2_500];

    let record_key = create_and_write(&mut banks, &payer, blockhash, &data).await;
    assert_record(&mut banks, &payer, record_key, &data).await;
}

#[tokio::test]
async fn test_creates_record_at_a_prefunded_address() {
    let (mut banks, payer, blockhash) = program_test().start().await;
    let data = vec![7; 2_500];
    let record_key = create_record_key(&payer.pubkey(), SEEDS);

    // The attacker sends lamports to the record address before the worker runs.
    let attacker = Keypair::new();
    send(
        &mut banks,
        &payer,
        blockhash,
        &[solana_system_interface::instruction::transfer(
            &payer.pubkey(),
            &attacker.pubkey(),
            10_000_000,
        )],
    )
    .await;
    send(
        &mut banks,
        &attacker,
        blockhash,
        &[solana_system_interface::instruction::transfer(
            &attacker.pubkey(),
            &record_key,
            1_000_000,
        )],
    )
    .await;

    let record_key = create_and_write(&mut banks, &payer, blockhash, &data).await;
    assert_record(&mut banks, &payer, record_key, &data).await;

    // The payer adds only the lamports that the record needs for rent.
    let rent = Rent::default().minimum_balance(size_of::<RecordData>() + data.len());
    let account = banks.get_account(record_key).await.unwrap().unwrap();
    assert_eq!(account.lamports, rent);
}

#[tokio::test]
async fn test_creates_record_at_an_address_funded_above_rent() {
    let (mut banks, payer, blockhash) = program_test().start().await;
    let data = vec![7; 100];
    let record_key = create_record_key(&payer.pubkey(), SEEDS);
    let rent = Rent::default().minimum_balance(size_of::<RecordData>() + data.len());

    send(
        &mut banks,
        &payer,
        blockhash,
        &[solana_system_interface::instruction::transfer(
            &payer.pubkey(),
            &record_key,
            rent + 1,
        )],
    )
    .await;

    let record_key = create_and_write(&mut banks, &payer, blockhash, &data).await;
    assert_record(&mut banks, &payer, record_key, &data).await;

    // The address already holds the rent, so the payer sends no lamports.
    let account = banks.get_account(record_key).await.unwrap().unwrap();
    assert_eq!(account.lamports, rent + 1);
}

#[test]
fn test_rejects_an_account_that_is_not_a_record() {
    let record_key = Pubkey::new_unique();
    let total_space = 100;
    let lamports = 1_000_000;
    let account = |owner, len| Account {
        lamports,
        data: vec![0; len],
        owner,
        executable: false,
        rent_epoch: 0,
    };

    assert_eq!(
        check_record_account(&record_key, None, total_space).unwrap(),
        RecordAccountState::Uncreated { lamports: 0 }
    );
    assert_eq!(
        check_record_account(
            &record_key,
            Some(&account(solana_system_interface::program::ID, 0)),
            total_space
        )
        .unwrap(),
        RecordAccountState::Uncreated { lamports }
    );
    assert_eq!(
        check_record_account(
            &record_key,
            Some(&account(RECORD_PROGRAM_ID, total_space)),
            total_space
        )
        .unwrap(),
        RecordAccountState::Created
    );

    let wrong_size = check_record_account(
        &record_key,
        Some(&account(RECORD_PROGRAM_ID, total_space - 1)),
        total_space,
    );
    assert!(
        wrong_size
            .unwrap_err()
            .to_string()
            .contains(&format!("{} bytes", total_space - 1))
    );

    let system_with_data = check_record_account(
        &record_key,
        Some(&account(solana_system_interface::program::ID, 8)),
        100,
    );
    assert!(
        system_with_data
            .unwrap_err()
            .to_string()
            .contains("not a record")
    );

    let other_owner = check_record_account(
        &record_key,
        Some(&account(Pubkey::new_unique(), 0)),
        total_space,
    );
    assert!(
        other_owner
            .unwrap_err()
            .to_string()
            .contains("not a record")
    );
}
