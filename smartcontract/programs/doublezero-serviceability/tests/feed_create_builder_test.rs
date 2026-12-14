//! A bonded `CreateFeed` built by `doublezero-serviceability-instruction`'s `create_feed`, the
//! builder the SDK's `CreateFeedCommand` and `doublezero feed create --bond-ref` use.
//!
//! `rfc29_walkthrough_test` builds the same create by hand. This proves the account list the
//! public builder emits is one the program accepts: the bond mirror after the system program, and
//! the payer's Permission PDA last, never created.
//!
//! A bonded create must also pass its Exchange account, and the exchange must be activated. A
//! catalog create is not checked.

use doublezero_serviceability::{
    error::DoubleZeroError,
    instructions::DoubleZeroInstruction,
    pda::{
        get_bond_mirror_pda, get_feed_pda, get_globalstate_pda, get_multicastgroup_pda,
        get_permission_pda,
    },
    processors::{
        bond_mirror::write::BondMirrorWriteArgs, feed::create::FeedCreateArgs,
        globalstate::setfeatureflags::SetFeatureFlagsArgs,
        permission::create::PermissionCreateArgs,
    },
    state::{
        accounttype::AccountType,
        bond_mirror::BondTier,
        exchange::{Exchange, ExchangeStatus},
        feature_flags::FeatureFlag,
        feed::{FeedChain, FeedStatus},
        permission::permission_flags,
    },
};
use doublezero_serviceability_instruction as dzi;
use solana_program_test::*;
use solana_sdk::{
    instruction::{AccountMeta, Instruction, InstructionError},
    pubkey::Pubkey,
    signature::{Keypair, Signer},
    transaction::TransactionError,
};

mod test_helpers;
use test_helpers::*;

const TIER: BondTier = BondTier::UpTo1Gbps;
/// `FeedExchangeInvalid`, pinned so a renumbering of the errors fails here.
const FEED_EXCHANGE_INVALID: u32 = 152;
/// `InvalidArgument`.
const INVALID_ARGUMENT: u32 = 65;
/// `NotAllowed`.
const NOT_ALLOWED: u32 = 8;

#[tokio::test]
async fn test_the_create_feed_builder_deploys_a_bonded_feed() {
    deploy_bonded_feed([9u8; 32]).await;
}

/// A builder with no service-level document leaves the hash unset. All zeros is "none declared",
/// and the feed is created like any other.
#[tokio::test]
async fn test_a_bonded_feed_need_not_declare_a_service_level() {
    deploy_bonded_feed([0u8; 32]).await;
}

#[tokio::test]
async fn test_the_error_number_is_pinned() {
    assert_eq!(
        custom_code(DoubleZeroError::FeedExchangeInvalid),
        FEED_EXCHANGE_INVALID
    );
    assert_eq!(
        custom_code(DoubleZeroError::InvalidArgument),
        INVALID_ARGUMENT
    );
    assert_eq!(custom_code(DoubleZeroError::NotAllowed), NOT_ALLOWED);
}

/// A made-up exchange has no account. The builder still sends its address, and the program finds
/// an empty account there.
#[tokio::test]
async fn test_a_bonded_feed_on_a_made_up_exchange_fails() {
    let mut setup = Setup::new(&[]).await;
    setup.exchange = Pubkey::new_unique();
    let ix = setup.bonded_create([9u8; 32]);
    assert_eq!(setup.run(ix).await, Some(FEED_EXCHANGE_INVALID));
}

/// A client that does not send the Exchange account fails the same way.
#[tokio::test]
async fn test_a_bonded_feed_without_the_exchange_account_fails() {
    let mut setup = Setup::new(&[]).await;
    let mut ix = setup.bonded_create([9u8; 32]);
    let exchange = setup.exchange;
    ix.accounts.retain(|meta| meta.pubkey != exchange);
    assert_eq!(setup.run(ix).await, Some(FEED_EXCHANGE_INVALID));
}

/// A program account of another type at the exchange address is not an exchange. The globalstate
/// account stands in for it.
#[tokio::test]
async fn test_a_bonded_feed_on_an_account_that_is_not_an_exchange_fails() {
    let mut setup = Setup::new(&[]).await;
    setup.exchange = get_globalstate_pda(&setup.program_id).0;
    let ix = setup.bonded_create([9u8; 32]);
    assert_eq!(setup.run(ix).await, Some(FEED_EXCHANGE_INVALID));
}

