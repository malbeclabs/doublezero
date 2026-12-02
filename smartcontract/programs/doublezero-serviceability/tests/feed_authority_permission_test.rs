//! The feed authority's access-pass rules after it moves to a Permission account
//! (malbeclabs/doublezero#4092).
//!
//! The feed authority may only change or close passes it owns, and it may add or remove a group on
//! a pass whose `user_payer` differs from the one in the instruction. These tests set up the
//! signer as it is after the migration: it holds `ACCESS_PASS_ADMIN | FEED_AUTHORITY` through its
//! Permission account, `feed_authority_pk` does not name it, and strict mode is on. Keyed on
//! `feed_authority_pk` alone, every ownership check below would pass.
//!
//! A foundation member holding the same flags is not limited to its own passes: the rollout grants
//! `FEED_AUTHORITY` to every foundation member, and they were never limited before.

use doublezero_serviceability::{
    error::DoubleZeroError,
    instructions::*,
    pda::*,
    processors::{
        accesspass::{
            add_feed::AddAccessPassFeedArgs,
            close::CloseAccessPassArgs,
            remove_feed::RemoveAccessPassFeedArgs,
            set::SetAccessPassArgs,
            set_feed_caps::SetAccessPassFeedCapsArgs,
            set_feeds::{FeedSeatConfig, SetAccessPassFeedsArgs},
            set_flags::SetAccessPassFlagsArgs,
        },
        allowlist::foundation::add::AddFoundationAllowlistArgs,
        globalstate::setfeatureflags::SetFeatureFlagsArgs,
        multicastgroup::{
            allowlist::subscriber::{
                add::AddMulticastGroupSubAllowlistArgs,
                remove::RemoveMulticastGroupSubAllowlistArgs,
            },
            create::MulticastGroupCreateArgs,
        },
        permission::create::PermissionCreateArgs,
    },
    resource::ResourceType,
    state::{accesspass::AccessPassType, feature_flags::FeatureFlag, permission::permission_flags},
};
use solana_program_test::*;
use solana_sdk::{instruction::AccountMeta, pubkey::Pubkey, signature::Keypair, signer::Signer};
use std::net::Ipv4Addr;

mod test_helpers;
use test_helpers::*;

struct Setup {
    banks_client: BanksClient,
    program_id: Pubkey,
    globalstate: Pubkey,
    mgroup: Pubkey,
    oracle: Keypair,
    oracle_permission: Pubkey,
    /// A foundation member holding the oracle's flags through its Permission account.
    foundation: Keypair,
    foundation_permission: Pubkey,
    /// A pass the foundation payer created and owns.
    foreign_pass: Pubkey,
    foreign_ip: Ipv4Addr,
    foreign_user_payer: Pubkey,
    /// A pass the oracle created and owns.
    own_pass: Pubkey,
    own_ip: Ipv4Addr,
    own_user_payer: Pubkey,
}

