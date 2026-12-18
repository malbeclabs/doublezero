### Changes

- Onchain
  - `CreateSubscribeUser` refuses a multicast user that has no group role and no feed. Before, a call with `publisher` and `subscriber` both false on a public group created a user that held a device slot and a pass slot but joined no group.
