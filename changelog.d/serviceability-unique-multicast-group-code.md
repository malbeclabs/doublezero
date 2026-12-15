### Breaking

- SDK
  - `MulticastGroupUpdateArgs` has a new field `expected_code`, and `UpdateMulticastGroupCommand` has a new field `expected_code`. Code that builds them field by field must set them. The `update_multicast_group` instruction builder takes the code the caller read, and sends it as `expected_code` with every code change. The `delete_multicast_group` instruction builder takes the group's code.

### Changes

- Serviceability
  - `CreateMulticastGroup` refuses a code that another group already uses, in any ASCII case, with `AccountAlreadyInitialized`, on the admin path as well as the bond path. Each group claims its code with an Index account.
  - `CreateMulticastGroup` and a code change in `UpdateMulticastGroup` refuse a code longer than 32 bytes with `CodeTooLong` (34), because its Index account has no address. No group on testnet or mainnet-beta has a longer code.
  - When doublezero-feeds moves its doublezero pin past this release, the feed oracle's group change check must compare codes without ASCII case, because the program refuses a taken code with an error that is not a custom error, and the oracle retries such an error.
  - On the admin path the Index account comes after the payer's Permission account. A program from before this change ignores it there, and a client from an older release can leave it off. Such a create claims no code.
  - `UpdateMulticastGroup` with a new code moves the claim and refuses a code that another group holds. It takes the Index accounts of the current and the new code, both or neither. An update to the same code, in any ASCII case, claims the code when the group has no claim yet.
  - `UpdateMulticastGroup` takes an optional `expected_code` and fails when the group's code differs, so a caller with a stale read cannot undo a newer rename.
  - `DeleteMulticastGroup` gives the code back, so a new group can take it. The rent of the claim goes to the group's owner.
- SDK
  - `UpdateMulticastGroupCommand` reads the group when it changes the code and has no `expected_code`, and sends the code it read. `CreateMulticastGroupCommand` and `UpdateMulticastGroupCommand` refuse a code longer than 32 bytes before they send anything.
- CLI
  - New `doublezero migrate group-code` claims the code of each multicast group that has no claim. It sends an `UpdateMulticastGroup` to the code it read, so the program refuses the claim when someone renamed the group since, and it reads each claim back. It lists the codes that it cannot claim, such as a code that two groups share, a code longer than 32 bytes or a claim whose group no longer uses the code, and it takes `--dry-run` and `--yes`.
  - Deploy the serviceability program first, then release the CLI and the SDK. After the deploy, run `doublezero migrate group-code --dry-run`, then run it with `--yes`.
