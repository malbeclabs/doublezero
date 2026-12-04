### Changes

- Serviceability
  - User creation and multicast role changes check every remaining privilege through `authorize()`, so `RequirePermissionAccounts` now also covers the sentinel custom owner, the RFC-27 proof waiver, the QA and foundation device bypasses and the foundation shortcut on another owner's pass.
  - `CreateUser` accepts the payer's Permission PDA as an optional account after the system program.
- CLI
  - `doublezero permission audit` audits the `SENTINEL` and `QA` flags and no longer lists user creation as a subsystem outside the Permission model.
- SDK
  - The Rust SDK keeps the Permission account on feed joins and leaves by a foundation member when `RequirePermissionAccounts` is set.
