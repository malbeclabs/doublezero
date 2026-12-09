### Changes

- CLI
  - `doublezero link list` shows a `side_z_contributor` column, the contributor of the side Z device. For a DZX link, this contributor accepts the link.
  - `doublezero link list --side-z-contributor <pubkey|code|me>` lists the links whose side Z device belongs to that contributor. `--contributor` and `--side-z-contributor` accept `me`, which matches the contributors that the current keypair owns.
  - `doublezero link list --dzx --status requested --side-z-contributor me` lists the DZX links that wait for your accept. `doublezero link list --dzx --status requested --contributor me` lists your DZX requests that nobody accepted yet.