/// Exchange data in an account that another program owns is not an exchange. No instruction of
/// this program can make such an account, so the test writes it the way an attacker would.
#[tokio::test]
async fn test_a_bonded_feed_on_an_exchange_of_another_program_fails() {
    let forged = Pubkey::new_unique();
    let mut setup = Setup::new(&[(forged, forged_exchange(), Pubkey::new_unique())]).await;
    setup.exchange = forged;
    let ix = setup.bonded_create([9u8; 32]);
    assert_eq!(setup.run(ix).await, Some(FEED_EXCHANGE_INVALID));
}

/// The check takes only an activated exchange, so this test also covers the deprecated pending
/// status, which no instruction produces.
#[tokio::test]
async fn test_a_bonded_feed_on_a_suspended_exchange_fails() {
    let mut setup = Setup::new(&[]).await;
    suspend_exchange(
        &mut setup.banks_client,
        setup.program_id,
        &setup.foundation,
        setup.exchange,
    )
    .await;
    let ix = setup.bonded_create([9u8; 32]);
    assert_eq!(setup.run(ix).await, Some(FEED_EXCHANGE_INVALID));
}

#[tokio::test]
async fn test_a_bonded_feed_that_passes_the_exchange_twice_fails() {
    let mut setup = Setup::new(&[]).await;
    let mut ix = setup.bonded_create([9u8; 32]);
    ix.accounts
        .push(AccountMeta::new_readonly(setup.exchange, false));
    assert_eq!(setup.run(ix).await, Some(INVALID_ARGUMENT));
}

/// An admin's bonded create takes the catalog path, and the exchange check holds there too. The
/// foundation key signs for the builder: a made-up exchange and a suspended one both fail, and a
/// real activated one then works, so the check and not the admin path refused the first two.
#[tokio::test]
async fn test_an_admin_bonded_create_checks_the_exchange() {
    let mut setup = Setup::new(&[]).await;
    let real = setup.exchange;
    let admin_create = |setup: &Setup, exchange: Pubkey| {
        let mut args = setup.bonded_args([9u8; 32]);
        args.exchange = exchange;
        dzi::feed::create_feed(
            &setup.program_id,
            &setup.foundation.pubkey(),
            &[setup.group],
            args,
        )
    };

    let made_up = admin_create(&setup, Pubkey::new_unique());
    let err = process_instructions(&mut setup.banks_client, &[made_up], &setup.foundation)
        .await
        .expect_err("a made-up exchange should fail");
    assert_feed_exchange_invalid_at_ix0(&err);

    let suspended =
        create_exchange(&mut setup.banks_client, setup.program_id, &setup.foundation).await;
    suspend_exchange(
        &mut setup.banks_client,
        setup.program_id,
        &setup.foundation,
        suspended,
    )
    .await;
    let on_suspended = admin_create(&setup, suspended);
    let err = process_instructions(&mut setup.banks_client, &[on_suspended], &setup.foundation)
        .await
        .expect_err("a suspended exchange should fail");
    assert_feed_exchange_invalid_at_ix0(&err);

    let on_real = admin_create(&setup, real);
    assert_eq!(setup.run_as_foundation(on_real).await, None);
}

fn assert_feed_exchange_invalid_at_ix0(err: &BanksClientError) {
    assert!(
        matches!(
            err,
            BanksClientError::TransactionError(TransactionError::InstructionError(
                0,
                InstructionError::Custom(FEED_EXCHANGE_INVALID)
            ))
        ),
        "{err:?}"
    );
}

/// A caller with no bond and no permission sees `NotAllowed`, not the exchange check.
#[tokio::test]
async fn test_a_stranger_sees_not_allowed_before_the_exchange_check() {
    let mut setup = Setup::new(&[]).await;
    setup.exchange = Pubkey::new_unique();
    let stranger = Keypair::new();
    transfer(
        &mut setup.banks_client,
        &setup.foundation,
        &stranger.pubkey(),
        100_000_000,
    )
    .await;
    let mut args = setup.bonded_args([9u8; 32]);
    args.builder = stranger.pubkey();
    let ix = dzi::feed::create_feed(&setup.program_id, &stranger.pubkey(), &[setup.group], args);
    let err = process_instructions(&mut setup.banks_client, &[ix], &stranger)
        .await
        .expect_err("a stranger must not create a feed");
    assert_eq!(custom_error_code(&err), Some(NOT_ALLOWED));
}

