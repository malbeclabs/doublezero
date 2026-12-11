use borsh::to_vec;
use doublezero_serviceability::{
    entrypoint::process_instruction,
    error::DoubleZeroError,
    instructions::*,
    pda::{
        get_contributor_pda, get_exchange_pda, get_globalconfig_pda, get_globalstate_pda,
        get_location_pda, get_multicastgroup_pda, get_program_config_pda,
        get_resource_extension_pda, get_topology_pda, get_user_old_pda,
    },
    processors::{
        contributor::create::ContributorCreateArgs, exchange::create::ExchangeCreateArgs,
        globalconfig::set::SetGlobalConfigArgs, location::create::LocationCreateArgs,
        multicastgroup::create::MulticastGroupCreateArgs, topology::create::TopologyCreateArgs,
    },
    resource::ResourceType,
    state::{
        accountdata::AccountData, accounttype::AccountType, device::Device,
        globalstate::GlobalState, resource_extension::ResourceExtensionOwned,
        topology::TopologyConstraint, user::User,
    },
};
use solana_program_test::*;
use solana_sdk::{
    account::AccountSharedData,
    instruction::{AccountMeta, Instruction, InstructionError},
    program_error::ProgramError,
    pubkey::Pubkey,
    signature::{Keypair, Signer},
    transaction::{Transaction, TransactionError},
};

use std::any::type_name;

#[ctor::ctor(unsafe)]
fn init_logger() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let mut builder = env_logger::builder();

        // If PROGRAM_LOG is set, show the Solana program logs.
        if std::env::var_os("PROGRAM_LOG").is_some() {
            builder.filter_level(log::LevelFilter::Error);
            builder.filter(
                Some("solana_runtime::message_processor::stable_log"),
                log::LevelFilter::Debug,
            );
        }

        let _ = builder.try_init();
    });
}

// Use a fixed byte array to create a constant Keypair for testing
// This is safe for tests only; never use hardcoded keys in production!
#[allow(dead_code)]
pub const TEST_PAYER_BYTES: [u8; 64] = [
    169, 191, 120, 114, 135, 172, 221, 186, 245, 154, 139, 162, 103, 229, 16, 1, 170, 160, 159, 47,
    224, 60, 179, 71, 245, 255, 116, 238, 144, 208, 19, 89, 13, 59, 115, 1, 186, 171, 180, 37, 165,
    122, 75, 128, 161, 44, 98, 93, 190, 124, 25, 3, 175, 219, 173, 30, 195, 19, 111, 203, 78, 54,
    241, 90,
];

#[allow(dead_code)]
pub fn test_payer() -> Keypair {
    Keypair::try_from(&TEST_PAYER_BYTES[..]).unwrap()
}

#[allow(dead_code)]
pub async fn init_test() -> (BanksClient, Pubkey, Keypair, solana_program::hash::Hash) {
    let program_id = Pubkey::new_unique();

    let mut program_test = ProgramTest::new(
        "doublezero_serviceability",
        program_id,
        processor!(process_instruction),
    );
    // Tests that create groups run SetGlobalConfig, which creates several accounts and can pass
    // the default limit.
    program_test.set_compute_max_units(1_400_000);
    let (mut banks_client, payer, recent_blockhash) = program_test.start().await;

    transfer(
        &mut banks_client,
        &payer,
        &test_payer().pubkey(),
        100_000_000,
    )
    .await;

    (banks_client, program_id, payer, recent_blockhash)
}

/// Create `count` activated multicast groups with `CreateMulticastGroup`, owned by `payer`. The
/// global state and the config must exist, because each group takes its address from the
/// config's multicast block.
#[allow(dead_code)]
pub async fn create_multicast_groups(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    payer: &Keypair,
    count: usize,
) -> Vec<Pubkey> {
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let (multicast_group_block, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock);
    let mut groups = Vec::with_capacity(count);
    for i in 0..count {
        let globalstate = get_account_data(banks_client, globalstate_pubkey)
            .await
            .unwrap()
            .get_global_state()
            .unwrap();
        let (group, _) = get_multicastgroup_pda(&program_id, globalstate.account_index + 1);
        let recent_blockhash = wait_for_new_blockhash(banks_client).await;
        execute_transaction(
            banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
                code: format!("group-{i}"),
                max_bandwidth: 1_000_000_000,
                owner: payer.pubkey(),
                use_onchain_allocation: true,
                bond_ref: Pubkey::default(),
            }),
            vec![
                AccountMeta::new(group, false),
                AccountMeta::new(globalstate_pubkey, false),
                AccountMeta::new(multicast_group_block, false),
            ],
            payer,
        )
        .await;
        groups.push(group);
    }
    groups
}

#[allow(dead_code)]
pub fn group_metas(groups: &[Pubkey]) -> Vec<AccountMeta> {
    groups
        .iter()
        .map(|group| AccountMeta::new(*group, false))
        .collect()
}

/// The Index account of the name the feed at `feed` holds now, for `DeleteFeed`.
#[allow(dead_code)]
pub async fn current_feed_name_meta(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    feed: Pubkey,
) -> AccountMeta {
    let name = get_account_data(banks_client, feed)
        .await
        .expect("Unable to get Feed")
        .get_feed()
        .unwrap()
        .name;
    feed_name_meta(&program_id, &name)
}

