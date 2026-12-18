### Changes

- CLI
  - `doublezero connect` and `doublezero multicast` refuse to adopt an existing user account owned by a different keypair, naming the client IP and owning keypair.
- Client
  - `doublezerod` records the pinned owner keypair from `/enable` and skips user accounts owned by a different keypair during reconciliation.
