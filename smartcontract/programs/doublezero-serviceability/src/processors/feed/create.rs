use crate::{
    authorize::{authorize, FEED_ADMIN_FLAGS},
    error::{DoubleZeroError, Validate},
    pda::get_feed_pda,
    processors::{
        bond_mirror::split_bond_mirror,
        feed::{
            add_feed_to_groups, check_feed_name_free, check_groups_on_bond, claim_feed_name,
            group_keys, next_group_accounts, split_feed_name_index,
        },
    },
    seeds::{SEED_FEED, SEED_PREFIX},
    serializer::{try_acc_create, try_acc_write},
    state::{
        accounttype::AccountType,
        bond_mirror::{stream_code_hash, BondMirror},
        exchange::{Exchange, ExchangeStatus},
        feature_flags::{is_feature_enabled, FeatureFlag},
        feed::{Feed, FeedChain, FeedStatus},
        globalstate::GlobalState,
    },
};
use borsh::BorshSerialize;
use borsh_incremental::BorshDeserializeIncremental;
use doublezero_program_common::validate_account_code;
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    msg,
    program_error::ProgramError,
    pubkey::Pubkey,
};

/// Maximum `name` length, matching the Exchange/Location `name` cap.
pub const MAX_FEED_NAME_LEN: usize = 64;
/// Maximum number of multicast groups in a feed. A feed's whole group set joins in one
/// `SubscribeFeed` transaction, so this is bounded by transaction capacity.
pub const MAX_FEED_GROUPS: usize = 20;
/// Maximum `spec_id` length. Holds `<spec>@<version>` for any name `edge-feed-spec` publishes.
pub const MAX_FEED_SPEC_ID_LEN: usize = 64;
/// Maximum number of feeds one bond backs, all on one stream, one per metro.
pub const MAX_FEEDS_PER_BOND: u8 = 64;

#[derive(BorshSerialize, BorshDeserializeIncremental, PartialEq, Debug, Clone, Default)]
pub struct FeedCreateArgs {
    pub code: String,
    pub name: String,
    /// The metro (exchange) this feed serves; part of the PDA seed.
    pub exchange: Pubkey,
    /// The number of multicast groups the feed lists. Their accounts follow the system program.
    pub group_count: u8,

    // RFC-29 tail. The defaults below describe a catalog feed.
    /// The builder deploying this feed. Zero creates a catalog feed with no builder, the pre-RFC-29
    /// behavior. Any other value makes this a bonded feed.
    #[incremental(default = Pubkey::default())]
    pub builder: Pubkey,
    /// The `BuilderBond` PDA on Solana holding this feed's bond.
    #[incremental(default = Pubkey::default())]
    pub bond_ref: Pubkey,
    /// The `edge-feed-spec` wire format, as `<spec>@<version>`.
    #[incremental(default = String::new())]
    pub spec_id: String,
    /// SHA-256 of the declared service level. All zeros declares none, which a bonded feed may.
    #[incremental(default = [0u8; 32])]
    pub sla_hash: [u8; 32],
    /// Committed rate in bits per second, `u64::MAX` for the unmetered tier.
    #[incremental(default = 0)]
    pub committed_rate_bits_per_sec: u64,
    #[incremental(default = FeedChain::Unspecified)]
    pub feed_chain: FeedChain,
}