/// The writable Index account that claims the feed name `name`. `CreateFeed`, `DeleteFeed` and a
/// renaming `UpdateFeed` take it after the groups. The program finds it by address.
#[allow(dead_code)]
pub fn feed_name_meta(program_id: &Pubkey, name: &str) -> AccountMeta {
    AccountMeta::new(
        doublezero_serviceability::pda::get_feed_name_index_pda(program_id, name).0,
        false,
    )
}

/// Same as `init_test`, but on a caller-chosen `program_id` and with `accounts` already present
/// and owned by the program. The caller picks the id because seeded accounts are usually PDAs,
/// which cannot be derived until it is known.
///
/// Some accounts are written by an offchain service rather than by an instruction — `BondMirror`
/// is written by the cross-chain relayer. Seeding one directly is how a test exercises the read
/// path before the writer exists.
#[allow(dead_code)]
pub async fn init_test_with_accounts(
    program_id: Pubkey,
    accounts: &[(Pubkey, Vec<u8>)],
) -> (BanksClient, Keypair, solana_program::hash::Hash) {
    let owned = accounts
        .iter()
        .map(|(pubkey, data)| (*pubkey, data.clone(), program_id))
        .collect::<Vec<_>>();
    init_test_with_owned_accounts(program_id, &owned).await
}

/// Like `init_test_with_accounts`, with each account's owner named, so a test can seed an account
/// another program owns.
#[allow(dead_code)]
pub async fn init_test_with_owned_accounts(
    program_id: Pubkey,
    accounts: &[(Pubkey, Vec<u8>, Pubkey)],
) -> (BanksClient, Keypair, solana_program::hash::Hash) {
    let mut program_test = ProgramTest::new(
        "doublezero_serviceability",
        program_id,
        processor!(process_instruction),
    );
    // Tests that create groups run SetGlobalConfig, which creates several accounts and can pass
    // the default limit.
    program_test.set_compute_max_units(1_400_000);
    for (pubkey, data, owner) in accounts {
        program_test.add_account(
            *pubkey,
            solana_sdk::account::Account {
                lamports: solana_sdk::rent::Rent::default().minimum_balance(data.len()),
                data: data.clone(),
                owner: *owner,
                executable: false,
                rent_epoch: 0,
            },
        );
    }
    let (mut banks_client, payer, recent_blockhash) = program_test.start().await;

    transfer(
        &mut banks_client,
        &payer,
        &test_payer().pubkey(),
        100_000_000,
    )
    .await;

    (banks_client, payer, recent_blockhash)
}

#[allow(dead_code)]
pub async fn get_globalstate(
    banks_client: &mut BanksClient,
    globalstate_pubkey: Pubkey,
) -> GlobalState {
    match banks_client.get_account(globalstate_pubkey).await {
        Ok(account) => match account {
            Some(account_data) => {
                let globalstate = GlobalState::try_from(&account_data.data[..]).unwrap();
                assert_eq!(globalstate.account_type, AccountType::GlobalState);

                println!("⬅️  Read {globalstate:?}");

                globalstate
            }
            None => panic!("GlobalState account not found"),
        },
        Err(err) => panic!("GlobalState account not found: {err:?}"),
    }
}

#[allow(dead_code)]
pub fn get_type_name<T>() -> String {
    let full_type_name = type_name::<T>();
    if let Some(last_name) = full_type_name.rsplit("::").next() {
        return last_name.to_string();
    }

    "".to_string()
}

#[allow(dead_code)]
pub async fn get_account_data(
    banks_client: &mut BanksClient,
    pubkey: Pubkey,
) -> Option<AccountData> {
    print!("Read: ");

    match banks_client.get_account(pubkey).await {
        Ok(account) => match account {
            Some(account_data) => match AccountData::try_from(&account_data.data[..]) {
                Ok(object) => {
                    println!("{object:?}");
                    Some(object)
                }
                Err(err) => {
                    println!("{account_data:?}");
                    println!("Failed to deserialize account data: {err:?}");
                    None
                }
            },
            None => None,
        },
        Err(err) => panic!("account not found: {err:?}"),
    }
}

#[allow(dead_code)]
pub async fn transfer(
    banks_client: &mut BanksClient,
    source: &Keypair,
    destination: &Pubkey,
    lamports: u64,
) {
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    let transfer_ix =
        solana_system_interface::instruction::transfer(&source.pubkey(), destination, lamports);
    let mut tx = Transaction::new_with_payer(&[transfer_ix], Some(&source.pubkey()));
    tx.sign(&[&source], recent_blockhash);
    banks_client.process_transaction(tx).await.unwrap();
}

pub async fn execute_transaction(
    banks_client: &mut BanksClient,
    _recent_blockhash: solana_program::hash::Hash,
    program_id: Pubkey,
    instruction: DoubleZeroInstruction,
    accounts: Vec<AccountMeta>,
    payer: &Keypair,
) {
    print!("➡️  Transaction {instruction:?} ");

    // Test with a diferent signer
    execute_transaction_tester(
        banks_client,
        program_id,
        instruction.clone(),
        accounts.clone(),
        payer,
    )
    .await
    .unwrap();

    // Execute the transaction with the real payer
    let recent_blockhash = banks_client
        .get_latest_blockhash()
        .await
        .expect("Failed to get latest blockhash");
    let mut transaction = create_transaction(program_id, &instruction, &accounts, payer);
    transaction.try_sign(&[&payer], recent_blockhash).unwrap();
    banks_client.process_transaction(transaction).await.unwrap();

    println!("✅")
}