/// A catalog feed is not checked: a made-up exchange with no account still works.
#[tokio::test]
async fn test_a_catalog_feed_on_a_made_up_exchange_works() {
    let mut setup = Setup::new(&[]).await;
    setup.exchange = Pubkey::new_unique();
    let ix = setup.catalog_create();
    assert_eq!(
        ix.accounts
            .iter()
            .filter(|meta| meta.pubkey == setup.exchange)
            .count(),
        0,
        "a catalog create does not send the Exchange account"
    );
    assert_eq!(setup.run_as_foundation(ix).await, None);
}

/// The builder never sends the Exchange account for a catalog create, and the program reads a
/// catalog create's accounts as before the exchange check. An extra account before the
/// Permission account is what `authorize` reads, so it fails with `InvalidArgument` as it did.
/// An extra account after the Permission account, where a bonded create puts the exchange, is
/// not read.
#[tokio::test]
async fn test_a_catalog_create_reads_its_accounts_as_before() {
    let mut setup = Setup::new(&[]).await;
    let exchange = AccountMeta::new_readonly(setup.exchange, false);

    let mut before = setup.catalog_create();
    let permission = before.accounts.pop().unwrap();
    before.accounts.push(exchange.clone());
    before.accounts.push(permission);
    let err = process_instructions(&mut setup.banks_client, &[before], &setup.foundation)
        .await
        .expect_err("authorize should read the extra account as the Permission account");
    assert!(
        matches!(
            err,
            BanksClientError::TransactionError(TransactionError::InstructionError(
                0,
                InstructionError::InvalidArgument
            ))
        ),
        "{err:?}"
    );

    let mut after = setup.catalog_create();
    after.accounts.push(exchange);
    assert_eq!(setup.run_as_foundation(after).await, None);
}

async fn deploy_bonded_feed(sla_hash: [u8; 32]) {
    let mut setup = Setup::new(&[]).await;
    let ix = setup.bonded_create(sla_hash);
    process_instructions(&mut setup.banks_client, &[ix], &setup.builder)
        .await
        .expect("the builder's account list should reach the bonded create");

    let Setup {
        mut banks_client,
        program_id,
        builder,
        bond_ref,
        mirror,
        exchange,
        ..
    } = setup;
    let (feed, _) = get_feed_pda(&program_id, "tokyo1", &exchange);
    let written = get_account_data(&mut banks_client, feed)
        .await
        .expect("the feed should exist")
        .get_feed()
        .expect("it should be a feed");
    assert_eq!(written.builder, builder.pubkey());
    assert_eq!(written.bond_ref, bond_ref);
    assert_eq!(written.spec_id, "top-of-book@v1.0.0");
    assert_eq!(written.sla_hash, sla_hash);
    assert_eq!(
        written.committed_rate_bits_per_sec,
        TIER.max_rate_bits_per_sec()
    );
    assert_eq!(
        written.status,
        FeedStatus::Active,
        "a bonded feed starts active"
    );

    let claimed = get_account_data(&mut banks_client, mirror)
        .await
        .expect("the mirror should exist")
        .get_bond_mirror()
        .expect("it should be a bond mirror");
    assert_eq!(claimed.feed_key, feed, "the feed spent the bond");
}

/// The data of an activated exchange, for an account that another program owns.
fn forged_exchange() -> Vec<u8> {
    borsh::to_vec(&Exchange {
        account_type: AccountType::Exchange,
        owner: Pubkey::new_unique(),
        index: 1,
        bump_seed: 255,
        lat: 35.68,
        lng: 139.69,
        bgp_community: 10_000,
        unused: 0,
        status: ExchangeStatus::Activated,
        code: "xtyo".to_string(),
        name: "Tokyo".to_string(),
        reference_count: 0,
        device1_pk: Pubkey::default(),
        device2_pk: Pubkey::default(),
    })
    .unwrap()
}

/// A cluster with bonded feeds on, a builder with a bond mirror and a group on its bond, an
/// activated exchange that `CreateExchange` made, and the accounts in `seeded`.
struct Setup {
    banks_client: BanksClient,
    program_id: Pubkey,
    foundation: Keypair,
    builder: Keypair,
    bond_ref: Pubkey,
    mirror: Pubkey,
    group: Pubkey,
    exchange: Pubkey,
}

