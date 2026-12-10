### Breaking

- CLI
  - `doublezero-solana feeds publisher-rewards prepare-offchain-message` and `configure` print the DoubleZero Terms of Use that the feed subscription program sets: the version, the link and the SHA-256 hash. Both refuse to run without `--accept-terms` while the program sets terms. With terms set, the signed message and the instruction hold the hash, and the domain tag of the message is `v3`. Until the program sets terms, the CLI sends the same `v2` message and instruction data as before, so nothing changes for a validator.

### Changes

- CLI
  - `doublezero-solana feeds publisher-rewards status` shows whether the validator accepted the terms in effect, the hash and slot it accepted, and whether the program holds the rewards of a validator that did not accept.
