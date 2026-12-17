BUILDER_BOND_PATH = programs/builder-bond/Cargo.toml
PASSPORT_PATH = programs/passport/Cargo.toml
REVENUE_DISTRIBUTION_PATH = programs/revenue-distribution/Cargo.toml

NETWORK ?= mainnet-beta

# Validate NETWORK parameter
ifneq ($(NETWORK),mainnet-beta)
ifneq ($(NETWORK),development)
    $(error NETWORK must be either "mainnet-beta" or "development". Got "$(NETWORK)")
endif
endif

ifeq ($(NETWORK),mainnet-beta)
    CARGO_FEATURES = entrypoint
else
    CARGO_FEATURES = development,entrypoint
endif

.PHONY: clean
clean:
	rm -rf artifacts-* test-ledger
	cargo clean

.PHONY: build-sbf
build-sbf:
	cargo build-sbf --arch v3 --features $(CARGO_FEATURES) --manifest-path $(BUILDER_BOND_PATH)
	cargo build-sbf --arch v3 --features $(CARGO_FEATURES) --manifest-path $(PASSPORT_PATH)
	cargo build-sbf --arch v3 --features $(CARGO_FEATURES) --manifest-path $(REVENUE_DISTRIBUTION_PATH)

artifacts-$(NETWORK):
	DOCKER_BUILDKIT=1 docker build $(DOCKER_BUILD_FLAGS) \
	--build-arg NETWORK=${NETWORK} \
	--platform linux/amd64 \
	--output type=local,dest=./artifacts-${NETWORK} \
	.

.PHONY: build-artifacts
build-artifacts: artifacts-$(NETWORK)

.PHONY: verify-checksums
verify-checksums:
	shasum -a 256 -c programs/sha256sums_$(subst -,_,$(NETWORK)).txt

.PHONY: build-checked-artifacts
build-checked-artifacts: build-artifacts verify-checksums

.PHONY: build-sbf-mock
build-sbf-mock:
	cargo build-sbf --features $(CARGO_FEATURES) --manifest-path mock/swap-sol-2z/Cargo.toml
	cargo build-sbf --features $(CARGO_FEATURES) --manifest-path mock/rewards-integration/Cargo.toml

.PHONY: test-sbf
test-sbf: build-sbf-mock
	cargo test-sbf --arch v3 --features $(CARGO_FEATURES) --manifest-path $(BUILDER_BOND_PATH)
	cargo test-sbf --arch v3 --features $(CARGO_FEATURES) --manifest-path $(PASSPORT_PATH)
	cargo test-sbf --arch v3 --features $(CARGO_FEATURES) --manifest-path $(REVENUE_DISTRIBUTION_PATH)

.PHONY: test-sbf-debug
test-sbf-debug:
	DEBUG=1 $(MAKE) test-sbf

.PHONY: test-lib
test-lib:
	cargo test --lib --features development,offchain

.PHONY: lint
lint:
	cargo fmt --check
	cargo clippy --all-features --all-targets -- -Dwarnings

.PHONY: doc
doc:
	cargo doc --all-features --no-deps --document-private-items

.PHONY: write-checksums
write-checksums:
	$(MAKE) build-artifacts NETWORK=mainnet-beta && \
	$(MAKE) build-artifacts NETWORK=development && \
	shasum -a 256 artifacts-mainnet-beta/*.so > programs/sha256sums_mainnet_beta.txt && \
	shasum -a 256 artifacts-development/*.so > programs/sha256sums_development.txt

# The Docker build's cache mounts outlive `cargo clean` and `--no-cache`. `--no-cache` stops
# Docker from reusing the compile step of an earlier build of the same sources.
.PHONY: clean-write-checksums
clean-write-checksums: clean
	docker builder prune -f --filter type=exec.cachemount --filter description~=doublezero-verified-build-
	$(MAKE) write-checksums DOCKER_BUILD_FLAGS=--no-cache