pub fn process_create_feed(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    value: &FeedCreateArgs,
) -> ProgramResult {
    let accounts_iter = &mut accounts.iter();

    let feed_account = next_account_info(accounts_iter)?;
    let globalstate_account = next_account_info(accounts_iter)?;
    let payer_account = next_account_info(accounts_iter)?;
    let system_program = next_account_info(accounts_iter)?;
    let group_accounts = next_group_accounts(accounts_iter, value.group_count)?;
    let groups = group_keys(&group_accounts);

    // The tail holds the bond's BondMirror, the payer's Permission account, both, or neither.
    // `value` rather than a `Feed` here, because this is describing a feed that does not exist yet.
    let (bond_mirror_account, rest) = split_bond_mirror(
        program_id,
        (value.builder != Pubkey::default()).then_some(&value.bond_ref),
        accounts_iter,
    );
    // The Index account of the feed's name, which the feed claims. Optional for older clients.
    let (name_index_account, rest) = split_feed_name_index(program_id, &value.name, rest)?;
    // The Exchange account of a bonded feed, which the create checks. A catalog create keeps its
    // whole tail for `authorize`, as before: its exchange is not checked, and an account at the
    // exchange address may be the payer's Permission account.
    let (exchange_account, authorize_candidates) = if value.builder == Pubkey::default() {
        (None, rest)
    } else {
        split_feed_exchange(&value.exchange, rest)?
    };

    assert!(payer_account.is_signer, "Payer must be a signer");
    assert_eq!(
        globalstate_account.owner, program_id,
        "Invalid GlobalState Account Owner"
    );
    assert!(feed_account.is_writable, "PDA Account is not writable");

    // Two things admit this call: a builder's own bond, or the catalog permission. The bond goes
    // first, because RFC-29's claim is that a bond rather than an admin is what lets a builder
    // deploy. The catalog path below is untouched, so an admin creating a feed on a builder's
    // behalf works exactly as it did.
    let globalstate = GlobalState::load(program_id, globalstate_account)?;
    if bond_authorizes(
        program_id,
        payer_account.key,
        value,
        bond_mirror_account,
        globalstate.feature_flags,
    ) {
        // The bond admits a builder's own feed, and a seat on it joins every group it lists, so
        // the builder may list only its own groups. An admin creating a feed on a builder's
        // behalf takes the catalog path below and is not held to this.
        check_groups_on_bond(
            program_id,
            payer_account.key,
            &value.bond_ref,
            &groups,
            &group_accounts,
        )?;
        // The account is optional only for the clients from before feeds claimed their names, and
        // none of them sends a builder's create. A builder that left it off would take a name with
        // no claim, and a later feed could take the same name.
        if name_index_account.is_none() {
            msg!(
                "A builder's CreateFeed must pass the Index account of the name {:?}",
                value.name
            );
            return Err(DoubleZeroError::FeedNameClaimMissing.into());
        }
    } else {
        // Authorize before any input validation or existence probing so an unauthorized caller gets
        // NotAllowed rather than being able to trip validation errors or probe whether a feed exists.
        // Catalog admin: FEED_AUTHORITY (Permission PDA) or FOUNDATION.
        authorize(
            program_id,
            &mut authorize_candidates.into_iter(),
            payer_account.key,
            &globalstate,
            FEED_ADMIN_FLAGS,
        )?;
    }

    validate_feed_name(&value.name)?;
    validate_feed_groups(&groups)?;
    validate_feed_bond_terms(value, globalstate.feature_flags)?;
    let mut claimed_mirror = if value.builder == Pubkey::default() {
        None
    } else {
        let mirror_account = bond_mirror_account.ok_or(DoubleZeroError::BondMirrorMissing)?;
        let mirror = verify_bond_covers_rate(program_id, mirror_account, value)?;
        Some((mirror_account, mirror))
    };
    // Every feed is scoped to a real metro; there is no metro-agnostic feed.
    if value.exchange == Pubkey::default() {
        msg!("Feed exchange must be a real metro, not the default pubkey");
        return Err(DoubleZeroError::InvalidArgument.into());
    }
    // A bonded feed takes one of its bond's feed slots for good, so its exchange must be real.
    if value.builder != Pubkey::default() {
        check_feed_exchange(program_id, &value.exchange, exchange_account)?;
    }

    let code =
        validate_account_code(&value.code).map_err(|_| DoubleZeroError::InvalidAccountCode)?;

    let (expected_pda, bump_seed) = get_feed_pda(program_id, &code, &value.exchange);
    assert_eq!(feed_account.key, &expected_pda, "Invalid Feed PubKey");

    if !feed_account.data_is_empty() {
        return Err(ProgramError::AccountAlreadyInitialized);
    }
    if let Some((_, mirror)) = claimed_mirror.as_mut() {
        claim_bond(mirror, feed_account.key, &code)?;
    }
    let name_claim = name_index_account
        .map(|account| {
            check_feed_name_free(program_id, account, &value.name).map(|bump| (account, bump))
        })
        .transpose()?;

    let feed = Feed {
        account_type: AccountType::Feed,
        owner: *payer_account.key,
        bump_seed,
        code: code.clone(),
        name: value.name.clone(),
        exchange: value.exchange,
        groups,
        builder: value.builder,
        bond_ref: value.bond_ref,
        spec_id: value.spec_id.clone(),
        sla_hash: value.sla_hash,
        committed_rate_bits_per_sec: value.committed_rate_bits_per_sec,
        // Sellable on creation. For a bonded feed, the bond that admitted this create is the
        // admission: no verdict follows, so nobody has to come back and activate it.
        status: FeedStatus::Active,
        halted_by: Pubkey::default(),
        retires_at: 0,
        feed_chain: value.feed_chain,
    };

    try_acc_create(
        &feed,
        feed_account,
        payer_account,
        system_program,
        program_id,
        &[
            SEED_PREFIX,
            SEED_FEED,
            code.as_bytes(),
            value.exchange.as_ref(),
            &[bump_seed],
        ],
    )?;

    if let Some((name_index_account, name_bump_seed)) = name_claim {
        claim_feed_name(
            program_id,
            name_index_account,
            feed_account.key,
            payer_account,
            system_program,
            &value.name,
            name_bump_seed,
        )?;
    }
    add_feed_to_groups(program_id, &group_accounts, payer_account, accounts)?;

    // Count this feed on the bond. The feed account is created first, so a failure anywhere
    // above leaves the bond as it was and the builder can retry.
    if let Some((mirror_account, mirror)) = claimed_mirror {
        try_acc_write(&mirror, mirror_account, payer_account, accounts)?;
    }

    msg!("Created feed: {} @ {}", code, value.exchange);

    Ok(())
}

