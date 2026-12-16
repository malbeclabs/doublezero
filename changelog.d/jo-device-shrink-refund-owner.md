### Changes

- Serviceability
  - `UpdateDevice` that removes `dz_prefixes` refuses with `InvalidOwnerPubkey` (custom error 1) when the payer is not the owner stored in each `DzPrefixBlock` it closes. Before, the payer got the rent of each closed block, even when another account funded it. A contributor whose device the foundation funded asks the foundation to remove a `dz_prefix`.