async fn execute_transaction_tester(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    instruction: DoubleZeroInstruction,
    accounts: Vec<AccountMeta>,
    payer: &Keypair,
) -> Result<(), BanksClientError> {
    let test_payer = Pubkey::new_unique();

    let recent_blockhash = banks_client
        .get_latest_blockhash()
        .await
        .expect("Failed to get latest blockhash");

    println!("➡️  Testing a transaction without the payer signing it...");
    let mut transaction = Transaction::new_with_payer(
        &[Instruction::new_with_bytes(
            program_id,
            &to_vec(&instruction).unwrap(),
            [
                accounts.clone(),
                vec![
                    AccountMeta::new(test_payer, false),
                    AccountMeta::new(solana_system_interface::program::ID, false),
                ],
            ]
            .concat(),
        )],
        Some(&payer.pubkey()),
    );
    transaction.try_sign(&[&payer], recent_blockhash).unwrap();
    let res = banks_client.process_transaction(transaction).await;

    assert!(
        res.is_err(),
        "Transaction should have failed (different signer)"
    );

    println!("🟢 Testing invalid payer - passed");

    Ok(())
}

#[allow(dead_code)]
pub async fn try_execute_transaction(
    banks_client: &mut BanksClient,
    _recent_blockhash: solana_program::hash::Hash,
    program_id: Pubkey,
    instruction: DoubleZeroInstruction,
    accounts: Vec<AccountMeta>,
    payer: &Keypair,
) -> Result<(), BanksClientError> {
    print!("➡️  Transaction {instruction:?} ");

    // Wait for a new blockhash so retries of an identical message don't hit Solana's
    // signature status cache (same signature + same blockhash → cached Ok). This also
    // avoids the stale-blockhash panic in banks-server when a single hash is reused
    // across a long sequence of transactions.
    let recent_blockhash = wait_for_new_blockhash(banks_client).await;
    let mut transaction = create_transaction(program_id, &instruction, &accounts, payer);
    transaction.try_sign(&[&payer], recent_blockhash).unwrap();
    banks_client.process_transaction(transaction).await?;

    println!("✅");

    Ok(())
}

/// Execute a transaction and expect it to fail. Returns the error result.
#[allow(dead_code)]
pub async fn execute_transaction_expect_failure(
    banks_client: &mut BanksClient,
    _recent_blockhash: solana_program::hash::Hash,
    program_id: Pubkey,
    instruction: DoubleZeroInstruction,
    accounts: Vec<AccountMeta>,
    payer: &Keypair,
) -> Result<(), BanksClientError> {
    print!("➡️  Transaction (expecting failure) {instruction:?} ");

    let recent_blockhash = banks_client
        .get_latest_blockhash()
        .await
        .expect("Failed to get latest blockhash");
    let mut transaction = create_transaction(program_id, &instruction, &accounts, payer);
    transaction.try_sign(&[&payer], recent_blockhash).unwrap();
    let result = banks_client.process_transaction(transaction).await;

    if result.is_err() {
        println!("❌ (expected)");
    } else {
        println!("✅ (unexpected success)");
    }

    result
}

/// Execute a transaction with extra accounts and expect it to fail. Returns the error result.
#[allow(dead_code)]
pub async fn execute_transaction_expect_failure_with_extra_accounts(
    banks_client: &mut BanksClient,
    _recent_blockhash: solana_program::hash::Hash,
    program_id: Pubkey,
    instruction: DoubleZeroInstruction,
    accounts: Vec<AccountMeta>,
    payer: &Keypair,
    extra_accounts: &[AccountMeta],
) -> Result<(), BanksClientError> {
    print!("➡️  Transaction (expecting failure) {instruction:?} ");

    let recent_blockhash = banks_client
        .get_latest_blockhash()
        .await
        .expect("Failed to get latest blockhash");
    let mut transaction = create_transaction_with_extra_accounts(
        program_id,
        &instruction,
        &accounts,
        payer,
        extra_accounts,
    );
    transaction.try_sign(&[&payer], recent_blockhash).unwrap();
    let result = banks_client.process_transaction(transaction).await;

    if result.is_err() {
        println!("❌ (expected)");
    } else {
        println!("✅ (unexpected success)");
    }

    result
}

#[allow(dead_code)]
pub async fn execute_transaction_with_extra_accounts(
    banks_client: &mut BanksClient,
    _recent_blockhash: solana_program::hash::Hash,
    program_id: Pubkey,
    instruction: DoubleZeroInstruction,
    accounts: Vec<AccountMeta>,
    payer: &Keypair,
    extra_accounts: &[AccountMeta],
) {
    print!("➡️  Transaction {instruction:?} ");

    let recent_blockhash = banks_client
        .get_latest_blockhash()
        .await
        .expect("Failed to get latest blockhash");
    let mut transaction = create_transaction_with_extra_accounts(
        program_id,
        &instruction,
        &accounts,
        payer,
        extra_accounts,
    );
    transaction.try_sign(&[&payer], recent_blockhash).unwrap();
    banks_client.process_transaction(transaction).await.unwrap();

    println!("✅")
}

