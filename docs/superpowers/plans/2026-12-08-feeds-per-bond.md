# Feeds Per Bond Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One builder bond backs one stream: one feed in each metro, all under one feed code, sold at one price.

**Architecture:** The serviceability program drops the one-feed-per-bond refusal and holds a bond to one stream with a code hash and a feed counter on `BondMirror`. subscription-api refuses what the ledger will refuse, writes one price to every feed on a bond, and starts a new metro's feed at the stream's price.

**Tech Stack:** Rust, Solana program (`cargo test-sbf`), axum + sqlx (subscription-api).

**Spec:** `docs/superpowers/specs/2026-12-08-feeds-per-bond-design.md` (this worktree).

## Global Constraints

- Two PRs, not stacked. PR 1 is doublezero (Tasks 1–4), branch `serviceability/feeds-per-bond`, worktree `/Users/ben/src/malbec/.worktrees/dz-feeds-per-bond`. PR 2 is doublezero-feeds (Tasks 5–7), branched from doublezero-feeds `main` after PR 1 merges.
- `MAX_FEEDS_PER_BOND: u8 = 64`.
- New errors, appended after `DeviceAccountTooLarge` (variant 145): `FeedNotOnBondStream` = variant 146, `BondFeedLimitReached` = variant 147. `BondAlreadyBacksFeed` (121) stays in the enum, unused.
- New `BondMirror` fields, in this order after `groups_created`: `feeds_created: u8`, `stream_code_hash: [u8; 32]`.
- `stream_code_hash` is `solana_program::hash::hashv(&[code.as_bytes()]).to_bytes()` (SHA-256).
- Feature gate: the existing `AllowBondedFeeds` flag. No new flag.
- Commit messages: `component: short description`, lowercase, no Co-Authored-By line, no AI attribution.
- doublezero: one `changelog.d/serviceability-feeds-per-bond.md` fragment; run `make rust-fmt` before each Rust commit; write "onchain" as one word.
- Code comments in Simplified Technical English, short.

## Review Focus

