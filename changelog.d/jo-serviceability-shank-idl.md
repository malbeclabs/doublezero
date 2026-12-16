### Changes

- Serviceability
  - The repository holds a shank IDL of the serviceability program at `smartcontract/programs/doublezero-serviceability/idl/doublezero_serviceability.json`. It describes the access pass instructions and the `AccessPass` account. `make -C smartcontract generate-idl` writes it, and `make -C smartcontract check-idl` fails when it does not match the code.