#[allow(dead_code)]
pub async fn try_execute_transaction_with_extra_accounts(
    banks_client: &mut BanksClient,
    _recent_blockhash: solana_program::hash::Hash,
    program_id: Pubkey,
    instruction: DoubleZeroInstruction,
    accounts: Vec<AccountMeta>,
    payer: &Keypair,
    extra_accounts: &[AccountMeta],
) -> Result<(), BanksClientError> {
    print!("➡️  Transaction {instruction:?} ");

    // See comment in `try_execute_transaction` for why we wait for a new blockhash.
    let recent_blockhash = wait_for_new_blockhash(banks_client).await;
    let mut transaction = create_transaction_with_extra_accounts(
        program_id,
        &instruction,
        &accounts,
        payer,
        extra_accounts,
    );
    transaction.try_sign(&[&payer], recent_blockhash).unwrap();
    banks_client.process_transaction(transaction).await?;

    println!("✅");

    Ok(())
}

pub fn create_transaction(
    program_id: Pubkey,
    instruction: &DoubleZeroInstruction,
    accounts: &Vec<AccountMeta>,
    payer: &Keypair,
) -> Transaction {
    create_transaction_with_extra_accounts(program_id, instruction, accounts, payer, &[])
}

/// Create a transaction with optional extra accounts appended after payer and system_program.
/// This is useful for instructions that have optional accounts at the end (like ResourceExtension).
#[allow(dead_code)]
pub fn create_transaction_with_extra_accounts(
    program_id: Pubkey,
    instruction: &DoubleZeroInstruction,
    accounts: &Vec<AccountMeta>,
    payer: &Keypair,
    extra_accounts: &[AccountMeta],
) -> Transaction {
    Transaction::new_with_payer(
        &[Instruction::new_with_bytes(
            program_id,
            &to_vec(instruction).unwrap(),
            [
                accounts.to_owned(),
                vec![
                    AccountMeta::new(payer.pubkey(), true),
                    AccountMeta::new(solana_system_interface::program::ID, false),
                ],
                extra_accounts.to_vec(),
            ]
            .concat(),
        )],
        Some(&payer.pubkey()),
    )
}

/// Builds a transaction whose account list matches what the production SDK
/// client (`assemble_instructions`) emits: the caller's `accounts`, then the
/// payer and system_program, then an optional Permission account — all appended
/// *after* any variable-length accounts the caller put in `accounts`.
///
/// Use this (rather than [`create_transaction_with_extra_accounts`], which
/// places payer/system *before* the extras) for the variable-length processors
/// that parse payer/system/permission off the tail of the account list, so the
/// test exercises the same on-wire layout the CLI produces.
#[allow(dead_code)]
pub fn create_authorized_transaction(
    program_id: Pubkey,
    instruction: &DoubleZeroInstruction,
    accounts: &[AccountMeta],
    payer: &Keypair,
    permission: Option<AccountMeta>,
) -> Transaction {
    let mut metas = accounts.to_vec();
    metas.push(AccountMeta::new(payer.pubkey(), true));
    metas.push(AccountMeta::new(
        solana_system_interface::program::ID,
        false,
    ));
    if let Some(permission) = permission {
        metas.push(permission);
    }
    Transaction::new_with_payer(
        &[Instruction::new_with_bytes(
            program_id,
            &to_vec(instruction).unwrap(),
            metas,
        )],
        Some(&payer.pubkey()),
    )
}

#[allow(dead_code)]
pub async fn get_resource_extension_data(
    banks_client: &mut BanksClient,
    pubkey: Pubkey,
) -> Option<ResourceExtensionOwned> {
    print!("Read ResourceExtension: ");

    match banks_client.get_account(pubkey).await {
        Ok(account) => match account {
            Some(account_data) => match ResourceExtensionOwned::try_from(&account_data.data[..]) {
                Ok(resource) => {
                    println!("{resource}");
                    Some(resource)
                }
                Err(err) => {
                    println!("Failed to deserialize ResourceExtension: {err:?}");
                    None
                }
            },
            None => {
                println!("Account not found");
                None
            }
        },
        Err(err) => panic!("Failed to get account: {err:?}"),
    }
}

#[allow(dead_code)]
pub async fn get_device(banks_client: &mut BanksClient, pubkey: Pubkey) -> Option<Device> {
    print!("Read Device: ");

    match banks_client.get_account(pubkey).await {
        Ok(account) => match account {
            Some(account_data) => match Device::try_from(&account_data.data[..]) {
                Ok(device) => {
                    println!("{device}");
                    Some(device)
                }
                Err(err) => {
                    println!("Failed to deserialize Device: {err:?}");
                    None
                }
            },
            None => {
                println!("Account not found");
                None
            }
        },
        Err(err) => panic!("Failed to get account: {err:?}"),
    }
}

/// Wait for a new blockhash to avoid transaction deduplication
#[allow(dead_code)]
pub async fn wait_for_new_blockhash(banks_client: &mut BanksClient) -> solana_program::hash::Hash {
    let current_blockhash = banks_client.get_latest_blockhash().await.unwrap();
    let mut new_blockhash = current_blockhash;
    while new_blockhash == current_blockhash {
        new_blockhash = banks_client.get_latest_blockhash().await.unwrap();
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
    }
    new_blockhash
}

