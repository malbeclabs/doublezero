ARG RUST_VERSION=1.99
ARG SOLANA_VERSION=v4.5.1
ARG CARGO_BUILD_SBF_VERSION=4.5.0

FROM rust:${RUST_VERSION}-slim AS builder

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential \
    curl \
    libssl-dev \
    make \
    pkg-config

ARG SOLANA_VERSION
RUN sh -c "$(curl -sSfL https://release.anza.xyz/${SOLANA_VERSION}/install)"
ENV PATH="/root/.local/share/solana/install/active_release/bin:${PATH}"
RUN solana --version

ARG CARGO_BUILD_SBF_VERSION
RUN cargo install cargo-build-sbf --version ${CARGO_BUILD_SBF_VERSION} --locked

WORKDIR /build

COPY rust-toolchain.toml Cargo.toml Cargo.lock Makefile ./
COPY programs ./programs
COPY crates ./crates
COPY mock ./mock

RUN --mount=type=cache,id=doublezero-verified-build-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=doublezero-verified-build-cargo-git,target=/usr/local/cargo/git \
    cargo fetch --locked

ARG NETWORK
# Cache the SBF platform-tools toolchain (~470MB, fetched by cargo build-sbf into
# ~/.cache/solana) so rebuilds reuse it instead of re-downloading it every time.
# `target` is a cache mount shared across networks. It is locked so concurrent
# builds cannot interleave, and each program is copied by name rather than
# globbing a stale .so from another network's build.
RUN --mount=type=cache,id=doublezero-verified-build-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=doublezero-verified-build-cargo-git,target=/usr/local/cargo/git \
    --mount=type=cache,id=doublezero-verified-build-target,target=/build/target,sharing=locked \
    --mount=type=cache,id=doublezero-verified-build-platform-tools,target=/root/.cache/solana \
    set -e; \
    mkdir "artifacts-${NETWORK}"; \
    NETWORK=${NETWORK} make build-sbf; \
    cp target/deploy/doublezero_builder_bond.so \
        target/deploy/doublezero_passport.so \
        target/deploy/doublezero_revenue_distribution.so \
        "artifacts-${NETWORK}/"

FROM scratch AS artifacts
ARG NETWORK
COPY --from=builder /build/artifacts-${NETWORK}/*.so /
