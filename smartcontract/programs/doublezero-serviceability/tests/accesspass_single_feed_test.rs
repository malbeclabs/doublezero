//! `AddAccessPassFeed`, `RemoveAccessPassFeed` and `SetAccessPassFeedCaps` change one feed seat on
//! an EdgeSeat access pass, keep every other seat as it is, and set the multicast user cap of the
//! pass to the sum of the seat caps.

use doublezero_serviceability::{
    error::DoubleZeroError,
    instructions::DoubleZeroInstruction,
    pda::{get_accesspass_pda, get_feed_pda},
    processors::{
        accesspass::{
            add_feed::AddAccessPassFeedArgs,
            remove_feed::RemoveAccessPassFeedArgs,
            set::SetAccessPassArgs,
            set_feed_caps::SetAccessPassFeedCapsArgs,
            set_feeds::{FeedSeatConfig, MAX_ACCESS_PASS_FEEDS},
        },
        feed::create::FeedCreateArgs,
    },
    state::accesspass::{AccessPass, AccessPassType, FeedSeat},
};
use solana_program_test::*;
use solana_sdk::{
    account::AccountSharedData,
    instruction::AccountMeta,
    pubkey::Pubkey,
    rent::Rent,
    signature::{Keypair, Signer},
};
use std::net::Ipv4Addr;

mod test_helpers;
use test_helpers::*;

const WINDOW_END: i64 = 4_000_000_000;
const TERMINATES_AT: i64 = 4_100_000_000;

struct Setup {
    ctx: ProgramTestContext,
    program_id: Pubkey,
    globalstate: Pubkey,
    payer: Keypair,
    pass: Pubkey,
    client_ip: Ipv4Addr,
    user_payer: Pubkey,
}

async fn setup() -> Setup {
    let (mut ctx, program_id, globalstate, _) = setup_program_with_globalconfig_context().await;
    let payer = ctx.payer.insecure_clone();
    let client_ip = Ipv4Addr::new(100, 0, 0, 1);
    let user_payer = Pubkey::new_unique();
    let (pass, _) = get_accesspass_pda(&program_id, &client_ip, &user_payer);
    let blockhash = ctx.banks_client.get_latest_blockhash().await.unwrap();
    execute_transaction(
        &mut ctx.banks_client,
        blockhash,
        program_id,
        DoubleZeroInstruction::SetAccessPass(SetAccessPassArgs {
            accesspass_type: AccessPassType::EdgeSeat(vec![]),
            client_ip,
            last_access_epoch: u64::MAX,
            allow_multiple_ip: false,
            max_unicast_users: 1,
            max_public_multicast_users: 4,
            private_group_users: 0,
        }),
        vec![
            AccountMeta::new(pass, false),
            AccountMeta::new(globalstate, false),
            AccountMeta::new(user_payer, false),
        ],
        &payer,
    )
    .await;
    Setup {
        ctx,
        program_id,
        globalstate,
        payer,
        pass,
        client_ip,
        user_payer,
    }
}

impl Setup {
    async fn create_feed(&mut self, code: &str) -> Pubkey {
        let exchange = Pubkey::new_unique();
        let (feed, _) = get_feed_pda(&self.program_id, code, &exchange);
        let groups =
            create_multicast_groups(&mut self.ctx.banks_client, self.program_id, &self.payer, 1)
                .await;
        let blockhash = self.ctx.banks_client.get_latest_blockhash().await.unwrap();
        execute_transaction_with_extra_accounts(
            &mut self.ctx.banks_client,
            blockhash,
            self.program_id,
            DoubleZeroInstruction::CreateFeed(FeedCreateArgs {
                code: code.to_string(),
                name: code.to_string(),
                exchange,
                group_count: 1,
                ..Default::default()
            }),
            vec![
                AccountMeta::new(feed, false),
                AccountMeta::new(self.globalstate, false),
            ],
            &self.payer,
            &[
                vec![feed_name_meta(&self.program_id, code)],
                group_metas(&groups),
            ]
            .concat(),
        )
        .await;
        feed
    }

    async fn add(&mut self, feed: Pubkey, max_users: u8) -> Result<(), BanksClientError> {
        let blockhash = self.ctx.banks_client.get_latest_blockhash().await.unwrap();
        try_execute_transaction(
            &mut self.ctx.banks_client,
            blockhash,
            self.program_id,
            DoubleZeroInstruction::AddAccessPassFeed(AddAccessPassFeedArgs {
                client_ip: self.client_ip,
                user_payer: self.user_payer,
                seat: FeedSeatConfig {
                    max_users,
                    max_future_users: max_users,
                    anniversary_day: 15,
                    window_end: WINDOW_END,
                    terminates_at: TERMINATES_AT,
                },
            }),
            vec![
                AccountMeta::new(self.pass, false),
                AccountMeta::new_readonly(self.globalstate, false),
                AccountMeta::new_readonly(feed, false),
            ],
            &self.payer,
        )
        .await
    }

