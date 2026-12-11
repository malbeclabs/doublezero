### Changes

- Dependencies
  - `golang.org/x/net` 0.64.0, which fixes the HTTP/2 trailer advisory GO-2026-7052. It needs `golang.org/x/crypto` 0.60.0, `x/sync` 0.25.0, `x/sys` 0.50.0, `x/term` 0.48.0 and `x/text` 0.44.0, so those move too.
