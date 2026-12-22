### Changes

- CI
  - The thin client image (`ghcr.io/malbeclabs/doublezero`) is published from `malbeclabs/doublezero-image-publisher`, which pushes `:testnet` and `:mainnet-beta` once each release reaches that environment's Cloudsmith repo. This repository no longer holds Write on the image: `release.docker.client.publish.yml` and the disabled `release.docker.client.yml` are removed, and `release.docker.client.cleanup.yml` prunes only the devnet image.