async fn setup() -> Setup {
    let (mut banks_client, program_id, payer, recent_blockhash) = init_test().await;
    let (globalstate, _) = get_globalstate_pda(&program_id);
    init_globalstate_and_config(&mut banks_client, program_id, &payer, recent_blockhash).await;

    let gs = get_account_data(&mut banks_client, globalstate)
        .await
        .expect("globalstate")
        .get_global_state()
        .unwrap();
    assert_eq!(gs.feed_authority_pk, Pubkey::default());

    let (mgroup, _) = get_multicastgroup_pda(&program_id, gs.account_index + 1);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreateMulticastGroup(MulticastGroupCreateArgs {
            code: "feedperm".to_string(),
            max_bandwidth: 1_000_000_000,
            owner: payer.pubkey(),
            use_onchain_allocation: true,
            bond_ref: Pubkey::default(),
        }),
        vec![
            AccountMeta::new(mgroup, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(
                get_resource_extension_pda(&program_id, ResourceType::MulticastGroupBlock).0,
                false,
            ),
        ],
        &payer,
    )
    .await;

    // The oracle as it is after the migration: no legacy key, only a Permission account.
    let oracle = Keypair::new();
    transfer(&mut banks_client, &payer, &oracle.pubkey(), 10_000_000_000).await;
    let (oracle_permission, _) = get_permission_pda(&program_id, &oracle.pubkey());
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreatePermission(PermissionCreateArgs {
            user_payer: oracle.pubkey(),
            permissions: permission_flags::ACCESS_PASS_ADMIN | permission_flags::FEED_AUTHORITY,
        }),
        vec![
            AccountMeta::new(oracle_permission, false),
            AccountMeta::new_readonly(globalstate, false),
        ],
        &payer,
    )
    .await;

    // A foundation member provisioned as the rollout does: on foundation_allowlist, with
    // FEED_AUTHORITY granted for the feed gap the audit reports.
    let foundation = Keypair::new();
    transfer(
        &mut banks_client,
        &payer,
        &foundation.pubkey(),
        10_000_000_000,
    )
    .await;
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::AddFoundationAllowlist(AddFoundationAllowlistArgs {
            pubkey: foundation.pubkey(),
        }),
        vec![AccountMeta::new(globalstate, false)],
        &payer,
    )
    .await;
    let (foundation_permission, _) = get_permission_pda(&program_id, &foundation.pubkey());
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::CreatePermission(PermissionCreateArgs {
            user_payer: foundation.pubkey(),
            permissions: permission_flags::ACCESS_PASS_ADMIN | permission_flags::FEED_AUTHORITY,
        }),
        vec![
            AccountMeta::new(foundation_permission, false),
            AccountMeta::new_readonly(globalstate, false),
        ],
        &payer,
    )
    .await;

    let foreign_ip = Ipv4Addr::new(100, 0, 0, 30);
    let foreign_user_payer = payer.pubkey();
    let (foreign_pass, _) = get_accesspass_pda(&program_id, &foreign_ip, &foreign_user_payer);
    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        set_access_pass(foreign_ip),
        vec![
            AccountMeta::new(foreign_pass, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(foreign_user_payer, false),
        ],
        &payer,
    )
    .await;

    let own_ip = Ipv4Addr::new(100, 0, 0, 31);
    let own_user_payer = Pubkey::new_unique();
    let (own_pass, _) = get_accesspass_pda(&program_id, &own_ip, &own_user_payer);
    try_execute_transaction_with_extra_accounts(
        &mut banks_client,
        recent_blockhash,
        program_id,
        set_access_pass(own_ip),
        vec![
            AccountMeta::new(own_pass, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(own_user_payer, false),
        ],
        &oracle,
        &[AccountMeta::new_readonly(oracle_permission, false)],
    )
    .await
    .expect("the oracle creates its own pass");

    execute_transaction(
        &mut banks_client,
        recent_blockhash,
        program_id,
        DoubleZeroInstruction::SetFeatureFlags(SetFeatureFlagsArgs {
            feature_flags: FeatureFlag::RequirePermissionAccounts.to_mask(),
        }),
        vec![AccountMeta::new(globalstate, false)],
        &payer,
    )
    .await;

    Setup {
        banks_client,
        program_id,
        globalstate,
        mgroup,
        oracle,
        oracle_permission,
        foundation,
        foundation_permission,
        foreign_pass,
        foreign_ip,
        foreign_user_payer,
        own_pass,
        own_ip,
        own_user_payer,
    }
}

fn set_access_pass(client_ip: Ipv4Addr) -> DoubleZeroInstruction {
    set_access_pass_until(client_ip, 9999)
}

fn set_access_pass_until(client_ip: Ipv4Addr, last_access_epoch: u64) -> DoubleZeroInstruction {
    DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
        accesspass_type: AccessPassType::Prepaid,
        client_ip,
        last_access_epoch,
        allow_multiple_ip: false,
        max_unicast_users: 1,
        max_public_multicast_users: 1,
        private_group_users: 0,
    })
}

