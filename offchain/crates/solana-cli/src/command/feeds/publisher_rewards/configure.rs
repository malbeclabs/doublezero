use std::io::Write;

use anyhow::{Context, Result, ensure};
use clap::Args;
use doublezero_cli_core::CliContext;
use doublezero_solana_client_tools::payer::{TransactionOutcome, Wallet};
use doublezero_solana_sdk::{
    feed_subscription::{
        ID,
        instruction::{
            FeedSubscriptionInstructionData, ValidatorOffchainAuthorization,
            account::ConfigureFeedPublisherRewardsAccounts,
        },
        state::find_feed_publisher_rewards_address,
        types::ConfigureFeedPublisherRewardsAuthMessage,
    },
    try_build_instruction,
};
use solana_compute_budget_interface::ComputeBudgetInstruction;
use solana_sdk::{
    instruction::Instruction,
    pubkey::Pubkey,
    signature::{Signature, Signer},
};

use super::rewards_mint_arg::RewardsMintArg;

/*
   # Direct path (the -k signer must be the validator identity)
   doublezero-solana feeds publisher-rewards configure \
       --node-id <PUBKEY> --rewards-token-owner <WALLET> --accept-terms <SHA256> \
       [--rewards-token-mint <MINT|2z|usdc|wsol>] [-k <KEYPAIR>]

   # Offchain path
   doublezero-solana feeds publisher-rewards configure \
       --node-id <PUBKEY> --rewards-token-owner <WALLET> --accept-terms <SHA256> \
       [--rewards-token-mint <MINT|2z|usdc|wsol>] \
       --signature <BASE58> --deadline-slot <ABS>
*/

// Measured against the program at a bump of 255, with headroom: creating the account used 13,540,
// and verifying an offchain signature added 28,444.
const CONFIGURE_COMPUTE_UNITS: u32 = 20_000;
const VERIFY_SIGNATURE_COMPUTE_UNITS: u32 = 40_000;

#[derive(Debug, Args)]
pub struct ConfigureCommand {
    /// Validator identity being configured.
    #[arg(long)]
    node_id: Pubkey,

    /// Mint to be paid in: a base58 pubkey or one of `2z`, `usdc`, `wsol`.
    #[arg(long, default_value = "2z")]
    rewards_token_mint: RewardsMintArg,

    /// Wallet whose associated token account is paid.
    #[arg(long = "rewards-token-owner", value_name = "REWARDS_TOKEN_OWNER")]
    rewards_token_owner_key: Pubkey,

    /// Base58 signature the validator identity made with `solana sign-offchain-message` over the
    /// `prepare-offchain-message` hex. Without it, the `-k` signer must be the validator identity.
    #[arg(long, requires = "deadline_slot")]
    signature: Option<Signature>,

    /// Deadline slot the signed message was prepared with.
    #[arg(long, requires = "signature")]
    deadline_slot: Option<u64>,

    /// Accept the DoubleZero Terms of Use that the command prints, by passing their SHA-256 as
    /// it prints it. Refused when it is not the hash of the terms in effect. Not needed while the
    /// feed subscription program sets no terms.
    #[arg(long, value_name = "SHA256", value_parser = super::parse_terms_sha256)]
    accept_terms: Option<[u8; 32]>,

    #[command(flatten)]
    write_opts: crate::command::WriteVerbOptions,
}

