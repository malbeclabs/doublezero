PREFIX:=github.com/malbeclabs/doublezero/smartcontract
BUILD:=`git rev-parse --short HEAD`
LDFLAGS=
CLIPPY_FLAGS=-- -Dclippy::all -Dclippy::unreadable_literal -D warnings
env ?= localnet
# Platform-tools (Cargo/rustc) used by cargo build-sbf / test-sbf. The solana 3.0
# program dependency tree pulls edition2024 crates (cpufeatures 0.3 via blake3),
# which require Cargo >= 1.85; agave's default platform-tools (v1.51) ships Cargo
# 1.84.1 and cannot parse them. v1.54 ships a new enough toolchain.
#
# Passing --tools-version is not enough on its own to get v1.54: see the sbf-tools
# target below and the header of scripts/install-sbf-tools.sh.
SBF_TOOLS_VERSION ?= v1.54

# The ledger programs run on the DoubleZero Ledger, so they stay SBPF v0. cargo-build-sbf 4.5 builds v3 by default.
SBF_ARCH ?= v0
ROOT_DIR := $(abspath $(dir $(lastword $(MAKEFILE_LIST)))..)

UNAME_S := $(shell uname -s)

# On macOS, some Rust crates (e.g. blake3) compile C code and need system headers
# from the macOS SDK. By exporting CC and SDKROOT via xcrun, we ensure Apple’s
# clang is used with the correct SDK path. This avoids 'assert.h not found' errors.
ifeq ($(UNAME_S),Darwin)
  export CC      := $(shell xcrun -find clang)
  export SDKROOT := $(shell xcrun --sdk macosx --show-sdk-path)
endif

.PHONY: test
test: test-programs
	cargo test --manifest-path ./sdk/rs/Cargo.toml
	cargo test --manifest-path ./cli/Cargo.toml
	go test ./sdk/go/

.PHONY: test-programs
test-programs: test-sbf
	cargo test --lib \
		-p doublezero-program-common \
		-p doublezero-record \
		-p doublezero-telemetry \
		-p doublezero-serviceability \
		-p doublezero-geolocation

# cargo build-sbf and cargo test-sbf fall back to their built-in platform-tools,
# whose Cargo is too old for this tree, unless the version they are asked for is
# already installed. Install it first rather than let them choose.
.PHONY: sbf-tools
sbf-tools:
	@bash $(ROOT_DIR)/scripts/install-sbf-tools.sh $(SBF_TOOLS_VERSION)

.PHONY: test-sbf
# Run from each program's directory, the way build-programs below does, rather
# than unscoped from here. Two reasons, and only the first is new:
#
#   1. An unscoped cargo test-sbf resolves the whole workspace against the
#      platform-tools rustc, which reports itself as 1.89.0-dev. The workspace
#      now carries crates declaring a higher minimum, aws-sdk-s3 at 1.94.1 and
#      rustler at 1.91, both reached through the offchain crates. Neither is in
#      any program's dependency graph, but resolution fails before the build.
#   2. A `-p` list avoids that resolve and then fails differently: cargo test-sbf
#      builds the .so for the package in the current directory, so with no
#      package there, solana-program-test finds nothing in target/deploy and
#      every test panics with "Program file data not available".
#
# Serviceability runs before telemetry, whose test helper loads the
# serviceability .so through add_program with no processor.
test-sbf: sbf-tools
	cd programs/doublezero-record && cargo test-sbf --arch $(SBF_ARCH) --tools-version $(SBF_TOOLS_VERSION)
	cd programs/doublezero-serviceability && cargo test-sbf --arch $(SBF_ARCH) --tools-version $(SBF_TOOLS_VERSION)
	cd programs/doublezero-telemetry && cargo test-sbf --arch $(SBF_ARCH) --tools-version $(SBF_TOOLS_VERSION)
	cd programs/doublezero-geolocation && cargo test-sbf --arch $(SBF_ARCH) --tools-version $(SBF_TOOLS_VERSION)

.PHONY: lint
lint: lint-programs
	cargo clippy --manifest-path ./sdk/rs/Cargo.toml $(CLIPPY_FLAGS)
	cargo clippy --manifest-path ./cli/Cargo.toml $(CLIPPY_FLAGS)

.PHONY: lint-programs
lint-programs:
	cargo clippy --all-targets \
		-p doublezero-program-common \
		-p doublezero-record \
		-p doublezero-telemetry \
		-p doublezero-serviceability \
		-p doublezero-geolocation \
		$(CLIPPY_FLAGS)

.PHONY: build
build: build-programs
	cargo build $(LDFLAGS) --manifest-path ./sdk/rs/Cargo.toml
	cargo build $(LDFLAGS) --manifest-path ./cli/Cargo.toml

.PHONY: build-programs
build-programs: sbf-tools
	cd programs/doublezero-record && cargo build-sbf --arch $(SBF_ARCH) --tools-version $(SBF_TOOLS_VERSION)
	cd programs/doublezero-serviceability && cargo build-sbf --arch $(SBF_ARCH) --tools-version $(SBF_TOOLS_VERSION)
	cd programs/doublezero-telemetry && cargo build-sbf --arch $(SBF_ARCH) --tools-version $(SBF_TOOLS_VERSION) --features $(env)
	cd programs/doublezero-geolocation && cargo build-sbf --arch $(SBF_ARCH) --tools-version $(SBF_TOOLS_VERSION) --features $(env)

# Serviceability IDL, extracted by shank-cli from the #[account] and ShankType/ShankAccount
# annotations, then reduced by scripts/prune_shank_idl.py to the annotated instructions and the
# types they reach. Install the CLI with `cargo install shank-cli --version 0.4.9 --locked`.
# The IDL names the mainnet program; clients override the address for other environments.
SERVICEABILITY_DIR := programs/doublezero-serviceability
SERVICEABILITY_MAINNET_ID := ser2VaTMAcYTaauMrTSfSrxBaUDq7BLNs2xfUugTAGv
SERVICEABILITY_IDL := $(SERVICEABILITY_DIR)/idl/doublezero_serviceability.json
IDL_RAW_DIR := $(ROOT_DIR)/target/idl-raw

.PHONY: generate-idl
generate-idl:
	@shank idl -r $(SERVICEABILITY_DIR) -o $(IDL_RAW_DIR) -p $(SERVICEABILITY_MAINNET_ID) >/dev/null
	python3 scripts/prune_shank_idl.py $(IDL_RAW_DIR)/doublezero_serviceability.json $(SERVICEABILITY_DIR) $(SERVICEABILITY_IDL)

.PHONY: check-idl
check-idl:
	@shank idl -r $(SERVICEABILITY_DIR) -o $(IDL_RAW_DIR) -p $(SERVICEABILITY_MAINNET_ID) >/dev/null
	@python3 scripts/prune_shank_idl.py $(IDL_RAW_DIR)/doublezero_serviceability.json $(SERVICEABILITY_DIR) $(IDL_RAW_DIR)/pruned.json
	@diff -u $(SERVICEABILITY_IDL) $(IDL_RAW_DIR)/pruned.json \
		|| (echo "IDL is stale: run 'make -C smartcontract generate-idl'" && exit 1)