fn lock_flags() -> DoubleZeroInstruction {
    DoubleZeroInstruction::SetAccessPassFlags(SetAccessPassFlagsArgs {
        allow_multiple_ip: None,
        dzf_locked: Some(true),
    })
}

impl Setup {
    /// Runs `instruction` signed by the oracle, with its Permission account appended.
    async fn as_oracle(
        &mut self,
        instruction: DoubleZeroInstruction,
        accounts: Vec<AccountMeta>,
    ) -> Result<(), BanksClientError> {
        let blockhash = self.banks_client.get_latest_blockhash().await.unwrap();
        try_execute_transaction_with_extra_accounts(
            &mut self.banks_client,
            blockhash,
            self.program_id,
            instruction,
            accounts,
            &self.oracle,
            &[AccountMeta::new_readonly(self.oracle_permission, false)],
        )
        .await
    }

    /// Runs `instruction` signed by the foundation member, with its Permission account appended.
    async fn as_foundation(
        &mut self,
        instruction: DoubleZeroInstruction,
        accounts: Vec<AccountMeta>,
    ) -> Result<(), BanksClientError> {
        let blockhash = self.banks_client.get_latest_blockhash().await.unwrap();
        try_execute_transaction_with_extra_accounts(
            &mut self.banks_client,
            blockhash,
            self.program_id,
            instruction,
            accounts,
            &self.foundation,
            &[AccountMeta::new_readonly(self.foundation_permission, false)],
        )
        .await
    }

    async fn last_access_epoch(&mut self, pass: Pubkey) -> u64 {
        get_account_data(&mut self.banks_client, pass)
            .await
            .expect("access pass")
            .get_accesspass()
            .unwrap()
            .last_access_epoch
    }

    async fn sub_allowlist(&mut self, pass: Pubkey) -> Vec<Pubkey> {
        get_account_data(&mut self.banks_client, pass)
            .await
            .expect("access pass")
            .get_accesspass()
            .unwrap()
            .mgroup_sub_allowlist
    }
}

#[tokio::test]
async fn test_feed_authority_permission_cannot_change_a_pass_it_does_not_own() {
    let mut s = setup().await;
    let (pass, gs, ip, user_payer) = (
        s.foreign_pass,
        s.globalstate,
        s.foreign_ip,
        s.foreign_user_payer,
    );

    let err = s
        .as_oracle(
            lock_flags(),
            vec![
                AccountMeta::new(pass, false),
                AccountMeta::new_readonly(gs, false),
            ],
        )
        .await
        .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::NotAllowed);

    let err = s
        .as_oracle(
            set_access_pass(ip),
            vec![
                AccountMeta::new(pass, false),
                AccountMeta::new(gs, false),
                AccountMeta::new(user_payer, false),
            ],
        )
        .await
        .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::NotAllowed);

    let mgroup = s.mgroup;
    let err = s
        .as_oracle(
            DoubleZeroInstruction::AddMulticastGroupSubAllowlist(
                AddMulticastGroupSubAllowlistArgs {
                    client_ip: ip,
                    user_payer,
                },
            ),
            vec![
                AccountMeta::new(mgroup, false),
                AccountMeta::new(pass, false),
                AccountMeta::new(gs, false),
            ],
        )
        .await
        .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::NotAllowed);

    let err = s
        .as_oracle(
            DoubleZeroInstruction::ClosePrepaidAccessPass(CloseAccessPassArgs {}),
            vec![AccountMeta::new(pass, false), AccountMeta::new(gs, false)],
        )
        .await
        .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::NotAllowed);

    let ap = get_account_data(&mut s.banks_client, pass)
        .await
        .expect("the pass is not closed")
        .get_accesspass()
        .unwrap();
    assert!(!ap.dzf_locked());
    assert!(ap.mgroup_sub_allowlist.is_empty());
}