/// Send `InitGlobalState` and nothing else. Split out of
/// [`init_globalstate_and_config`] so tests that only need GlobalState (for example
/// `SetAuthority` coverage) share one definition instead of duplicating it.
#[allow(dead_code)]
pub async fn init_globalstate(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    payer: &Keypair,
    recent_blockhash: solana_program::hash::Hash,
) {
    let (program_config_pubkey, _) = get_program_config_pda(&program_id);
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);

    execute_transaction(
        banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::InitGlobalState(),
        vec![
            AccountMeta::new(program_config_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        payer,
    )
    .await;
}

/// Setup program with global state and global config initialized.
/// Returns (banks_client, payer, program_id, globalstate_pubkey, globalconfig_pubkey)
/// Initialize global state and set global config (creating all resource extension accounts).
/// Idempotent helper for tests that already called `init_test()` and now need the resource
/// extensions in place — for example, before any onchain-allocation instruction.
#[allow(dead_code)]
pub async fn init_globalstate_and_config(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    payer: &Keypair,
    recent_blockhash: solana_program::hash::Hash,
) {
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let (globalconfig_pubkey, _) = get_globalconfig_pda(&program_id);
    let (device_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DeviceTunnelBlock);
    let (user_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (multicastgroup_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock);
    let (link_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::LinkIds);
    let (segment_routing_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::SegmentRoutingIds);
    let (multicast_publisher_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);
    let (vrf_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::VrfIds);
    let (admin_group_bits_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::AdminGroupBits);

    init_globalstate(banks_client, program_id, payer, recent_blockhash).await;

    execute_transaction(
        banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetGlobalConfig(SetGlobalConfigArgs {
            local_asn: 65000,
            remote_asn: 65001,
            device_tunnel_block: "10.100.0.0/24".parse().unwrap(),
            user_tunnel_block: "169.254.0.0/24".parse().unwrap(),
            multicastgroup_block: "239.0.0.0/24".parse().unwrap(),
            multicast_publisher_block: "148.51.120.0/21".parse().unwrap(),
            next_bgp_community: None,
        }),
        vec![
            AccountMeta::new(globalconfig_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(device_tunnel_block_pda, false),
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(multicastgroup_block_pda, false),
            AccountMeta::new(link_ids_pda, false),
            AccountMeta::new(segment_routing_ids_pda, false),
            AccountMeta::new(multicast_publisher_block_pda, false),
            AccountMeta::new(vrf_ids_pda, false),
            AccountMeta::new(admin_group_bits_pda, false),
        ],
        payer,
    )
    .await;
}

/// Like [`setup_program_with_globalconfig`], but returns the whole `ProgramTestContext` so
/// tests can call `set_account` to seed account state no instruction can produce.
/// Returns (context, program_id, globalstate_pubkey, globalconfig_pubkey).
#[allow(dead_code)]
pub async fn setup_program_with_globalconfig_context(
) -> (ProgramTestContext, Pubkey, Pubkey, Pubkey) {
    let program_id = Pubkey::new_unique();

    let mut program_test = ProgramTest::new(
        "doublezero_serviceability",
        program_id,
        processor!(process_instruction),
    );
    program_test.set_compute_max_units(1_000_000);
    let mut context = program_test.start_with_context().await;

    let payer = context.payer.insecure_clone();
    let recent_blockhash = context.last_blockhash;
    init_globalstate_and_config(
        &mut context.banks_client,
        program_id,
        &payer,
        recent_blockhash,
    )
    .await;

    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let (globalconfig_pubkey, _) = get_globalconfig_pda(&program_id);

    (context, program_id, globalstate_pubkey, globalconfig_pubkey)
}

/// Moves a user to `get_user_old_pda(index)`, the counter-based address no instruction creates,
/// and empties its per-IP address. Returns the counter-based address.
#[allow(dead_code)]
pub async fn move_user_to_old_pda(
    context: &mut ProgramTestContext,
    program_id: Pubkey,
    user_pubkey: Pubkey,
    index: u128,
) -> Pubkey {
    let mut account = context
        .banks_client
        .get_account(user_pubkey)
        .await
        .unwrap()
        .expect("user must exist");
    let mut user = User::try_from(&account.data[..]).unwrap();
    let (old_pubkey, bump_seed) = get_user_old_pda(&program_id, index);
    user.index = index;
    user.bump_seed = bump_seed;
    account.data = to_vec(&user).unwrap();
    context.set_account(&old_pubkey, &AccountSharedData::from(account));
    context.set_account(&user_pubkey, &AccountSharedData::default());
    old_pubkey
}

#[allow(dead_code)]
pub async fn setup_program_with_globalconfig() -> (BanksClient, Keypair, Pubkey, Pubkey, Pubkey) {
    let program_id = Pubkey::new_unique();

    let mut program_test = ProgramTest::new(
        "doublezero_serviceability",
        program_id,
        processor!(process_instruction),
    );
    // SetGlobalConfig creates multiple ResourceExtension accounts; raise the budget so this
    // doesn't flake under load when many test processes run concurrently. Set to the protocol max
    // (mirrors MAX_COMPUTE_UNIT_LIMIT) so instructions that write many accounts in one transaction
    // — e.g. UpdateFeedSubscription across several feeds and groups — also fit.
    program_test.set_compute_max_units(1_400_000);
    let (mut banks_client, payer, recent_blockhash) = program_test.start().await;

    let (program_config_pubkey, _) = get_program_config_pda(&program_id);
    let (globalstate_pubkey, _) = get_globalstate_pda(&program_id);
    let (globalconfig_pubkey, _) = get_globalconfig_pda(&program_id);
    let (device_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::DeviceTunnelBlock);
    let (user_tunnel_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::UserTunnelBlock);
    let (multicastgroup_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock);
    let (link_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::LinkIds);
    let (segment_routing_ids_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::SegmentRoutingIds);
    let (multicast_publisher_block_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::MulticastPublisherBlock);
    let (vrf_ids_pda, _, _) = get_resource_extension_pda(&program_id, ResourceType::VrfIds);
    let (admin_group_bits_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::AdminGroupBits);

    // Initialize global state
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::InitGlobalState(),
        vec![
            AccountMeta::new(program_config_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        &payer,
    )
    .await;

    // Set global config with tunnel blocks for resource testing
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetGlobalConfig(SetGlobalConfigArgs {
            local_asn: 65000,
            remote_asn: 65001,
            device_tunnel_block: "10.100.0.0/24".parse().unwrap(),
            user_tunnel_block: "169.254.0.0/24".parse().unwrap(),
            multicastgroup_block: "239.0.0.0/24".parse().unwrap(),
            multicast_publisher_block: "148.51.120.0/21".parse().unwrap(),
            next_bgp_community: None,
        }),
        vec![
            AccountMeta::new(globalconfig_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
            AccountMeta::new(device_tunnel_block_pda, false),
            AccountMeta::new(user_tunnel_block_pda, false),
            AccountMeta::new(multicastgroup_block_pda, false),
            AccountMeta::new(link_ids_pda, false),
            AccountMeta::new(segment_routing_ids_pda, false),
            AccountMeta::new(multicast_publisher_block_pda, false),
            AccountMeta::new(vrf_ids_pda, false),
            AccountMeta::new(admin_group_bits_pda, false),
        ],
        &payer,
    )
    .await;

    (
        banks_client,
        payer,
        program_id,
        globalstate_pubkey,
        globalconfig_pubkey,
    )
}

/// Create location, exchange, and contributor prerequisites for device tests.
/// Returns (location_pubkey, exchange_pubkey, contributor_pubkey).
#[allow(dead_code)]
pub async fn setup_device_prerequisites(
    banks_client: &mut BanksClient,
    recent_blockhash: solana_program::hash::Hash,
    program_id: Pubkey,
    globalstate_pubkey: Pubkey,
    globalconfig_pubkey: Pubkey,
    payer: &Keypair,
) -> (Pubkey, Pubkey, Pubkey) {
    // Create Location
    let globalstate_account = get_globalstate(banks_client, globalstate_pubkey).await;
    let (location_pubkey, _) = get_location_pda(&program_id, globalstate_account.account_index + 1);

    execute_transaction(
        banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateLocation(LocationCreateArgs {
            code: "la".to_string(),
            name: "Los Angeles".to_string(),
            country: "us".to_string(),
            lat: 1.234,
            lng: 4.567,
            loc_id: 0,
        }),
        vec![
            AccountMeta::new(location_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        payer,
    )
    .await;

    // Create Exchange
    let globalstate_account = get_globalstate(banks_client, globalstate_pubkey).await;
    let (exchange_pubkey, _) = get_exchange_pda(&program_id, globalstate_account.account_index + 1);

    execute_transaction(
        banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateExchange(ExchangeCreateArgs {
            code: "la".to_string(),
            name: "Los Angeles".to_string(),
            lat: 1.234,
            lng: 4.567,
            reserved: 0,
        }),
        vec![
            AccountMeta::new(exchange_pubkey, false),
            AccountMeta::new(globalconfig_pubkey, false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        payer,
    )
    .await;

    // Create Contributor
    let globalstate_account = get_globalstate(banks_client, globalstate_pubkey).await;
    let (contributor_pubkey, _) =
        get_contributor_pda(&program_id, globalstate_account.account_index + 1);

    execute_transaction(
        banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateContributor(ContributorCreateArgs {
            code: "cont".to_string(),
        }),
        vec![
            AccountMeta::new(contributor_pubkey, false),
            AccountMeta::new(payer.pubkey(), false),
            AccountMeta::new(globalstate_pubkey, false),
        ],
        payer,
    )
    .await;

    (location_pubkey, exchange_pubkey, contributor_pubkey)
}

/// Create the "unicast-default" topology.
/// Returns the PDA of the "unicast-default" topology.
/// Requires that global state + global config are already initialized (AdminGroupBits is
/// created by SetGlobalConfig).
#[allow(dead_code)]
pub async fn create_unicast_default_topology(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    globalstate_pubkey: Pubkey,
    _globalconfig_pubkey: Pubkey,
    payer: &Keypair,
) -> Pubkey {
    let (admin_group_bits_pda, _, _) =
        get_resource_extension_pda(&program_id, ResourceType::AdminGroupBits);

    let (unicast_default_pda, _) = get_topology_pda(&program_id, "unicast-default");
    let recent_blockhash = banks_client.get_latest_blockhash().await.unwrap();

    execute_transaction(
        banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateTopology(TopologyCreateArgs {
            name: "unicast-default".to_string(),
            constraint: TopologyConstraint::IncludeAny,
        }),
        vec![
            AccountMeta::new(unicast_default_pda, false),
            AccountMeta::new(admin_group_bits_pda, false),
            AccountMeta::new_readonly(globalstate_pubkey, false),
        ],
        payer,
    )
    .await;

    unicast_default_pda
}

// ============================================================================
// RFC-27 IP ownership proof helpers
// ============================================================================

/// Assembles the Ed25519 precompile instruction the way a well-behaved client would: one
/// signature, all three offsets naming the current instruction, key/signature/message laid out
/// contiguously after the 16-byte header.
///
/// Written out rather than taken from `solana_ed25519_program::new_ed25519_instruction_with_signature`
/// so the negative tests below can vary one field of the same layout at a time.
#[allow(dead_code)]
pub fn ed25519_instruction(
    verifier_pubkey: &Pubkey,
    signature: &[u8; 64],
    message: &[u8],
) -> Instruction {
    ed25519_instruction_raw(
        1,
        verifier_pubkey.as_ref(),
        signature,
        message,
        u16::MAX,
        u16::MAX,
        u16::MAX,
    )
}

/// The same instruction with every field the program checks left under the caller's control, so a
/// test can produce a precompile instruction the *runtime* still accepts while the program must
/// not. `num_signatures` and the three instruction indices are written verbatim.
///
/// Layout: `[num_signatures, padding, 7 x u16 offsets, public_key, signature, message]`.
#[allow(dead_code)]
#[allow(clippy::too_many_arguments)]
pub fn ed25519_instruction_raw(
    num_signatures: u8,
    public_key: &[u8],
    signature: &[u8],
    message: &[u8],
    signature_instruction_index: u16,
    public_key_instruction_index: u16,
    message_instruction_index: u16,
) -> Instruction {
    const HEADER: u16 = 16; // 1 num_signatures + 1 padding + 14 offsets

    let public_key_offset = HEADER;
    let signature_offset = public_key_offset + public_key.len() as u16;
    let message_data_offset = signature_offset + signature.len() as u16;

    let mut data =
        Vec::with_capacity(HEADER as usize + public_key.len() + signature.len() + message.len());
    data.push(num_signatures);
    data.push(0); // padding
    for field in [
        signature_offset,
        signature_instruction_index,
        public_key_offset,
        public_key_instruction_index,
        message_data_offset,
        message.len() as u16,
        message_instruction_index,
    ] {
        data.extend_from_slice(&field.to_le_bytes());
    }
    data.extend_from_slice(public_key);
    data.extend_from_slice(signature);
    data.extend_from_slice(message);

    Instruction {
        program_id: solana_sdk_ids::ed25519_program::id(),
        accounts: vec![],
        data,
    }
}

/// The Instructions sysvar account meta, appended last on user-creation instructions that carry a
/// proof. Read-only: the program only introspects it.
#[allow(dead_code)]
pub fn instructions_sysvar_meta() -> AccountMeta {
    AccountMeta::new_readonly(solana_sdk_ids::sysvar::instructions::id(), false)
}

/// Sends `[prelude.., serviceability_ix]` as one transaction, so the program instruction can see a
/// preceding Ed25519 verification in the Instructions sysvar.
///
/// Unlike [`execute_transaction`], this does not re-run the instruction with a non-signing payer:
/// the signer check is exercised elsewhere, and here the interesting variable is the transaction's
/// instruction list.
#[allow(dead_code)]
pub async fn process_transaction_with_prelude(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    instruction: &DoubleZeroInstruction,
    accounts: &[AccountMeta],
    payer: &Keypair,
    prelude: &[Instruction],
) -> Result<(), BanksClientError> {
    let mut instructions = prelude.to_vec();
    instructions.push(Instruction::new_with_bytes(
        program_id,
        &to_vec(instruction).unwrap(),
        accounts.to_vec(),
    ));
    process_instructions(banks_client, &instructions, payer).await
}

/// Sends an arbitrary instruction list, so a test can place the Ed25519 instruction *after* the
/// program instruction as well as before it.
#[allow(dead_code)]
pub async fn process_instructions(
    banks_client: &mut BanksClient,
    instructions: &[Instruction],
    payer: &Keypair,
) -> Result<(), BanksClientError> {
    let recent_blockhash = wait_for_new_blockhash(banks_client).await;
    let mut transaction = Transaction::new_with_payer(instructions, Some(&payer.pubkey()));
    transaction.try_sign(&[payer], recent_blockhash).unwrap();
    banks_client.process_transaction(transaction).await
}

/// The `ProgramError::Custom` code a failed transaction carried, or `None` if it failed some other
/// way. Lets a test name the exact rejection class rather than asserting on a debug string.
#[allow(dead_code)]
pub fn custom_error_code(err: &BanksClientError) -> Option<u32> {
    // Both variants carry the same TransactionError; which one appears depends on whether the
    // failure came back from processing or from simulation.
    let transaction_error = match err {
        BanksClientError::TransactionError(e) => e,
        BanksClientError::SimulationError { err, .. } => err,
        _ => return None,
    };
    match transaction_error {
        solana_sdk::transaction::TransactionError::InstructionError(
            _,
            solana_sdk::instruction::InstructionError::Custom(code),
        ) => Some(*code),
        _ => None,
    }
}

/// The `Custom` code the program returns for `err`, derived from the enum rather than inlined
/// so a renumbering of the error variants can never silently pass a hard-coded literal.
#[allow(dead_code)]
pub fn custom_code(err: DoubleZeroError) -> u32 {
    match ProgramError::from(err) {
        ProgramError::Custom(code) => code,
        other => panic!("expected Custom, got {other:?}"),
    }
}

/// Assert `result` failed at instruction index 0 with `Custom(expected)`.
#[allow(dead_code)]
pub fn assert_custom_at_ix0(result: &Result<(), TransactionError>, expected: u32) {
    match result {
        Err(TransactionError::InstructionError(0, InstructionError::Custom(code))) => {
            assert_eq!(*code, expected, "unexpected custom error code");
        }
        other => panic!("expected Custom({expected}) at instruction 0, got {other:?}"),
    }
}

/// Run `instruction` and return the structured `TransactionError` on failure, so a negative test
/// can match the exact `InstructionError::Custom(code)` at instruction index 0.
///
/// NOTE: this intentionally does not return program logs. With the native `processor!` harness the
/// guest program's `msg!` output is not surfaced to BanksClient, so the structured error code at
/// instruction index 0 is the reliable signal for which check fired.
#[allow(dead_code)]
pub async fn try_execute_and_get_error(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    instruction: DoubleZeroInstruction,
    accounts: Vec<AccountMeta>,
    payer: &solana_sdk::signature::Keypair,
    extra_accounts: &[AccountMeta],
) -> Result<(), TransactionError> {
    let recent_blockhash = wait_for_new_blockhash(banks_client).await;
    let mut transaction = create_transaction_with_extra_accounts(
        program_id,
        &instruction,
        &accounts,
        payer,
        extra_accounts,
    );
    transaction.try_sign(&[payer], recent_blockhash).unwrap();

    banks_client
        .process_transaction_with_metadata(transaction)
        .await
        .expect("banks client failed")
        .result
}

/// True when nothing is left at `pubkey`: either no account at all, or one drained of its
/// lamports. `get_account_data` cannot answer this, because it returns `None` both for an
/// account that is gone and for one that is still there but no longer decodes, so a change that
/// corrupted a pass instead of closing it would pass an `is_none()` assertion.
#[allow(dead_code)]
pub async fn account_is_closed(banks_client: &mut BanksClient, pubkey: Pubkey) -> bool {
    match banks_client.get_account(pubkey).await {
        Ok(None) => true,
        Ok(Some(account)) => account.lamports == 0,
        Err(e) => panic!("banks client failed reading {pubkey}: {e:?}"),
    }
}

/// Asserts a failed transaction was rejected with the `ProgramError::Custom` code that
/// `expected` maps to. Takes the expected error as a parameter rather than hardcoding one, so
/// any test in this crate can use it to check any `DoubleZeroError`.
#[allow(dead_code)]
pub fn assert_custom_error(err: &BanksClientError, expected: DoubleZeroError) {
    let ProgramError::Custom(want) = ProgramError::from(expected.clone()) else {
        panic!("{expected:?} must map to ProgramError::Custom");
    };
    assert_eq!(
        custom_error_code(err),
        Some(want),
        "expected Custom({want}), got {err:?}"
    );
}

/// A multicast group account's data, owned by `owner` on `bond_ref`, as `CreateMulticastGroup`
/// leaves it. For seeding a group at start-up with `init_test_with_accounts`.
#[allow(dead_code)]
pub fn multicast_group(owner: Pubkey, bond_ref: Pubkey) -> Vec<u8> {
    use doublezero_serviceability::state::{
        accounttype::AccountType,
        multicastgroup::{MulticastGroup, MulticastGroupStatus},
    };
    borsh::to_vec(&MulticastGroup {
        account_type: AccountType::MulticastGroup,
        owner,
        index: 1,
        bump_seed: 255,
        tenant_pk: Pubkey::default(),
        multicast_ip: std::net::Ipv4Addr::new(233, 84, 178, 1),
        max_bandwidth: 1_000_000_000,
        status: MulticastGroupStatus::Activated,
        code: "seeded-group".to_string(),
        publisher_count: 0,
        subscriber_count: 0,
        bond_ref,
        private: false,
        max_publishers: 0,
        max_subscribers: 0,
        feed_count: 0,
        autosubscribe: 0,
    })
    .unwrap()
}

/// Create an exchange with `CreateExchange`, signed by `payer`, and return its address. `payer`
/// must be a foundation key, and the cluster must have its global config. The exchange starts
/// activated.
#[allow(dead_code)]
pub async fn create_exchange(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    payer: &Keypair,
) -> Pubkey {
    let globalstate = get_globalstate(banks_client, get_globalstate_pda(&program_id).0).await;
    let index = globalstate.account_index + 1;
    let ix = doublezero_serviceability_instruction::exchange::create_exchange(
        &program_id,
        &payer.pubkey(),
        index,
        ExchangeCreateArgs {
            code: format!("x{index}"),
            name: format!("Exchange {index}"),
            lat: 35.68,
            lng: 139.69,
            reserved: 0,
        },
    );
    process_instructions(banks_client, &[ix], payer)
        .await
        .expect("the exchange should be created");
    get_exchange_pda(&program_id, index).0
}

/// [`create_exchange`] `count` times.
#[allow(dead_code)]
pub async fn create_exchanges(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    payer: &Keypair,
    count: usize,
) -> Vec<Pubkey> {
    let mut exchanges = Vec::with_capacity(count);
    for _ in 0..count {
        exchanges.push(create_exchange(banks_client, program_id, payer).await);
    }
    exchanges
}

/// Suspend `exchange` with `SuspendExchange`, signed by `payer`, a foundation key.
#[allow(dead_code)]
pub async fn suspend_exchange(
    banks_client: &mut BanksClient,
    program_id: Pubkey,
    payer: &Keypair,
    exchange: Pubkey,
) {
    use doublezero_serviceability::processors::exchange::suspend::ExchangeSuspendArgs;
    let ix = doublezero_serviceability_instruction::exchange::suspend_exchange(
        &program_id,
        &payer.pubkey(),
        &exchange,
        ExchangeSuspendArgs {},
    );
    process_instructions(banks_client, &[ix], payer)
        .await
        .expect("the exchange should be suspended");
}