    async fn remove(&mut self, feed_key: Pubkey) -> Result<(), BanksClientError> {
        let blockhash = self.ctx.banks_client.get_latest_blockhash().await.unwrap();
        try_execute_transaction(
            &mut self.ctx.banks_client,
            blockhash,
            self.program_id,
            DoubleZeroInstruction::RemoveAccessPassFeed(RemoveAccessPassFeedArgs {
                client_ip: self.client_ip,
                user_payer: self.user_payer,
                feed_key,
            }),
            vec![
                AccountMeta::new(self.pass, false),
                AccountMeta::new_readonly(self.globalstate, false),
            ],
            &self.payer,
        )
        .await
    }

    async fn set_caps(
        &mut self,
        feed_key: Pubkey,
        max_users: u8,
        max_future_users: u8,
    ) -> Result<(), BanksClientError> {
        let blockhash = self.ctx.banks_client.get_latest_blockhash().await.unwrap();
        try_execute_transaction(
            &mut self.ctx.banks_client,
            blockhash,
            self.program_id,
            DoubleZeroInstruction::SetAccessPassFeedCaps(SetAccessPassFeedCapsArgs {
                client_ip: self.client_ip,
                user_payer: self.user_payer,
                feed_key,
                max_users,
                max_future_users,
            }),
            vec![
                AccountMeta::new(self.pass, false),
                AccountMeta::new_readonly(self.globalstate, false),
            ],
            &self.payer,
        )
        .await
    }

    async fn read_pass(&mut self) -> AccessPass {
        get_account_data(&mut self.ctx.banks_client, self.pass)
            .await
            .expect("access pass")
            .get_accesspass()
            .unwrap()
    }

    async fn seats(&mut self) -> Vec<FeedSeat> {
        self.read_pass().await.feed_seats().to_vec()
    }

    async fn cap(&mut self) -> u16 {
        self.read_pass().await.max_public_multicast_users
    }

    /// Writes `seats` onto the pass directly, for seats no instruction can write today: a seat
    /// whose window has passed, or one whose Feed account does not exist.
    async fn seed_seats(&mut self, seats: Vec<FeedSeat>) {
        let mut account = self
            .ctx
            .banks_client
            .get_account(self.pass)
            .await
            .unwrap()
            .expect("access pass");
        let mut pass = AccessPass::try_from(&account.data[..]).unwrap();
        pass.accesspass_type = AccessPassType::EdgeSeat(seats);
        account.data = borsh::to_vec(&pass).unwrap();
        account.lamports = Rent::default().minimum_balance(account.data.len());
        self.ctx
            .set_account(&self.pass, &AccountSharedData::from(account));
    }
}

fn seat(feed_key: Pubkey, max_users: u8) -> FeedSeat {
    FeedSeat {
        feed_key,
        max_users,
        max_future_users: max_users,
        current_users: 0,
        anniversary_day: 15,
        window_end: WINDOW_END,
        terminates_at: TERMINATES_AT,
    }
}

/// A seat whose window and term ended long ago, on a feed with no account.
fn ended_seat(current_users: u8) -> FeedSeat {
    FeedSeat {
        feed_key: Pubkey::new_unique(),
        max_users: 2,
        max_future_users: 2,
        current_users,
        anniversary_day: 1,
        window_end: 1,
        terminates_at: 2,
    }
}

#[tokio::test]
async fn test_add_access_pass_feed_adds_one_seat_and_sets_the_cap() {
    let mut s = setup().await;
    let lon = s.create_feed("lon").await;
    let fra = s.create_feed("fra").await;

    s.add(lon, 5).await.unwrap();
    s.add(fra, 3).await.unwrap();
    assert_eq!(s.seats().await, vec![seat(lon, 5), seat(fra, 3)]);
    assert_eq!(s.cap().await, 8);
}

#[tokio::test]
async fn test_add_access_pass_feed_refuses_a_feed_the_pass_holds() {
    let mut s = setup().await;
    let lon = s.create_feed("lon").await;
    let sold = FeedSeat {
        max_future_users: 5,
        window_end: WINDOW_END,
        ..seat(lon, 3)
    };
    s.seed_seats(vec![sold.clone()]).await;

    // A second add would overwrite the caps and dates of the live seat, so it is refused.
    let err = s.add(lon, 4).await.unwrap_err();
    assert_custom_error(&err, DoubleZeroError::FeedAlreadyOnAccessPass);
    assert_eq!(s.seats().await, vec![sold]);
}

