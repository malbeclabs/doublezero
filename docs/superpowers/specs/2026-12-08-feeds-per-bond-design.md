# One bond, many metros: design

Issue: malbeclabs/delivery#9 (Edge for Builders: enable multiple metros per bond).

## Why

A builder posts one bond for each data stream it publishes. Today it must post
one bond for each metro. A feed is one stream in one metro (`Feed.exchange`), and
`CreateFeed` lets each bond back only one feed. A builder that wants its stream
sold in all 31 metros must post 31 bonds. A subscriber outside the feed's metro
connects to the feed's metro over the public internet. That defeats the reason
to use DoubleZero.

## Goals

- One bond backs one stream: one feed in each metro, all under one feed code.
- A subscriber buys the feed in their own metro, at the same price in every metro.
- A builder sets that one price in one call, and a feed in a new metro starts at it.

## Non-goals

- A different price for each metro. Prices stay stored per feed, so this stays
  possible later (for example, a lower price for a replicated feed).
- A feed that covers many metros. Seats, access passes and client connect stay
  keyed on one feed in one metro.
- Releasing a bond at retirement. RFC-29 already lists it as not built.

## Anti-goals

- A bond that backs two streams. A forfeiture must reach only the feeds of one
  stream.
- A bond that creates feeds without a limit.

## Approaches

**A. One bond backs many feeds, one feed in each metro. Chosen.**
`CreateFeed` stops refusing a bond that already backs a feed. It requires every
feed on the bond to carry the first feed's code, and a counter caps the feeds.
Seats, access passes and client connect do not change. The cost is an amendment
to RFC-29 rule 2 and two new fields on the bond record.

**B. One feed covers many metros.** `Feed.exchange` becomes a list. One listing
then gives one price. But every part keyed on one feed in one metro changes: the
feed's address, seats, access passes, how the client picks a device, and the
listing read in subscription-api. That is three repos and a migration of
existing feeds. Not chosen.

**C. The API posts many bonds behind one call.** The builder still locks up one
bond per metro, which is what the issue wants to stop. Dropped.

Ben chose A on 2026-12-08: "it seems the simplest way". He chose the strict
stream rule and the price copy for new metros the same day.

## Design

### Ledger (doublezero, serviceability program)

1. `BondMirror` gains two fields, after `groups_created`:
   - `feeds_created: u8`, the feeds this bond has created. It never goes down,
     like `groups_created`.
   - `stream_code_hash: [u8; 32]`, the SHA-256 of the first feed's code. Zero
     until a feed claims the bond.

   `TryFrom` reads each field with `unwrap_or_default`, so a record written
   before this change reads zero for both. `WriteBondMirror` carries both
   forward, as it does `feed_key` and `groups_created`.
2. `CreateFeed`, on every path that writes the mirror (the builder's bond path
   and an admin creating a bonded feed):
   - drops the `BondAlreadyBacksFeed` refusal;
   - on the first feed (`feed_key` zero): sets `feed_key`, sets
     `stream_code_hash` from the feed's code, and sets `feeds_created` to 1;
   - on a later feed: refuses a code whose hash differs from `stream_code_hash`
     (new error, `FeedNotOnBondStream`), refuses a bond at `MAX_FEEDS_PER_BOND`
     (new error, `BondFeedLimitReached`), and adds 1 to `feeds_created`.
   - A record from before this change with a `feed_key` and a zero
     `stream_code_hash` has its hash set from the first later create's code, and
     counts its existing feed: `feeds_created` becomes 2. No bond on any cluster
     backs two feeds today, so the code it then fixes is the code the builder
     chose on purpose. (The plan checks this against each cluster first.)

   A feed's address comes from its code and its metro, so one code on a bond
   also gives one feed per metro.
3. `require_bond_still_covers` (run by `ActivateFeed` and `ResumeFeed`) checks
   that the mirror's `feed_key` is this feed. That refuses every feed after the
   first. It changes to check that the feed's `bond_ref` is the mirror's
   `bond_ref` and that the feed's code hashes to `stream_code_hash`.
4. A feed on a bond may still list only its builder's groups
   (`check_groups_on_bond`). Its doc comment ("each bond backs one feed")
   changes to match.
5. Every other feed rule stays: each feed has its own committed rate and the
   tier must cover it, and halt, resume, retire and delete act on one feed.
6. `BondAlreadyBacksFeed` stays in the error enum, unused, so the numbers after
   it do not move.

`MAX_FEEDS_PER_BOND`: 64. There are 31 metros today, so this leaves room to grow.

### RFC-29

Rule 2 changes from "one feed per bond" to "one stream per bond": a bond backs
the feeds of one stream, one feed in each metro, all under one code. The reason
changes from "each feed has its own collateral" to "each stream has its own
collateral". The Forfeiture section says a forfeited bond reaches every feed on
it.

### subscription-api (doublezero-feeds)

1. `POST /builders/{builder}/feeds` today reads only the bond on Solana. It adds
   a read of the bond's mirror on the ledger, and refuses, with the ledger's
   reason, a code that is not the bond's stream code or a bond at the cap.
2. When that route builds a feed on a bond that already has a listed feed, it
   also writes the new feed's listing with the same price and `self_serve`,
   copied from a listed feed on the bond. If the listed feeds disagree (an admin
   changed one), it copies the most recent.
3. `PUT /builders/{builder}/feeds/{feed_key}/listing` gains an optional
   `all_feeds_on_bond: true`. With it, the route writes the same price and
   `self_serve` to every feed on that feed's bond that is not retired, in one
   database transaction. If any of those feeds has a change newer than the
   request's `signed_at`, the whole request fails with 409. Without the flag,
   the route writes one feed as today.
4. `GET /builders/{builder}/bonds` shows `feeds_created` and the cap.

The per-buyer prices route (`/buyers`) stays per feed. A later change can give it
the same flag if builders ask.

### Publishing from many places

The issue's second open question: can a builder publish into its group from
more than one place? Yes, today. `POST /builders/{builder}/multicast-groups/
{multicast_group}/publishers` adds a publisher to the group, and a group may have
more than one. This design does not change that.

## Rollout

1. The program change ships behind the existing `allow-bonded-feeds` flag, with
   no new flag. Before release, confirm that flag is still off on mainnet-beta
   ahead of the Edge for Builders launch. If it is on, stop and add a flag.
2. Tests: a second feed in a new metro on one bond succeeds; a feed with another
   code on that bond fails; the 64th feed succeeds and the 65th fails; an old
   record with a `feed_key` gets its hash and counts as one; resume and activate
   pass for the second feed; an admin create obeys the same rules.
3. Release to testnet, then mainnet-beta, on the normal cadence.
4. The subscription-api change ships after the program is on that cluster,
   since it reads the new mirror fields.
5. The RFC-29 amendment goes in the same PR as the program change.

## Left to the builder

- Exact names of the new errors and the request flag.
- Whether the bonds route reads the feed list from the ledger or from the
  listings table.