/// Positive control for the test above: the same signer, on a pass it owns, gets through every
/// instruction, so the rejections come from the ownership check and not from `authorize()`. It also
/// keeps the feed authority's leave to name a different `user_payer` on the subscriber allowlist.
#[tokio::test]
async fn test_feed_authority_permission_keeps_its_rights_on_its_own_pass() {
    let mut s = setup().await;
    let (pass, gs, ip, mgroup) = (s.own_pass, s.globalstate, s.own_ip, s.mgroup);
    let other_user_payer = Pubkey::new_unique();
    assert_ne!(other_user_payer, s.own_user_payer);

    s.as_oracle(
        lock_flags(),
        vec![
            AccountMeta::new(pass, false),
            AccountMeta::new_readonly(gs, false),
        ],
    )
    .await
    .expect("the oracle locks its own pass");

    let user_payer = s.own_user_payer;
    s.as_oracle(
        set_access_pass_until(ip, 12_345),
        vec![
            AccountMeta::new(pass, false),
            AccountMeta::new(gs, false),
            AccountMeta::new(user_payer, false),
        ],
    )
    .await
    .expect("the oracle updates its own pass");
    assert_eq!(s.last_access_epoch(pass).await, 12_345);

    s.as_oracle(
        DoubleZeroInstruction::AddMulticastGroupSubAllowlist(AddMulticastGroupSubAllowlistArgs {
            client_ip: ip,
            user_payer: other_user_payer,
        }),
        vec![
            AccountMeta::new(mgroup, false),
            AccountMeta::new(pass, false),
            AccountMeta::new(gs, false),
        ],
    )
    .await
    .expect("the feed authority may name another user_payer");
    assert_eq!(s.sub_allowlist(pass).await, vec![mgroup]);

    s.as_oracle(
        DoubleZeroInstruction::RemoveMulticastGroupSubAllowlist(
            RemoveMulticastGroupSubAllowlistArgs {
                client_ip: ip,
                user_payer: other_user_payer,
            },
        ),
        vec![
            AccountMeta::new(mgroup, false),
            AccountMeta::new(pass, false),
            AccountMeta::new(gs, false),
        ],
    )
    .await
    .expect("the feed authority may name another user_payer");
    assert!(s.sub_allowlist(pass).await.is_empty());

    s.as_oracle(
        DoubleZeroInstruction::ClosePrepaidAccessPass(CloseAccessPassArgs {}),
        vec![AccountMeta::new(pass, false), AccountMeta::new(gs, false)],
    )
    .await
    .expect("the oracle closes its own pass");
    assert!(account_is_closed(&mut s.banks_client, pass).await);
}

/// A foundation member holding `ACCESS_PASS_ADMIN | FEED_AUTHORITY` through its Permission account
/// acts on a pass it does not own, as it could before the rollout granted it `FEED_AUTHORITY`.
#[tokio::test]
async fn test_feed_authority_permission_does_not_limit_a_foundation_member() {
    let mut s = setup().await;
    let (pass, gs, ip, user_payer, mgroup) = (
        s.foreign_pass,
        s.globalstate,
        s.foreign_ip,
        s.foreign_user_payer,
        s.mgroup,
    );

    s.as_foundation(
        lock_flags(),
        vec![
            AccountMeta::new(pass, false),
            AccountMeta::new_readonly(gs, false),
        ],
    )
    .await
    .expect("a foundation member locks a pass it does not own");

    s.as_foundation(
        set_access_pass_until(ip, 12_345),
        vec![
            AccountMeta::new(pass, false),
            AccountMeta::new(gs, false),
            AccountMeta::new(user_payer, false),
        ],
    )
    .await
    .expect("a foundation member updates a pass it does not own");
    assert_eq!(s.last_access_epoch(pass).await, 12_345);

    s.as_foundation(
        DoubleZeroInstruction::AddMulticastGroupSubAllowlist(AddMulticastGroupSubAllowlistArgs {
            client_ip: ip,
            user_payer,
        }),
        vec![
            AccountMeta::new(mgroup, false),
            AccountMeta::new(pass, false),
            AccountMeta::new(gs, false),
        ],
    )
    .await
    .expect("a foundation member adds a group to a pass it does not own");
    assert_eq!(s.sub_allowlist(pass).await, vec![mgroup]);

    s.as_foundation(
        DoubleZeroInstruction::ClosePrepaidAccessPass(CloseAccessPassArgs {}),
        vec![AccountMeta::new(pass, false), AccountMeta::new(gs, false)],
    )
    .await
    .expect("a foundation member closes a pass it does not own");
    assert!(account_is_closed(&mut s.banks_client, pass).await);
}

