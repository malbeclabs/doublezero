### Breaking

- Onchain
  - `CreateMulticastGroup` and `UpdateMulticastGroup` refuse a code that has a non-ASCII character. Before, any Unicode letter or digit was valid, so a code with a Cyrillic `а` and a code with a Latin `a` made two different claims. A group that already has a non-ASCII code keeps it, and cannot change to another non-ASCII code.

### Changes

- Onchain
  - The code claim of a multicast group now covers every code, because a code has only ASCII characters and the claim folds ASCII case.