impl ConfigureCommand {
    pub async fn execute(self, ctx: &CliContext, out: &mut impl Write) -> Result<()> {
        ensure!(
            self.node_id != Pubkey::default(),
            "--node-id must not be the default pubkey"
        );
        ensure!(
            self.rewards_token_owner_key != Pubkey::default(),
            "--rewards-token-owner must not be the default pubkey"
        );

        let wallet = crate::command::build_wallet(ctx, self.write_opts)?;
        // The program accepts only the hash in effect, so it comes from the program, not a flag.
        let terms_sha256 = super::try_fetch_program_config(&wallet.connection)
            .await?
            .terms_sha256;
        super::try_accept_terms(out, &terms_sha256, self.accept_terms.as_ref())?;

        let wallet_key = wallet.pubkey();
        let offchain_authorization = try_offchain_authorization(
            &self.node_id,
            &wallet_key,
            self.signature,
            self.deadline_slot,
        )?;
        let is_node_signer = offchain_authorization.is_none();

        let rewards_token_mint_key = self
            .rewards_token_mint
            .try_resolve(&wallet.connection)
            .await?;
        super::try_check_feed_publishers_reward_token(&wallet.connection, &rewards_token_mint_key)
            .await?;

        // Checked here so a stale signature fails with a fix, not with a program error.
        if let Some(authorization) = &offchain_authorization {
            let genesis_hash = wallet
                .connection
                .get_genesis_hash()
                .await
                .context("reading the genesis hash")?;
            try_check_offchain_signature(
                &ConfigureFeedPublisherRewardsAuthMessage {
                    program_id: *ID,
                    genesis_hash: Pubkey::from(genesis_hash.to_bytes()),
                    node_id: self.node_id,
                    rewards_token_owner_key: self.rewards_token_owner_key,
                    rewards_token_mint_key,
                    terms_sha256,
                    deadline_slot: authorization.deadline_slot,
                },
                &Signature::from(authorization.signature),
            )?;
        }

        writeln!(out, "Feed subscription - Configure Feed Publisher Rewards")?;
        writeln!(out, "Node ID:        {}", self.node_id)?;
        writeln!(out, "Rewards owner:  {}", self.rewards_token_owner_key)?;
        writeln!(out, "Rewards mint:   {rewards_token_mint_key}")?;
        writeln!(
            out,
            "Auth path:      {}",
            if is_node_signer { "direct" } else { "offchain" }
        )?;

        let instructions = try_configure_instructions(
            &wallet,
            &self.node_id,
            &rewards_token_mint_key,
            &self.rewards_token_owner_key,
            offchain_authorization,
            terms_sha256,
        )?;
        let transaction = wallet.new_transaction(&instructions).await?;
        let tx_outcome = wallet.send_or_simulate_transaction(&transaction).await?;

        if let TransactionOutcome::Executed(tx_sig) = tx_outcome {
            writeln!(out, "Configured feed publisher rewards: {tx_sig}")?;
            wallet.write_verbose_output(out, &[tx_sig]).await?;
        }

        Ok(())
    }
}

/// The configure instruction and its compute budget.
fn try_configure_instructions(
    wallet: &Wallet,
    node_id: &Pubkey,
    rewards_token_mint_key: &Pubkey,
    rewards_token_owner_key: &Pubkey,
    offchain_authorization: Option<ValidatorOffchainAuthorization>,
    terms_sha256: [u8; 32],
) -> Result<Vec<Instruction>> {
    let is_node_signer = offchain_authorization.is_none();
    // On the direct path a `--fee-payer` funds a new account, so an identity with no SOL can
    // configure. On the offchain path the signer does, or it would sign nothing.
    let payer_key = match &wallet.fee_payer {
        Some(fee_payer) if is_node_signer => fee_payer.pubkey(),
        _ => wallet.pubkey(),
    };
    let configure_ix = try_build_instruction(
        &ID,
        ConfigureFeedPublisherRewardsAccounts::new(
            node_id,
            rewards_token_mint_key,
            &payer_key,
            is_node_signer,
        ),
        &FeedSubscriptionInstructionData::ConfigureFeedPublisherRewards {
            rewards_token_owner_key: *rewards_token_owner_key,
            offchain_authorization,
            terms_sha256,
        },
    )?;

    let feed_publisher_rewards_bump = find_feed_publisher_rewards_address(node_id).1;
    let mut compute_unit_limit =
        CONFIGURE_COMPUTE_UNITS + Wallet::compute_units_for_bump_seed(feed_publisher_rewards_bump);
    if !is_node_signer {
        compute_unit_limit += VERIFY_SIGNATURE_COMPUTE_UNITS;
    }
    let mut instructions = vec![
        configure_ix,
        ComputeBudgetInstruction::set_compute_unit_limit(compute_unit_limit),
    ];
    instructions.extend(wallet.compute_unit_price_ix.clone());
    Ok(instructions)
}

/// Refuse a signature the program would refuse. The message holds every flag and the terms hash
/// in effect, so a signature made before the terms changed fails here.
fn try_check_offchain_signature(
    message: &ConfigureFeedPublisherRewardsAuthMessage,
    signature: &Signature,
) -> Result<()> {
    ensure!(
        message.has_valid_signature(signature),
        "the signature is not the validator identity {}'s signature over the message for these \
         flags and the terms in effect (SHA-256 {}). The terms may have changed since the \
         message was signed. Run `doublezero-solana feeds publisher-rewards \
         prepare-offchain-message` again with the same flags, sign its new hex, then pass the new \
         `--signature` and `--deadline-slot` here",
        message.node_id,
        hex::encode(message.terms_sha256)
    );
    Ok(())
}