/// Find the account at `exchange` in `tail`, and return it with the rest of `tail`.
///
/// The account is found by its address rather than its place. A client sends it after the
/// Permission account, where a program from before this check ignores it. It is taken out of the
/// rest so an admin's bonded create still gives `authorize` the Permission account. A second copy
/// is refused.
fn split_feed_exchange<'a, 'b: 'a>(
    exchange: &Pubkey,
    tail: Vec<&'a AccountInfo<'b>>,
) -> Result<(Option<&'a AccountInfo<'b>>, Vec<&'a AccountInfo<'b>>), ProgramError> {
    let (found, rest): (Vec<_>, Vec<_>) = tail
        .into_iter()
        .partition(|account| account.key == exchange);
    if found.len() > 1 {
        msg!(
            "Pass the Exchange account {} once, not {} times",
            exchange,
            found.len()
        );
        return Err(DoubleZeroError::InvalidArgument.into());
    }
    Ok((found.into_iter().next(), rest))
}

/// Refuse a bonded feed whose exchange is not an activated Exchange account of this program.
fn check_feed_exchange(
    program_id: &Pubkey,
    exchange: &Pubkey,
    exchange_account: Option<&AccountInfo>,
) -> Result<(), DoubleZeroError> {
    let Some(account) = exchange_account else {
        msg!("A bonded feed must pass its Exchange account {}", exchange);
        return Err(DoubleZeroError::FeedExchangeInvalid);
    };
    // Read the account type first. A full decode of another account type can read a length from
    // its bytes and stop the program before it finds the wrong type.
    let is_exchange = account.owner == program_id
        && account.try_borrow_data().is_ok_and(|data| {
            data.first().copied().map(AccountType::from) == Some(AccountType::Exchange)
        });
    let exchange_state = if is_exchange {
        Exchange::try_from(account).ok()
    } else {
        None
    };
    let Some(exchange_state) = exchange_state else {
        msg!("Account {} is not an Exchange", exchange);
        return Err(DoubleZeroError::FeedExchangeInvalid);
    };
    if exchange_state.status != ExchangeStatus::Activated {
        msg!(
            "Exchange {} is {}; a bonded feed needs an activated exchange",
            exchange,
            exchange_state.status
        );
        return Err(DoubleZeroError::FeedExchangeInvalid);
    }
    Ok(())
}

