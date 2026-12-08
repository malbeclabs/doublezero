### Changes

- Serviceability
  - A `MulticastGroup` account has a new trailing `autosubscribe` byte. Bit `0x01` marks the subscriber role and bit `0x02` marks the publisher role that `doublezero connect ibrl` joins automatically. A group created before this release reads the byte as 0, which joins no role.
  - `UpdateMulticastGroup` takes an optional `autosubscribe` value and needs `MULTICAST_ADMIN` as before. The program refuses a value with an undefined bit with `InvalidArgument`.
- CLI
  - `doublezero multicast group update --autosubscribe none|subscriber|publisher|both` sets the roles that `connect ibrl` joins.
  - `multicast group get` and `multicast group list` show the `autosubscribe` value. With `--json`, each group has a new `autosubscribe` key with a string value: `"none"`, `"subscriber"`, `"publisher"` or `"both"`.
- SDK
  - The Go, Python and TypeScript serviceability SDKs read the `autosubscribe` byte of a multicast group.
- Client
  - `doublezero connect ibrl` joins the multicast groups that the access pass allows and that an admin flagged with `autosubscribe`, after IBRL comes up. It adds a publisher role only for a group in the publisher allowlist with the publisher bit, and a subscriber role only for a group in the subscriber allowlist with the subscriber bit. A host that already has a multicast user keeps its groups. A failure of this step prints a warning and does not undo IBRL. Bare `doublezero connect` still joins every group of the access pass.
