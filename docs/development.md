# Development

```bash
make build        # release build
make test         # fmt, clippy, unit and e2e tests
make e2e          # end to end tests only
make compare      # opt-in comparison with macchanger
make coverage     # line coverage with cargo-llvm-cov, writes target/coverage.json
make assets       # man page and completions
make deb rpm      # packages in target/dist
make screenshots  # docs/images, only uses lo
make docs         # this site, in target/book
```

The tests never change an interface. Changes are tested with `--dry-run`, and the one real change attempt only runs when the tests have no `CAP_NET_ADMIN`, to check it's refused.

Releases are built by GitHub Actions when a `vX.Y.Z` tag is pushed. The tag has to match the version in Cargo.toml, and the release notes come from that version's section in CHANGELOG.md. The same run measures line coverage and publishes `coverage.json` with this site for the coverage badge.

See [CONTRIBUTING.md](https://github.com/rangertaha/macchanger-rs/blob/main/CONTRIBUTING.md) for the rest.