/// Whether a bond, rather than a catalog permission, admits this create.
///
/// Reads the mirror rather than trusting that one is there, and leaves only the tier question to
/// `verify_bond_covers_rate` below. That split is what lets a builder whose bond is too small be
/// told which, while a caller with no claim on any bond falls through to the permission check and
/// sees `NotAllowed`.
///
/// Every check here is on what the ledger holds. `builder` and `bond_ref` are both caller-supplied
/// arguments, and an earlier version of this gate took them at their word: it admitted anyone who
/// named themselves `builder` and attached the empty account that any `bond_ref` derives.
///
/// `&value.builder == payer` is the load-bearing line. `builder` is a caller-supplied argument, so
/// without it one builder's bond creates another builder's feed.
///
/// The feature-flag check is redundant today: `validate_feed_bond_terms` refuses any create
/// naming a builder while `allow-bonded-feeds` is clear, so dropping it here changes no outcome.
/// It stays because an authorization decision that is safe only because of a validation running
/// later is a trap for whoever edits either one next.
fn bond_authorizes(
    program_id: &Pubkey,
    payer: &Pubkey,
    value: &FeedCreateArgs,
    bond_mirror_account: Option<&AccountInfo>,
    feature_flags: u128,
) -> bool {
    if !is_feature_enabled(feature_flags, FeatureFlag::AllowBondedFeeds)
        || value.builder == Pubkey::default()
        || &value.builder != payer
    {
        return false;
    }

    // An account at the right address is not a mirror. The address is derived from `bond_ref`,
    // which is a caller-supplied argument, so anyone can name a bond nobody posted and attach the
    // empty account its seeds derive. Reading it is what makes this a bond rather than an
    // assertion that one exists.
    let Some(account) = bond_mirror_account else {
        return false;
    };
    if account.data_is_empty() || account.owner != program_id {
        return false;
    }
    let Ok(mirror) = BondMirror::try_from(account) else {
        return false;
    };
    if mirror.validate().is_err() {
        return false;
    }

    // The builder the mirror records, not the one the caller claimed. `value.builder` is an
    // argument; this is what the relayer wrote.
    &mirror.builder == payer
}

/// Validate a feed `name`, shared by create and update.
pub(crate) fn validate_feed_name(name: &str) -> Result<(), DoubleZeroError> {
    if name.len() > MAX_FEED_NAME_LEN {
        msg!("Feed name too long: {} > {}", name.len(), MAX_FEED_NAME_LEN);
        return Err(DoubleZeroError::NameTooLong);
    }
    Ok(())
}

/// Validate a feed's multicast `groups`, shared by create and update. A feed must join at least one
/// group (an empty set is degenerate — nothing to connect to), stay within the size cap, and carry
/// no duplicate group.
pub(crate) fn validate_feed_groups(groups: &[Pubkey]) -> Result<(), DoubleZeroError> {
    if groups.is_empty() {
        msg!("Feed must have at least one group");
        return Err(DoubleZeroError::InvalidArgument);
    }
    if groups.len() > MAX_FEED_GROUPS {
        msg!("Too many groups: {} > {}", groups.len(), MAX_FEED_GROUPS);
        return Err(DoubleZeroError::InvalidArgument);
    }
    for (i, g) in groups.iter().enumerate() {
        if groups[..i].contains(g) {
            msg!("Duplicate group in feed: {}", g);
            return Err(DoubleZeroError::InvalidArgument);
        }
    }
    Ok(())
}

/// Validate the RFC-29 bond terms on create. The terms travel together: a bonded feed names a
/// builder, the bond behind it, the spec it conforms to, and the rate it commits to. A feed with
/// some of those and not the others is a half-declared feed that nothing downstream can measure.
///
/// This does not check that the bond covers the rate. That check reads `BondMirror` and lands
/// with it.
pub(crate) fn validate_feed_bond_terms(
    value: &FeedCreateArgs,
    feature_flags: u128,
) -> Result<(), DoubleZeroError> {
    if value.spec_id.len() > MAX_FEED_SPEC_ID_LEN {
        msg!(
            "Feed spec_id too long: {} > {}",
            value.spec_id.len(),
            MAX_FEED_SPEC_ID_LEN
        );
        return Err(DoubleZeroError::InvalidArgument);
    }

    if value.builder != Pubkey::default()
        && !is_feature_enabled(feature_flags, FeatureFlag::AllowBondedFeeds)
    {
        msg!("Bonded feeds are not enabled on this cluster");
        return Err(DoubleZeroError::NotAllowed);
    }

    if value.builder == Pubkey::default() {
        // Catalog feed. It carries no bond terms at all.
        if value.bond_ref != Pubkey::default()
            || !value.spec_id.is_empty()
            || value.sla_hash != [0u8; 32]
            || value.committed_rate_bits_per_sec != 0
        {
            msg!("Feed bond terms given without a builder");
            return Err(DoubleZeroError::InvalidArgument);
        }
        return Ok(());
    }

    if value.bond_ref == Pubkey::default() {
        msg!("Bonded feed must name the bond account behind it");
        return Err(DoubleZeroError::InvalidArgument);
    }
    if value.spec_id.is_empty() {
        msg!("Bonded feed must name the edge-feed-spec it conforms to");
        return Err(DoubleZeroError::InvalidArgument);
    }
    // `sla_hash` may stay zero: a builder with no service-level document declares none.
    if value.committed_rate_bits_per_sec == 0 {
        msg!("Bonded feed must commit to a rate");
        return Err(DoubleZeroError::InvalidArgument);
    }
    // The rewards process uses the chain or the builder of a feed to find who gets the rewards.
    // A feed with both would not show clearly who gets them.
    if value.feed_chain != FeedChain::Unspecified {
        msg!("Bonded feed must not name a chain");
        return Err(DoubleZeroError::InvalidArgument);
    }

    Ok(())
}

