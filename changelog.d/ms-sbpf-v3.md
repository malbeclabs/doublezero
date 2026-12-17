### Changes

- Solana programs
  - The verified build compiles revenue distribution, passport and builder bond as SBPF v3. Solana mainnet and devnet refuse a new deploy of an SBPF v0 program since SIMD-0500.
  - The SBF tests run on Agave 4.5.1 with `cargo-build-sbf` 4.5.0, which Agave no longer ships in its release.
  - Solana mainnet and devnet also refuse an upgrade to an SBPF v0 program, so the older checksummed builds cannot replace the v3 builds after this ships.