1. A bond record written before this change (no new fields, `feed_key` set) must still let its first feed resume and activate. Test in Task 3.
2. A feed in the same metro under the bond's own code already exists at that address: the create fails with `AccountAlreadyInitialized`, not with a stream error, and the counter does not move. Test in Task 2.
3. `WriteBondMirror` (the relayer's update) must not zero `feeds_created` or `stream_code_hash`. Test in Task 1.
4. A deploy for a new metro, called twice or never sent, must not overwrite a listing the builder or an admin already wrote. Test in Task 7.
5. `all_feeds_on_bond` must skip a retired feed and must refuse a feed the caller did not deploy. Test in Task 6.

---

## PR 1: doublezero

Test command for the program, from `smartcontract/programs/doublezero-serviceability`:
`cargo test-sbf --tools-version v1.54 --test <file> <test_name>`. Whole suite: `make rust-test-programs` from the repo root.

### Task 1: Bond record fields

**Files:**
- Modify: `smartcontract/programs/doublezero-serviceability/src/state/bond_mirror.rs` (struct, `TryFrom`, `Display`, doc comments of `feed_key`)
- Modify: `smartcontract/programs/doublezero-serviceability/src/processors/bond_mirror/write.rs:~156` (carry forward)
- Test: `smartcontract/programs/doublezero-serviceability/tests/feed_test.rs`, next to `test_a_mirror_update_keeps_the_claiming_feed` (~1247)

**Interfaces:**
- Produces: `BondMirror.feeds_created: u8`, `BondMirror.stream_code_hash: [u8; 32]`, and `pub fn stream_code_hash(code: &str) -> [u8; 32]` in `state/bond_mirror.rs`.

- [ ] **Step 1: Write the failing test** `test_a_mirror_update_keeps_the_stream`: create a bonded feed (code `"perps"`), write the mirror again through `WriteBondMirror` with a newer `source_slot`, then assert `mirror.feeds_created == 1` and `mirror.stream_code_hash == stream_code_hash("perps")`.
- [ ] **Step 2: Run it.** Expected: FAIL (no field `feeds_created`). It still fails after Step 3 until Task 2 sets the fields. Mark it `#[ignore = "Task 2"]` now and remove the ignore in Task 2.
- [ ] **Step 3: Add the fields.** Append both to the struct. Read each in `TryFrom` with `unwrap_or_default`, like the others, so an old record reads zeros. Add both to `Display`. Change the `feed_key` doc to "the first feed this bond backs". In `write.rs`, carry both forward from `existing`, as `groups_created` is.
- [ ] **Step 4: Unit test in `bond_mirror.rs`** `test_old_layout_reads_zero_stream`: serialize a `BondMirror`, cut the last 33 bytes, parse it, and assert `feeds_created == 0` and `stream_code_hash == [0; 32]`. Run `cargo test -p doublezero-serviceability --lib bond_mirror`. Expected: PASS.
- [ ] **Step 5: Run** `make rust-program-accounts-compat`. Expected: PASS. If it reads a stored mirror, the zeros come from Step 3.
- [ ] **Step 6: Commit** `serviceability: add a feed counter and stream code hash to the bond mirror`.

### Task 2: Many feeds on one bond, one stream

**Files:**
- Modify: `src/processors/feed/create.rs` (the claim at ~199 and `verify_bond_covers_rate` at ~392)
- Modify: `src/processors/feed/mod.rs` (`check_groups_on_bond` doc comment, ~100)
- Modify: `src/error.rs` (two variants, the `ProgramError` map and the `From<u32>` map)
- Test: `tests/feed_test.rs`

**Interfaces:**
- Consumes: Task 1 fields and `stream_code_hash`.
- Produces: `pub const MAX_FEEDS_PER_BOND: u8 = 64;` in `create.rs`, errors `FeedNotOnBondStream` (146) and `BondFeedLimitReached` (147).

The rule, on every create that writes a mirror (the builder's path and an admin creating a bonded feed):

```
if mirror.feed_key == default:            first feed
    feed_key = this feed; stream_code_hash = hash(code); feeds_created = 1
else:
    if stream_code_hash == [0;32]:        record from before this change
        stream_code_hash = hash(code); feeds_created = max(feeds_created, 1)
    elif stream_code_hash != hash(code):  refuse FeedNotOnBondStream
    if feeds_created >= MAX_FEEDS_PER_BOND: refuse BondFeedLimitReached
    feeds_created += 1                     (checked add)
```

Check before any account is created, as today, so a refusal leaves no feed behind. Write the mirror after the feed, as today.

- [ ] **Step 1: Rewrite `test_feed_create_second_feed_on_same_bond_rejected`** as `test_a_bond_backs_its_stream_in_a_second_metro`: two exchanges, code `"perps"` in both, the second create succeeds, then `feeds_created == 2` and `feed_key` is still the first feed.
- [ ] **Step 2: Add** `test_a_bond_refuses_a_second_stream`: same exchange or not, code `"options"` after `"perps"` → `FeedNotOnBondStream`.
- [ ] **Step 3: Add** `test_a_bond_refuses_its_sixty_fifth_feed`: 64 creates on 64 exchanges succeed, the 65th → `BondFeedLimitReached`. If 64 transactions are too slow, preload the mirror with `feeds_created = 64` through the test's mirror setup and assert the next create fails, plus one create at 63 that succeeds.
- [ ] **Step 4: Add** `test_a_repeat_metro_fails_without_moving_the_counter`: create `"perps"` on exchange X twice. The second → `AccountAlreadyInitialized`, and `feeds_created` stays 1.
- [ ] **Step 5: Add** `test_an_admin_bonded_feed_obeys_the_stream`: through the catalog permission path, a bonded feed with another code on a claimed bond → `FeedNotOnBondStream`.
- [ ] **Step 6: Add** `test_an_old_mirror_takes_the_next_code`: preload a mirror in the old layout (Task 1, Step 4 bytes) with `feed_key` set, create `"perps"`, assert `stream_code_hash == stream_code_hash("perps")` and `feeds_created == 2`.
- [ ] **Step 7: Run** the six tests. Expected: FAIL (refused with `BondAlreadyBacksFeed`, or variant not found).
- [ ] **Step 8: Implement** the rule above, the two errors, and the doc comment change. Remove the `#[ignore]` from Task 1's test.
- [ ] **Step 9: Run** the six tests and `test_a_mirror_update_keeps_the_stream`. Expected: PASS. Then `make rust-test-programs`. Expected: PASS. Fix any test that relied on the old refusal by updating it to the new rule, and name each one in the commit body.
- [ ] **Step 10: Commit** `serviceability: let one bond back its stream in many metros`.

### Task 3: Resume and activate for every feed on the bond

**Files:**
- Modify: `src/processors/feed/mod.rs:293-320` (`require_bond_still_covers`)
- Test: `tests/feed_lifecycle_test.rs`

**Interfaces:**
- Consumes: Task 1 `stream_code_hash`.
- Produces: `require_bond_still_covers(program_id, mirror_account, feed: &Feed) -> ProgramResult`. Drop the `feed_key` parameter. Update both callers (`activate.rs:107`, `resume.rs:99`).

The check passes when `feed.bond_ref == mirror.bond_ref` and either `mirror.stream_code_hash == stream_code_hash(&feed.code)` or `mirror.stream_code_hash == [0; 32] && mirror.feed_key == feed key` (an old record and its first feed). Keep the tier check.

- [ ] **Step 1: Write** `test_the_second_metro_feed_halts_and_resumes`: two feeds on one bond, halt the second, resume it → Active.
- [ ] **Step 2: Write** `test_an_old_mirror_still_resumes_its_feed`: preload an old-layout mirror with `feed_key` = the feed, halt and resume → Active.
- [ ] **Step 3: Run both.** Expected: the first FAILS ("Bond mirror is claimed by feed ..."). The second PASSES today and must still pass.
- [ ] **Step 4: Implement** the check above.
- [ ] **Step 5: Run** both plus `test_a_feed_cannot_resume_beyond_its_bond` and `test_a_feed_cannot_activate_beyond_its_bond`. Expected: PASS.
- [ ] **Step 6: Commit** `serviceability: check the bond's stream when a feed resumes or activates`.

### Task 4: RFC-29, changelog, PR

**Files:**
- Modify: `rfcs/rfc29-edge-for-builders.md` (Spec rule 2, the Forfeiture section)
- Create: `changelog.d/serviceability-feeds-per-bond.md`
- Add: `docs/superpowers/specs/2026-12-08-feeds-per-bond-design.md` and this plan, in the first commit of this task

- [ ] **Step 1: Amend rule 2** to "One stream per bond": a bond backs the feeds of one stream, one feed in each metro, all under one code, up to 64 feeds. Each stream has its own collateral, so losing one bond never touches another stream. In Forfeiture, add one sentence: a forfeited bond reaches every feed on it.
- [ ] **Step 2: Changelog fragment** under `### Changes`, component `Serviceability`: one bond backs one stream in up to 64 metros, and two new errors.
- [ ] **Step 3: Run** `make rust-lint` and `make rust-test-programs`. Expected: PASS.
- [ ] **Step 4: Commit** `rfcs: one stream per bond in RFC-29`.
- [ ] **Step 5: Before the PR,** check each cluster: no `BondMirror` has a `feed_key` set and a second feed listing the same `bond_ref`, and `AllowBondedFeeds` is clear on mainnet-beta. Put the result in Testing Verification. Stop and ask Ben if either fails.
- [ ] **Step 6: Open the PR** with `/pr-text` format (Summary of Changes, Testing Verification), linking RFC-29 and malbeclabs/delivery#9. Ask Ben before pushing.

## PR 2: doublezero-feeds (subscription-api)

Starts after PR 1 merges. Branch from doublezero-feeds `main` in a new worktree. Test command: `cargo test -p subscription-api --test builder <name>`.

### Task 5: Read the stream off the mirror

**Files:**
- Modify: `Cargo.toml` (the four doublezero `rev`s → PR 1's merge commit)
- Modify: `crates/subscription-api/src/serviceability.rs` (`BondedGroupState` and `bonded_group_state`)
- Modify: `crates/subscription-api/src/routes/builder.rs` (`deploy_feed`, ~518; `bonds`, ~114; the doc comment at ~498)
- Test: `crates/subscription-api/tests/builder.rs`

**Interfaces:**
- Produces: `BondedGroupState { groups_created: Option<u8>, feeds_created: Option<u8>, stream_code_hash: Option<[u8; 32]>, code_taken: bool }`. `None` means the mirror is not on the ledger yet.

- [ ] **Step 1: Write** `deploy_refuses_a_code_off_the_bonds_stream` (422, body names the bond's stream) and `deploy_refuses_a_bond_at_its_feed_limit` (422 at `feeds_created == 64`), and `bonds_show_feeds_created_and_the_cap` (`feeds_created`, `max_feeds` = 64 in the bonds response).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.** `deploy_feed` reads the mirror through `bonded_group_state` and refuses as the ledger would. A missing mirror stays advisory, as today. Update the doc comment: remove "one feed per bond" and `BondAlreadyBacksFeed`. Regenerate `openapi.json` the way the repo does it.
- [ ] **Step 4: Run** the three tests and the whole `builder` test file. Expected: PASS.
- [ ] **Step 5: Commit** `subscription-api: refuse a feed off its bond's stream or past the cap`.

### Task 6: One price for every feed on a bond

**Files:**
- Modify: `crates/subscription-api/src/routes/feeds.rs:284` (`write_listing`)
- Modify: `crates/subscription-api/src/routes/builder.rs:909` (`set_listing`, `BuilderListing`)
- Test: `crates/subscription-api/tests/builder.rs`

**Interfaces:**
- Produces: `pub(super) async fn write_listings(state: &AppState, feeds: &[LedgerFeed], terms: &FeedTerms, builder_signed_at: Option<i64>) -> Result<Option<Vec<ListedFeed>>, ApiError>`, all in one transaction, `None` when any feed changed after `builder_signed_at`. `write_listing` becomes a call with one feed.
- Produces: `BuilderListing.all_feeds_on_bond: bool`, `#[serde(default)]`. It is inside the signed body.

With the flag, `set_listing` takes the path feed's `bond_ref`, lists every ledger feed with that `bond_ref` and status not `Retired`, checks each one through `builders_feed`, and calls `write_listings`. The response is the path feed's `ListedFeed`.

- [ ] **Step 1: Write** `one_listing_prices_every_feed_on_the_bond` (three feeds, all get the price), `a_newer_change_on_one_feed_refuses_the_whole_listing` (409, no feed changed), `a_retired_feed_keeps_its_listing` (it is skipped), `the_flag_needs_the_builders_own_feed` (403 for another builder's feed).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the four tests and the whole `builder` file. Expected: PASS.
- [ ] **Step 5: Commit** `subscription-api: price every feed on a bond in one call`.

### Task 7: A new metro starts at the stream's price

**Files:**
- Modify: `crates/subscription-api/src/routes/builder.rs` (`deploy_feed`)
- Modify: `crates/subscription-api/src/routes/feeds.rs` (an insert-if-absent beside `write_listing`)
- Test: `crates/subscription-api/tests/builder.rs`

**Interfaces:**
- Produces: `pub(super) async fn copy_listing_if_absent(state: &AppState, feed: &LedgerFeed, from_feed_key: &str) -> Result<bool, ApiError>`: writes the source listing's price and `self_serve` to `feed` only when `feed` has no listing, under the same lock `write_listing` takes. Returns whether it wrote.

`deploy_feed` builds the new feed's `LedgerFeed` from the request (`feed_key` from the PDA, `code`, `name`, `exchange`, `bond_ref`, `builder`). If the bond has a listed feed on the ledger, it calls `copy_listing_if_absent` from the most recently changed one. The route is unsigned, so it may only ever copy the builder's own terms to a feed key on the builder's own stream. A copied listing for a feed never sent stays hidden, because `GET /feeds` drops a key that is not an Active feed on the ledger.

- [ ] **Step 1: Write** `a_new_metro_starts_at_the_streams_price` (deploy, then the listing exists at the sibling's price and `self_serve`), `a_second_deploy_keeps_the_existing_listing` (an existing listing with another price stays), `the_first_metro_has_nothing_to_copy` (no listing written), `an_unsent_deploy_is_not_in_the_catalogue` (`GET /feeds` leaves the key out).
- [ ] **Step 2: Run.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the four tests and `cargo test -p subscription-api`. Expected: PASS.
- [ ] **Step 5: Commit** `subscription-api: start a new metro's feed at its stream's price`.
- [ ] **Step 6: PR** with the doublezero-feeds PR format, linking PR 1 and delivery#9. Ask Ben before pushing. Deploy order: PR 1's program on the cluster first.
