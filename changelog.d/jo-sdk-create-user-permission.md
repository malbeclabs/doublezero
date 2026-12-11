### Changes

- SDK
  - The Rust and Go SDKs send the payer's Permission PDA with `CreateUser` when the payer holds a Permission account. A payer without one sends the same accounts as before. The Rust SDK reads the Permission account again for each `CreateUser`, so a long-lived client sees a grant that another key made.
  - `DoubleZeroClient` has a new method, `get_account_uncached`, that reads one account from the RPC without the client's Permission account cache.
- CLI
  - `doublezero permission audit` no longer warns that `CreateUser` cannot carry a Permission account.
