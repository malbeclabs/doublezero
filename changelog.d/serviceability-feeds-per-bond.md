### Changes

- Serviceability
  - The bond mirror records how many feeds a bond created and the code of the stream it backs.
  - One bond backs one stream in many metros: `CreateFeed` admits more feeds on a bond that already backs one, if they have the same code, up to 64 feeds. A feed with another code fails with `FeedNotOnBondStream` (146), and a 65th feed fails with `BondFeedLimitReached` (147).
  - `ResumeFeed` and `ActivateFeed` check the bond's stream, so a second-metro feed can resume and activate.
