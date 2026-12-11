### Changes

- SDK
  - `unsubscribe_feed_with_kept_groups` in `doublezero-serviceability-instruction` builds an `UnsubscribeFeed` that also carries the user's kept multicast groups, read-only, after the departing groups. The processor reads these groups when a user leaves its last feed, and it releases the pass seat when every kept group is private. `unsubscribe_feed` could not send them, so the feed oracle built this instruction by hand. `unsubscribe_feed` now calls the new builder with no kept groups and sends the same accounts as before.
