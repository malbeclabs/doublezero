### Breaking

- CLI
  - `doublezero-solana feeds publisher-rewards prepare-offchain-message` and `configure` print the DoubleZero Terms of Use that the feed subscription program sets: the version, the link and the SHA-256 hash. While the program sets terms, both refuse to run without `--accept-terms <SHA256>`, which takes the hash the command prints. A hash that is not the one in effect is refused, so a rerun after the terms change does not accept terms the validator did not read. `prepare-offchain-message --json` reports `terms_sha256`, `terms_version` and `terms_url`. With terms set, the signed message and the instruction hold the hash, and the domain tag of the message is `v3`. Until the program sets terms, the CLI sends the same `v2` message and instruction data as before, so nothing changes for a validator.

### Changes

- CLI
  - `doublezero-solana feeds publisher-rewards status` shows whether the validator accepted the terms in effect, the hash and slot it accepted, and whether the program holds the rewards of a validator that did not accept. The end of the grace for the previous terms shows to the second in UTC, and `--json` gives it in RFC 3339 and as a unix timestamp.
