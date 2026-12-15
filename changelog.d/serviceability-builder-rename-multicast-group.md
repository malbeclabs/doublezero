### Breaking

- SDK
  - `UpdateMulticastGroupCommand` has a new field `builder_bond`. Code that builds it field by field must set it.

### Changes

- Serviceability
  - `UpdateMulticastGroup` lets the builder of a group created on its bond change the group's code. The program finds the bond's mirror by address, and the builder path applies when the mirror names the payer as its builder, the payer owns the group and the cluster allows bonded feeds. An admin who gives the group to another owner stops the builder. A builder cannot change a group that is not activated. (#4639)
  - On the builder path the builder may change the code and nothing else. Any other field gives `NotAllowed`. A builder's rename must pass the Index accounts of the current and the new code and the code it read, and the program refuses it otherwise with the new error `MulticastGroupCodeClaimMissing` (154).
  - A builder's rename frees the old code at once. A consumer keyed on the code stops matching the group, and it can match another builder's group that takes the old code.
  - Everyone else keeps the `MULTICAST_ADMIN` check, and the admin's account list does not change.
- SDK
  - New instruction builder `rename_multicast_group_as_builder`. `UpdateMulticastGroupCommand` sends the bond's mirror with every code change to a bonded group that the payer owns, so `doublezero multicast group update --code` works for the builder. A builder change to another field then fails with the builder's message, not with the admin check. A caller that gives the code it read reads nothing, and it sets the new field `builder_bond` to take the builder path. `doublezero multicast group update` sets both from its own read.
