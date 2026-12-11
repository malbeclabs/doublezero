### Changes

- Serviceability
  - `CreateFeed` checks the exchange of a bonded feed. The exchange must be an Exchange account of the program, and its status must be activated. A missing account, an account of another type, or a suspended exchange fails with the new error `FeedExchangeInvalid` (152). Before, a made-up exchange took one of the bond's 64 feed slots for good. A catalog feed is not checked, and the program reads its accounts as before.
  - A bonded `CreateFeed` must pass the Exchange account. The shared `create_feed` builder, which the SDK and the CLI use, sends it after the Permission account. A program from before the check ignores that account, so upgrade the clients first. The program refuses a bonded create from a client that does not send the account. A catalog create sends the same accounts as before.
