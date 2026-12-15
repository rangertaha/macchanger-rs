VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
ARCH    := $(shell uname -m)
DIST    := target/dist

# Set TARGET (e.g. x86_64-unknown-linux-musl) to build and package a static
# binary for that target instead of the host one.
TARGET  ?=
ifeq ($(TARGET),)
BIN          := target/release/macchanger-rs
TARGET_FLAG  :=
else
BIN          := target/$(TARGET)/release/macchanger-rs
TARGET_FLAG  := --target $(TARGET)
endif

.PHONY: build test e2e netns coverage compare assets deb rpm screenshots docs clean

build:
	cargo build --release --locked $(TARGET_FLAG)

test:
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings
	cargo test --locked

e2e:
	cargo test --locked --test e2e

# Real changes on dummy, veth and ifb interfaces in a throwaway namespace (unshare -rn).
netns:
	cargo test --locked --test netns -- --ignored

coverage:
	scripts/coverage-badge.sh target/coverage.json

compare: build
	cargo test --locked --test compare -- --ignored
	BIN=$(BIN) scripts/compare.sh

assets:
	cargo run --locked --quiet --example gen-assets -- target/assets
	gzip -9nf target/assets/macchanger-rs.8

deb: build assets
	mkdir -p $(DIST)
	cargo deb --no-build $(TARGET_FLAG) --output $(DIST)/macchanger-rs_$(VERSION)_$(shell dpkg --print-architecture 2>/dev/null || echo $(ARCH)).deb

rpm: build assets
	mkdir -p $(DIST)
	cargo generate-rpm $(TARGET_FLAG) --output $(DIST)/macchanger-rs-$(VERSION)-1.$(ARCH).rpm

screenshots: build
	scripts/screenshots.sh

docs:
	mdbook build docs

clean:
	cargo clean