/// The authorization the instruction carries. Without one the validator identity signs the
/// transaction, so the signer has to be it.
fn try_offchain_authorization(
    node_id: &Pubkey,
    signer_key: &Pubkey,
    signature: Option<Signature>,
    deadline_slot: Option<u64>,
) -> Result<Option<ValidatorOffchainAuthorization>> {
    match signature.zip(deadline_slot) {
        Some((signature, deadline_slot)) => Ok(Some(ValidatorOffchainAuthorization {
            deadline_slot,
            signature: signature.into(),
        })),
        None => {
            ensure!(
                signer_key == node_id,
                "the signer {signer_key} is not the validator identity {node_id}. Run \
                 `doublezero-solana feeds publisher-rewards prepare-offchain-message`, sign its \
                 hex on the validator host with `solana sign-offchain-message`, then pass \
                 `--signature` and `--deadline-slot` here"
            );
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::{Parser, error::ErrorKind};
    use doublezero_solana_client_tools::rpc::SolanaConnection;
    use solana_sdk::{instruction::AccountMeta, signature::Keypair};

    use super::*;

    #[derive(Debug, Parser)]
    struct TestCli {
        #[command(flatten)]
        cmd: ConfigureCommand,
    }

    #[test]
    fn test_signature_and_deadline_slot_require_each_other() {
        let signature = Keypair::new().sign_message(b"message").to_string();
        for extra in [["--signature", &signature], ["--deadline-slot", "100"]] {
            let mut args = vec![
                "test",
                "--node-id",
                "11111111111111111111111111111111",
                "--rewards-token-owner",
                "11111111111111111111111111111111",
            ];
            args.extend_from_slice(&extra);
            assert_eq!(
                TestCli::try_parse_from(args).unwrap_err().kind(),
                ErrorKind::MissingRequiredArgument
            );
        }
    }

    #[test]
    fn test_offchain_authorization_for_each_path() {
        let node_id = Pubkey::new_unique();
        assert_eq!(
            try_offchain_authorization(&node_id, &node_id, None, None).unwrap(),
            None
        );

        let signer_key = Pubkey::new_unique();
        assert_eq!(
            try_offchain_authorization(&node_id, &signer_key, None, None)
                .unwrap_err()
                .to_string(),
            format!(
                "the signer {signer_key} is not the validator identity {node_id}. Run \
                 `doublezero-solana feeds publisher-rewards prepare-offchain-message`, sign its \
                 hex on the validator host with `solana sign-offchain-message`, then pass \
                 `--signature` and `--deadline-slot` here"
            )
        );

        let signature = Keypair::new().sign_message(b"message");
        assert_eq!(
            try_offchain_authorization(&node_id, &signer_key, Some(signature), Some(42_000))
                .unwrap(),
            Some(ValidatorOffchainAuthorization {
                deadline_slot: 42_000,
                signature: signature.into(),
            })
        );
    }

    #[test]
    fn test_configure_transaction_builds_with_and_without_a_fee_payer() {
        for (is_node_signer, has_fee_payer, fee_payer_funds) in [
            (true, false, false),
            (true, true, true),
            (false, false, false),
            (false, true, false),
        ] {
            let signer = Keypair::new();
            let fee_payer = has_fee_payer.then(Keypair::new);
            let funding_key = match (&fee_payer, fee_payer_funds) {
                (Some(fee_payer), true) => fee_payer.pubkey(),
                _ => signer.pubkey(),
            };
            // On the direct path the signer is the validator identity.
            let node_id = if is_node_signer {
                signer.pubkey()
            } else {
                Pubkey::new_unique()
            };
            let offchain_authorization =
                (!is_node_signer).then_some(ValidatorOffchainAuthorization {
                    deadline_slot: 1,
                    signature: [7; 64],
                });
            let wallet = Wallet {
                connection: SolanaConnection::new("http://localhost:8899".to_owned()),
                signer,
                compute_unit_price_ix: None,
                verbose: false,
                fee_payer,
                dry_run: false,
            };

            let instructions = try_configure_instructions(
                &wallet,
                &node_id,
                &Pubkey::new_unique(),
                &Pubkey::new_unique(),
                offchain_authorization,
                [3; 32],
            )
            .unwrap();

            // Building fails when one of the wallet's keys signs nothing in the transaction.
            wallet
                .try_transaction_size(&instructions)
                .unwrap_or_else(|error| {
                    panic!("direct {is_node_signer}, fee payer {has_fee_payer}: {error:#}")
                });
            assert_eq!(
                instructions[0].accounts[4],
                AccountMeta::new(funding_key, true)
            );
            // The terms hash is the last field of the instruction data.
            assert!(instructions[0].data.ends_with(&[3; 32]));
        }
    }

    #[test]
    fn test_accept_terms_takes_the_hash() {
        let args = [
            "test",
            "--node-id",
            "11111111111111111111111111111111",
            "--rewards-token-owner",
            "11111111111111111111111111111111",
        ];
        assert_eq!(
            TestCli::try_parse_from(args).unwrap().cmd.accept_terms,
            None
        );

        let with = |extra: &[&str]| {
            TestCli::try_parse_from(args.iter().chain(extra).map(ToString::to_string))
        };
        assert_eq!(
            with(&["--accept-terms", &"AB".repeat(32)])
                .unwrap()
                .cmd
                .accept_terms,
            Some([0xab; 32])
        );
        // A bare flag accepts nothing, so a script cannot accept terms it never read.
        assert_eq!(
            with(&["--accept-terms"]).unwrap_err().kind(),
            ErrorKind::InvalidValue
        );
        assert_eq!(
            with(&["--accept-terms", "ab"]).unwrap_err().kind(),
            ErrorKind::ValueValidation
        );
    }

    // What `solana sign-offchain-message` signs: the v0 envelope around the hex.
    fn sign_offchain_message(keypair: &Keypair, hex: &[u8]) -> Signature {
        let mut envelope = b"\xffsolana offchain\x00\x00\x40\x00".to_vec();
        envelope.extend_from_slice(hex);
        keypair.sign_message(&envelope)
    }

    #[test]
    fn test_offchain_signature_without_terms_is_over_the_v2_message() {
        let keypair = Keypair::new();
        let message = ConfigureFeedPublisherRewardsAuthMessage {
            program_id: *ID,
            genesis_hash: Pubkey::new_unique(),
            node_id: keypair.pubkey(),
            rewards_token_owner_key: Pubkey::new_unique(),
            rewards_token_mint_key: Pubkey::new_unique(),
            terms_sha256: [0; 32],
            deadline_slot: 12_345,
        };
        let signature = sign_offchain_message(&keypair, &message.to_signed_hex());
        try_check_offchain_signature(&message, &signature).unwrap();
    }

    #[test]
    fn test_configure_without_terms_sends_the_data_from_before_terms() {
        let signer = Keypair::new();
        let node_id = signer.pubkey();
        let wallet = Wallet {
            connection: SolanaConnection::new("http://localhost:8899".to_owned()),
            signer,
            compute_unit_price_ix: None,
            verbose: false,
            fee_payer: None,
            dry_run: false,
        };
        let rewards_token_owner_key = Pubkey::new_unique();

        let instructions = try_configure_instructions(
            &wallet,
            &node_id,
            &Pubkey::new_unique(),
            &rewards_token_owner_key,
            None,
            [0; 32],
        )
        .unwrap();

        // The data a CLI from before the terms hash sends: the discriminator in the onchain IDL,
        // the owner, and no authorization.
        let mut expected_data = vec![79, 127, 26, 89, 7, 225, 23, 101];
        expected_data.extend_from_slice(rewards_token_owner_key.as_ref());
        expected_data.push(0);
        assert_eq!(instructions[0].data, expected_data);
    }

    #[test]
    fn test_offchain_signature_over_other_terms_is_refused() {
        let keypair = Keypair::new();
        let message = ConfigureFeedPublisherRewardsAuthMessage {
            program_id: *ID,
            genesis_hash: Pubkey::new_unique(),
            node_id: keypair.pubkey(),
            rewards_token_owner_key: Pubkey::new_unique(),
            rewards_token_mint_key: Pubkey::new_unique(),
            terms_sha256: [1; 32],
            deadline_slot: 12_345,
        };
        let signature = sign_offchain_message(&keypair, &message.to_signed_hex());
        try_check_offchain_signature(&message, &signature).unwrap();

        // The admin set new terms after the validator signed.
        let new_terms = ConfigureFeedPublisherRewardsAuthMessage {
            terms_sha256: [2; 32],
            ..message
        };
        let error = try_check_offchain_signature(&new_terms, &signature)
            .unwrap_err()
            .to_string();
        assert!(error.contains(&format!("(SHA-256 {})", "02".repeat(32))));
        assert!(error.contains("prepare-offchain-message` again"));
    }
}