/// Check the builder's mirrored bond against the rate this feed commits to.
///
/// The mirror is written by a relayer watching `builder-bond` on Solana, so this is a check
/// against an assertion rather than against the Solana account itself. An unwritten mirror decodes
/// as tier `None`, which covers no rate, so "no bond yet" and "bond too small" fail the same way
/// and neither can slip through.
fn verify_bond_covers_rate(
    program_id: &Pubkey,
    mirror_account: &AccountInfo,
    value: &FeedCreateArgs,
) -> Result<BondMirror, DoubleZeroError> {
    if !mirror_account.is_writable {
        msg!("Bond mirror must be writable so the feed can claim the bond");
        return Err(DoubleZeroError::InvalidArgument);
    }
    if mirror_account.data_is_empty() || mirror_account.owner != program_id {
        msg!("No bond mirror written for bond {}", value.bond_ref);
        return Err(DoubleZeroError::BondDoesNotCoverRate);
    }

    let mirror =
        BondMirror::try_from(mirror_account).map_err(|_| DoubleZeroError::InvalidAccountType)?;
    // A mirror that fails its own invariants is a half-written account, not a bond. Check it
    // before trusting the tier it asserts.
    mirror.validate()?;

    // The PDA seed already binds the account to `bond_ref`. These catch a mirror whose stored keys
    // disagree with its own address, which would mean the writer got it wrong.
    if mirror.bond_ref != value.bond_ref {
        msg!("Bond mirror names a different bond: {}", mirror.bond_ref);
        return Err(DoubleZeroError::InvalidArgument);
    }
    if mirror.builder != value.builder {
        msg!("Bond mirror names a different builder: {}", mirror.builder);
        return Err(DoubleZeroError::InvalidArgument);
    }

    if !mirror.tier.covers(value.committed_rate_bits_per_sec) {
        msg!(
            "Tier {} covers up to {} bits/sec, feed commits to {}",
            mirror.tier,
            mirror.tier.max_rate_bits_per_sec(),
            value.committed_rate_bits_per_sec
        );
        return Err(DoubleZeroError::BondDoesNotCoverRate);
    }

    Ok(mirror)
}

/// Count a new feed on its bond. A bond backs one stream: every feed on it has the same code, one
/// per metro, up to `MAX_FEEDS_PER_BOND`. The first feed sets the stream and `feed_key`.
fn claim_bond(mirror: &mut BondMirror, feed: &Pubkey, code: &str) -> Result<(), DoubleZeroError> {
    let hash = stream_code_hash(code);
    if mirror.feed_key == Pubkey::default() {
        mirror.feed_key = *feed;
        mirror.stream_code_hash = hash;
        mirror.feeds_created = 1;
        return Ok(());
    }

    if mirror.stream_code_hash == [0; 32] {
        // A mirror from before the stream fields. It backs one feed and names no stream, so this
        // code sets the stream.
        mirror.stream_code_hash = hash;
        mirror.feeds_created = mirror.feeds_created.max(1);
    } else if mirror.stream_code_hash != hash {
        msg!("Bond backs another stream than {}", code);
        return Err(DoubleZeroError::FeedNotOnBondStream);
    }
    if mirror.feeds_created >= MAX_FEEDS_PER_BOND {
        msg!("Bond already backs {} feeds", mirror.feeds_created);
        return Err(DoubleZeroError::BondFeedLimitReached);
    }
    mirror.feeds_created = mirror
        .feeds_created
        .checked_add(1)
        .ok_or(DoubleZeroError::BondFeedLimitReached)?;
    Ok(())
}
