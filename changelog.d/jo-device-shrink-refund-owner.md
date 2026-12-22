### Changes

- Serviceability
  - `UpdateDevice` that removes `dz_prefixes` refuses with `InvalidOwnerPubkey` (custom error 1) when the payer is not the owner stored in each `DzPrefixBlock` it closes. Before, the payer got the rent of each closed block, even when another account funded it. A contributor whose device the foundation funded asks the foundation to remove a `dz_prefix`.
  - `CloseResource` refuses with `InvalidOwnerPubkey` (custom error 1) when the account that gets the rent is not the owner stored in the `ResourceExtension`. Before, the caller chose that account. The SDK and `doublezero resource close` and `resource verify --fix` already send the stored owner.
