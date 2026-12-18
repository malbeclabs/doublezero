mod contributor_rewards;
mod distribution;
mod journal;
mod monthly_contributor_distribution;
mod monthly_contributor_top_up;
mod program_config;
mod rewards_integration;
mod solana_validator_deposit;

pub use contributor_rewards::*;
pub use distribution::*;
pub use journal::*;
pub use monthly_contributor_distribution::*;
pub use monthly_contributor_top_up::*;
pub use program_config::*;
pub use rewards_integration::*;
pub use solana_validator_deposit::*;

//

use solana_pubkey::Pubkey;

use crate::ID;

pub const SWAP_AUTHORITY_SEED_PREFIX: &[u8] = b"swap_authority";
pub const TOKEN_2Z_PDA_SEED_PREFIX: &[u8] = b"2z_token";
pub const WITHDRAW_SOL_AUTHORITY_SEED_PREFIX: &[u8] = b"withdraw_sol";

pub fn find_2z_token_pda_address(token_owner: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[TOKEN_2Z_PDA_SEED_PREFIX, token_owner.as_ref()], &ID)
}

pub fn checked_2z_token_pda_address(token_owner: &Pubkey, bump_seed: u8) -> Option<Pubkey> {
    Pubkey::create_program_address(
        &[TOKEN_2Z_PDA_SEED_PREFIX, token_owner.as_ref(), &[bump_seed]],
        &ID,
    )
    .ok()
}

pub fn find_swap_authority_address() -> (Pubkey, u8) {
    Pubkey::find_program_address(&[SWAP_AUTHORITY_SEED_PREFIX], &ID)
}

pub fn find_withdraw_sol_authority_address(sol_2z_swap_program_id: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[WITHDRAW_SOL_AUTHORITY_SEED_PREFIX],
        sol_2z_swap_program_id,
    )
}
