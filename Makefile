# macchanger-rs: shows and changes MAC addresses.
# Run `make` (or `make help`) to list targets.

CARGO ?= cargo
VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
ARCH    := $(shell uname -m)
DIST    ?= target/dist

# Set TARGET (e.g. x86_64-unknown-linux-musl) to build and package a static
# binary for that target instead of the host one.
TARGET ?=
ifeq ($(TARGET),)
BIN := target/release/macchanger-rs
TARGET_FLAG :=
else
BIN := target/$(TARGET)/release/macchanger-rs
TARGET_FLAG := --target $(TARGET)
endif

.DEFAULT_GOAL := help
.PHONY: help build install test e2e fmt fmt-check lint check netns coverage compare assets deb rpm screenshots docs clean

help: ## Show this help
	@grep -E '^[a-zA-Z0-9_-]+:.*?## .*$$' $(MAKEFILE_LIST) \
		| sort \
		| awk 'BEGIN {FS = ":.*?## "}; {printf "  \033[36m%-12s\033[0m %s\n", $$1, $$2}'

build: ## Build the release binary (TARGET=... for a static one)
	$(CARGO) build --release --locked $(TARGET_FLAG)

install: ## Install the binary into ~/.cargo/bin
	$(CARGO) install --path . --locked

test: ## Run the unit, integration and e2e tests
	$(CARGO) test --locked

e2e: ## Run only the end to end tests against the built binary
	$(CARGO) test --locked --test e2e

fmt: ## Format the code
	$(CARGO) fmt --all

fmt-check: ## Check the formatting without changing anything
	$(CARGO) fmt --all -- --check

lint: ## Run clippy, denying warnings
	$(CARGO) clippy --all-targets --locked -- -D warnings

check: fmt-check lint test ## Run everything CI runs (fmt, clippy, tests)

# Real changes on dummy, veth and ifb interfaces in a throwaway namespace (unshare -rn).
netns: ## Make real changes, only inside a throwaway network namespace
	$(CARGO) test --locked --test netns -- --ignored

coverage: ## Line coverage badge from target/coverage.json
	scripts/coverage-badge.sh target/coverage.json

compare: build ## Compare with the original macchanger, if it's installed
	$(CARGO) test --locked --test compare -- --ignored
	BIN=$(BIN) scripts/compare.sh

assets: ## Generate the man page and shell completions
	$(CARGO) run --locked --quiet --example gen-assets -- target/assets
	gzip -9nf target/assets/macchanger-rs.8

deb: build assets ## Build the .deb package into DIST
	mkdir -p $(DIST)
	$(CARGO) deb --no-build $(TARGET_FLAG) --output $(DIST)/macchanger-rs_$(VERSION)_$(shell dpkg --print-architecture 2>/dev/null || echo $(ARCH)).deb

rpm: build assets ## Build the .rpm package into DIST
	mkdir -p $(DIST)
	$(CARGO) generate-rpm $(TARGET_FLAG) --output $(DIST)/macchanger-rs-$(VERSION)-1.$(ARCH).rpm

screenshots: build ## Regenerate docs/images, only uses lo
	scripts/screenshots.sh

docs: ## Build the docs site into target/book
	mdbook build docs

clean: ## Remove build output
	$(CARGO) clean