#[tokio::test]
async fn test_set_access_pass_feed_caps_keeps_the_dates_and_the_users() {
    let mut s = setup().await;
    let lon = s.create_feed("lon").await;
    let fra = s.create_feed("fra").await;
    let lon_seat = FeedSeat {
        max_future_users: 5,
        current_users: 2,
        anniversary_day: 1,
        window_end: WINDOW_END,
        terminates_at: TERMINATES_AT,
        ..seat(lon, 3)
    };
    s.seed_seats(vec![lon_seat.clone(), seat(fra, 2)]).await;

    s.set_caps(lon, 4, 6).await.unwrap();
    let changed = FeedSeat {
        max_users: 4,
        max_future_users: 6,
        ..lon_seat
    };
    assert_eq!(s.seats().await, vec![changed.clone(), seat(fra, 2)]);
    assert_eq!(s.cap().await, 6);

    // The caps follow the rules of SetAccessPassFeeds, and a refused change writes nothing.
    let err = s.set_caps(lon, 1, 6).await.unwrap_err();
    assert_custom_error(&err, DoubleZeroError::FeedMaxUsersBelowCurrentUsers);
    let err = s.set_caps(lon, 4, 3).await.unwrap_err();
    assert_custom_error(&err, DoubleZeroError::FeedMaxFutureUsersBelowMaxUsers);
    let err = s.set_caps(lon, 0, 6).await.unwrap_err();
    assert_custom_error(&err, DoubleZeroError::FeedMaxUsersZero);
    let err = s.set_caps(Pubkey::new_unique(), 4, 6).await.unwrap_err();
    assert_custom_error(&err, DoubleZeroError::FeedNotOnAccessPass);
    assert_eq!(s.seats().await, vec![changed, seat(fra, 2)]);
    assert_eq!(s.cap().await, 6);
}

#[tokio::test]
async fn test_add_access_pass_feed_does_not_check_other_seats() {
    let mut s = setup().await;
    let fra = s.create_feed("fra").await;
    let ended = ended_seat(1);
    s.seed_seats(vec![ended.clone()]).await;

    // SetAccessPassFeeds would refuse the ended seat if it were resent. A single add never reads
    // it, and keeps it as it is, live count included.
    s.add(fra, 3).await.unwrap();
    assert_eq!(s.seats().await, vec![ended, seat(fra, 3)]);
}

#[tokio::test]
async fn test_add_access_pass_feed_refuses_a_seat_past_the_limit() {
    let mut s = setup().await;
    let fra = s.create_feed("fra").await;
    let full: Vec<FeedSeat> = (0..MAX_ACCESS_PASS_FEEDS).map(|_| ended_seat(0)).collect();
    s.seed_seats(full.clone()).await;

    let err = s.add(fra, 3).await.unwrap_err();
    assert_custom_error(&err, DoubleZeroError::InvalidArgument);
    assert_eq!(s.seats().await, full);
}

#[tokio::test]
async fn test_remove_access_pass_feed_removes_one_seat() {
    let mut s = setup().await;
    let lon = s.create_feed("lon").await;
    let ended = ended_seat(0);
    s.seed_seats(vec![ended.clone(), seat(lon, 5)]).await;

    // The ended seat's feed has no account and its dates have passed. Neither blocks the removal.
    s.remove(ended.feed_key).await.unwrap();
    assert_eq!(s.seats().await, vec![seat(lon, 5)]);
    assert_eq!(s.cap().await, 5);

    let err = s.remove(ended.feed_key).await.unwrap_err();
    assert_custom_error(&err, DoubleZeroError::FeedNotOnAccessPass);
    assert_eq!(s.seats().await, vec![seat(lon, 5)]);
}

#[tokio::test]
async fn test_single_feed_instructions_require_access_pass_admin() {
    let mut s = setup().await;
    let lon = s.create_feed("lon").await;
    s.add(lon, 5).await.unwrap();

    let outsider = Keypair::new();
    transfer(
        &mut s.ctx.banks_client,
        &s.payer,
        &outsider.pubkey(),
        1_000_000_000,
    )
    .await;
    let blockhash = s.ctx.banks_client.get_latest_blockhash().await.unwrap();
    let err = try_execute_transaction(
        &mut s.ctx.banks_client,
        blockhash,
        s.program_id,
        DoubleZeroInstruction::RemoveAccessPassFeed(RemoveAccessPassFeedArgs {
            client_ip: s.client_ip,
            user_payer: s.user_payer,
            feed_key: lon,
        }),
        vec![
            AccountMeta::new(s.pass, false),
            AccountMeta::new_readonly(s.globalstate, false),
        ],
        &outsider,
    )
    .await
    .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::NotAllowed);

    let blockhash = s.ctx.banks_client.get_latest_blockhash().await.unwrap();
    let err = try_execute_transaction(
        &mut s.ctx.banks_client,
        blockhash,
        s.program_id,
        DoubleZeroInstruction::SetAccessPassFeedCaps(SetAccessPassFeedCapsArgs {
            client_ip: s.client_ip,
            user_payer: s.user_payer,
            feed_key: lon,
            max_users: 9,
            max_future_users: 9,
        }),
        vec![
            AccountMeta::new(s.pass, false),
            AccountMeta::new_readonly(s.globalstate, false),
        ],
        &outsider,
    )
    .await
    .unwrap_err();
    assert_custom_error(&err, DoubleZeroError::NotAllowed);
    assert_eq!(s.seats().await, vec![seat(lon, 5)]);
}
