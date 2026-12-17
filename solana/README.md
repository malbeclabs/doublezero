# DoubleZero Solana Contracts

These contracts are a work-in-progress.

To run Solana BPF integration tests, you need to install the Solana CLI and `cargo-build-sbf`, which Agave 4.5 no longer ships:

```shell
cargo install cargo-build-sbf --version 4.5.0 --locked
```

Then run:

```shell
make build-sbf
make test-sbf
```
