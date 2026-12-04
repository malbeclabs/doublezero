### Changes

- SDK
  - The Rust and Go SDKs send the payer's Permission PDA with `CreateUser` when the payer holds a Permission account. A payer without one sends the same accounts as before.
- CLI
  - `doublezero permission audit` no longer warns that `CreateUser` cannot carry a Permission account.
