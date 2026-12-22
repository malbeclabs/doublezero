### Changes

- E2E
  - The backward compatibility test turns off `require-permission-accounts` in the GlobalState that it clones. The test manager has no Permission account in the clone, so with the flag on, each of its writes failed with `NotAllowed`. The test now passes when the source cluster runs in strict mode.