/// The four instructions that change feed seats. A Prepaid pass carries no seats, so an
/// instruction that gets past the ownership check stops at the EdgeSeat check instead.
fn feed_seat_instructions(
    pass: Pubkey,
    gs: Pubkey,
    client_ip: Ipv4Addr,
    user_payer: Pubkey,
) -> Vec<(DoubleZeroInstruction, Vec<AccountMeta>)> {
    let seat = FeedSeatConfig {
        max_users: 1,
        max_future_users: 1,
        anniversary_day: 1,
        window_end: 4_000_000_000,
        terminates_at: 4_100_000_000,
    };
    vec![
        (
            DoubleZeroInstruction::SetAccessPassFeeds(SetAccessPassFeedsArgs {
                client_ip,
                user_payer,
                feeds: vec![],
            }),
            vec![
                AccountMeta::new(pass, false),
                AccountMeta::new_readonly(gs, false),
            ],
        ),
        (
            DoubleZeroInstruction::AddAccessPassFeed(AddAccessPassFeedArgs {
                client_ip,
                user_payer,
                seat,
            }),
            vec![
                AccountMeta::new(pass, false),
                AccountMeta::new_readonly(gs, false),
                AccountMeta::new_readonly(Pubkey::new_unique(), false),
            ],
        ),
        (
            DoubleZeroInstruction::RemoveAccessPassFeed(RemoveAccessPassFeedArgs {
                client_ip,
                user_payer,
                feed_key: Pubkey::new_unique(),
            }),
            vec![
                AccountMeta::new(pass, false),
                AccountMeta::new_readonly(gs, false),
            ],
        ),
        (
            DoubleZeroInstruction::SetAccessPassFeedCaps(SetAccessPassFeedCapsArgs {
                client_ip,
                user_payer,
                feed_key: Pubkey::new_unique(),
                max_users: 1,
                max_future_users: 1,
            }),
            vec![
                AccountMeta::new(pass, false),
                AccountMeta::new_readonly(gs, false),
            ],
        ),
    ]
}

/// The feed authority changes the feed seats only of the passes it owns, as with the other pass
/// instructions.
#[tokio::test]
async fn test_feed_authority_permission_changes_feed_seats_only_on_its_own_passes() {
    let mut s = setup().await;

    let foreign = feed_seat_instructions(
        s.foreign_pass,
        s.globalstate,
        s.foreign_ip,
        s.foreign_user_payer,
    );
    for (instruction, accounts) in foreign {
        let err = s.as_oracle(instruction, accounts).await.unwrap_err();
        assert_custom_error(&err, DoubleZeroError::NotAllowed);
    }

    let own = feed_seat_instructions(s.own_pass, s.globalstate, s.own_ip, s.own_user_payer);
    for (instruction, accounts) in own {
        let err = s.as_oracle(instruction, accounts).await.unwrap_err();
        assert_custom_error(&err, DoubleZeroError::InvalidArgument);
    }

    // A foundation member is not limited to its own passes.
    let foreign = feed_seat_instructions(
        s.foreign_pass,
        s.globalstate,
        s.foreign_ip,
        s.foreign_user_payer,
    );
    for (instruction, accounts) in foreign {
        let err = s.as_foundation(instruction, accounts).await.unwrap_err();
        assert_custom_error(&err, DoubleZeroError::InvalidArgument);
    }
}
