### Changes

- Serviceability
  - The repository holds a shank IDL of the serviceability program at `smartcontract/programs/doublezero-serviceability/idl/doublezero_serviceability.json`. It describes the access pass instructions except `SetAccessPassFeeds`, the `AccessPass` account, the types they use and the error codes. `make -C smartcontract generate-idl` writes it, and the `rust-idl` CI job runs `make -C smartcontract check-idl`, which fails when it does not match the code.
  - `SetAccessPass` no longer puts the default pubkey on the tenant list of a new access pass when the call sends it in the tenant slot to mean no tenant.
