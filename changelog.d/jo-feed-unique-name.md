### Breaking

- SDK
  - `UpdateFeedCommand` takes `expected_name`. Code that builds it field by field must set it. A rename sends the name it read as `expected_name`, so the program refuses it after a newer rename.
  - The `finalize_feed_retirement` instruction builder takes the feed's name and builder, and `FinalizeFeedRetirementCommand` now reads the feed to get them.

### Changes

- Serviceability
  - `CreateFeed` refuses a name that another feed already uses, in any ASCII case, with `AccountAlreadyInitialized`. Each feed claims its name with an Index account derived from the SHA-256 of the lowercase name, so names keep their spaces and their 64-byte limit. (#4516)
  - `UpdateFeed` moves the claim to the new name and refuses a name that another feed holds. `DeleteFeed` gives the name back, so a new feed can take it.
  - The Index accounts ride after the groups and are optional, so a client from an older release still creates, renames and deletes feeds. Such a call neither claims nor gives back a name. A rename to another name takes both Index accounts or neither, and each Index account may appear once.
  - An `UpdateFeed` to the feed's own name claims the name for a feed created before this change.
  - `UpdateFeed` takes an optional `expected_name` and fails when the feed's name differs, so a caller with a stale read cannot undo a newer rename.
  - A builder's `CreateFeed` and a builder's rename must pass the Index accounts, and the program refuses them otherwise with the new error `FeedNameClaimMissing` (151). The accounts stay optional on the admin path only.
  - `FinalizeFeedRetirement` gives the feed's name back, because a bonded feed cannot be deleted. It takes the Index account after the system program, and the rent goes to the feed's builder, whose account follows the Index account.
- SDK
  - `CreateFeedCommand` creates the feed with the groups that fit one transaction and adds the rest with an update, when a long code, a bond and the name claim do not fit together.
- CLI
  - New `doublezero migrate feed-name` claims the name of each feed that has no claim, after the program deploy. It lists the names that it cannot claim, such as a name that two feeds share or a claim whose feed no longer uses the name, and it takes `--dry-run` and `--yes`. It skips retired feeds.
