# Contributing

Bug reports, fixes and small features are welcome. Please read the [Code of Conduct](CODE_OF_CONDUCT.md) first.

## Build and test

You need Rust 1.85 or newer.

```bash
make build      # target/release/macchanger-rs
make test       # unit and e2e tests
make check      # cargo fmt --check, clippy -D warnings and the tests, like CI
make e2e        # only the end to end tests in tests/e2e
make netns      # real changes, only inside a throwaway network namespace
make compare    # compare with the original macchanger, if it's installed
```

## Never test on a real interface

Don't test by changing the MAC of an interface you depend on. Use `--dry-run`, or a VM or a throwaway interface (for example a dummy or veth link in a network namespace). The tests in this repo never change a host interface and must stay that way. Real changes only belong in `tests/netns.rs`, which runs inside a new namespace made with `unshare -rn`.

## Code style

* Run `cargo fmt` and `cargo clippy --all-targets -- -D warnings` before you push.
* Keep comments short and only where the code isn't obvious.
* Add a unit or e2e test for anything you fix or add.
* Keep dependencies to a minimum.

## Pull requests

* Keep them small and about one thing.
* Say what changed, why, and how you tested it.
* Update CHANGELOG.md under `[Unreleased]` if users will notice the change.

## Clean-room rule

The original macchanger is GPL and this project is MIT. Don't copy or translate code from macchanger, and don't use its OUI.list file. You can compare how the two behave (`scripts/compare.sh`), but nothing else. Vendor data comes only from the IEEE registry.

## Releases

1. Bump `version` in Cargo.toml and run `cargo build` so Cargo.lock is updated.
2. Move the `[Unreleased]` entries in CHANGELOG.md to a new `[X.Y.Z] - YYYY-MM-DD` section and update the links at the bottom.
3. Commit, then tag, push the tag and start the release:

```bash
git tag -a vX.Y.Z -m "Release vX.Y.Z"
git push origin vX.Y.Z
gh workflow run release.yml --ref vX.Y.Z
```

The release workflow checks that the tag matches Cargo.toml, runs the checks and tests, builds the .deb, .rpm and musl tarball, and creates the GitHub Release with the CHANGELOG section as notes.
