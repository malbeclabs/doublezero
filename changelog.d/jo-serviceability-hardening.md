### Changes

- Serviceability
  - `DeleteDevice` requires one resource account for `TunnelIds` and one for each `dz_prefix`, and fails with `InvalidArgument` (custom error 65) otherwise. It refunds each resource account only to the owner stored in it, and fails with `InvalidOwnerPubkey` (custom error 1) otherwise.
  - A rebuild of an existing resource account, such as the `DzPrefixBlock` that `UpdateDevice` rebuilds for a new `dz_prefix`, keeps the stored owner. Before, the payer of the rebuild became the owner.
  - `InitGlobalState` creates the global state only when no program config exists. After that, it fails with `NotAllowed` (custom error 8) if the global state is missing, also when the program config does not parse. It still refreshes the program version, but it no longer lowers the `min_compatible_version` that `SetVersion` set, and it caps that value at the version that runs.
