### Changes

- Serviceability
  - `DeleteDevice` requires one resource account for `TunnelIds` and one for each `dz_prefix`, and fails with `InvalidArgument` (custom error 65) otherwise. It refunds each resource account only to the owner stored in it, and fails with `InvalidOwnerPubkey` (custom error 1) otherwise.
  - `InitGlobalState` creates the global state only at the first initialization. After that, it fails with `NotAllowed` (custom error 8) if the global state is missing. It still refreshes the program version, but it no longer lowers the `min_compatible_version` that `SetVersion` set.
