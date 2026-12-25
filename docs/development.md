# Development

```bash
make build        # release build
make test         # unit and e2e tests
make check        # fmt, clippy and the tests, like CI
make e2e          # end to end tests only
make netns        # opt-in real changes in a throwaway network namespace
make compare      # opt-in comparison with macchanger
make coverage     # line coverage with cargo-llvm-cov, writes target/coverage.json
make assets       # man page and completions
make deb rpm      # packages in target/dist
make screenshots  # docs/images, only uses lo
make docs         # this site, in target/book
```

`make test` never changes an interface. Changes are tested with `--dry-run`, and the one real change attempt only runs when the tests have no `CAP_NET_ADMIN`, to check it's refused.

`make netns` makes real changes on dummy, veth and ifb interfaces, but only inside a new user and network namespace (`unshare -rn`). The host's interfaces aren't visible there and no root is needed. It needs `unshare`, `ip` and unprivileged user namespaces, and skips itself without them. The EBUSY tests also need a C compiler (`cc`).

Releases are built by GitHub Actions, started by hand on a `vX.Y.Z` tag with `gh workflow run release.yml --ref vX.Y.Z`. The tag has to match the version in Cargo.toml, and the release notes come from that version's section in CHANGELOG.md. The same run measures line coverage and publishes `coverage.json` with this site for the coverage badge.

See [CONTRIBUTING.md](https://github.com/rangertaha/macchanger-rs/blob/main/CONTRIBUTING.md) for the rest.