impl Setup {
    async fn new(seeded: &[(Pubkey, Vec<u8>, Pubkey)]) -> Self {
        let program_id = Pubkey::new_unique();
        // The builder holds no permission: the bond alone admits the create.
        let builder = test_payer();
        let relayer = Keypair::new();
        let bond_ref = Pubkey::new_unique();

        // The builder's own group on the bond, which the feed lists.
        let (group, _) = get_multicastgroup_pda(&program_id, 9_999);
        let mut accounts = vec![(
            group,
            multicast_group(builder.pubkey(), bond_ref),
            program_id,
        )];
        accounts.extend_from_slice(seeded);
        let (mut banks_client, foundation, recent_blockhash) =
            init_test_with_owned_accounts(program_id, &accounts).await;
        init_globalstate_and_config(&mut banks_client, program_id, &foundation, recent_blockhash)
            .await;
        let (globalstate, _) = get_globalstate_pda(&program_id);
        transfer(
            &mut banks_client,
            &foundation,
            &relayer.pubkey(),
            100_000_000,
        )
        .await;

        let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
        execute_transaction(
            &mut banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::SetFeatureFlags(SetFeatureFlagsArgs {
                feature_flags: FeatureFlag::AllowBondedFeeds.to_mask(),
            }),
            vec![AccountMeta::new(globalstate, false)],
            &foundation,
        )
        .await;

        let (relayer_permission, _) = get_permission_pda(&program_id, &relayer.pubkey());
        let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
        execute_transaction(
            &mut banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::CreatePermission(PermissionCreateArgs {
                user_payer: relayer.pubkey(),
                permissions: permission_flags::BOND_ORACLE,
            }),
            vec![
                AccountMeta::new(relayer_permission, false),
                AccountMeta::new_readonly(globalstate, false),
            ],
            &foundation,
        )
        .await;

        let (mirror, _) = get_bond_mirror_pda(&program_id, &bond_ref);
        let recent_blockhash = wait_for_new_blockhash(&mut banks_client).await;
        execute_transaction_with_extra_accounts(
            &mut banks_client,
            recent_blockhash,
            program_id,
            DoubleZeroInstruction::WriteBondMirror(BondMirrorWriteArgs {
                bond_ref,
                builder: builder.pubkey(),
                tier: TIER,
                committed_rate_bits_per_sec: TIER.max_rate_bits_per_sec(),
                source_slot: 1,
            }),
            vec![
                AccountMeta::new(mirror, false),
                AccountMeta::new_readonly(globalstate, false),
            ],
            &relayer,
            &[AccountMeta::new_readonly(relayer_permission, false)],
        )
        .await;

        let exchange = create_exchange(&mut banks_client, program_id, &foundation).await;
        Setup {
            banks_client,
            program_id,
            foundation,
            builder,
            bond_ref,
            mirror,
            group,
            exchange,
        }
    }

    fn bonded_args(&self, sla_hash: [u8; 32]) -> FeedCreateArgs {
        FeedCreateArgs {
            code: "tokyo1".to_string(),
            name: "Tokyo".to_string(),
            exchange: self.exchange,
            group_count: 1,
            builder: self.builder.pubkey(),
            bond_ref: self.bond_ref,
            spec_id: "top-of-book@v1.0.0".to_string(),
            sla_hash,
            committed_rate_bits_per_sec: TIER.max_rate_bits_per_sec(),
            feed_chain: FeedChain::Unspecified,
        }
    }

    fn bonded_create(&self, sla_hash: [u8; 32]) -> Instruction {
        dzi::feed::create_feed(
            &self.program_id,
            &self.builder.pubkey(),
            &[self.group],
            self.bonded_args(sla_hash),
        )
    }

    fn catalog_create(&self) -> Instruction {
        dzi::feed::create_feed(
            &self.program_id,
            &self.foundation.pubkey(),
            &[self.group],
            FeedCreateArgs {
                code: "tokyo1".to_string(),
                name: "Tokyo".to_string(),
                exchange: self.exchange,
                ..Default::default()
            },
        )
    }

    /// Run `ix` signed by the builder, and return the custom error code, or `None` on success.
    async fn run(&mut self, ix: Instruction) -> Option<u32> {
        let result = process_instructions(&mut self.banks_client, &[ix], &self.builder).await;
        result.err().map(|err| {
            custom_error_code(&err).unwrap_or_else(|| panic!("not a custom error: {err:?}"))
        })
    }

    async fn run_as_foundation(&mut self, ix: Instruction) -> Option<u32> {
        let result = process_instructions(&mut self.banks_client, &[ix], &self.foundation).await;
        result.err().map(|err| {
            custom_error_code(&err).unwrap_or_else(|| panic!("not a custom error: {err:?}"))
        })
    }
}
