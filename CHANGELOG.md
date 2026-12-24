# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.1] - 2026-12-24

First release with packages. 0.1.0 was tagged, but its packages were never built. The features are
listed under 0.1.0 in the [changelog](https://github.com/rangertaha/macchanger-rs/blob/main/CHANGELOG.md).

### Changed

- `make` without a target lists the targets.

## [0.1.0] - 2026-12-15

### Added

- Show the current and permanent MAC, as text or JSON
- Random, vendor keeping, random vendor, specific and permanent addresses
- Sets the address over rtnetlink and only takes the link down if the driver needs it
- Ctrl-C or SIGTERM while the link is down waits until it is back up
- Refuses multicast and all-zero addresses
- Clear error without root or CAP_NET_ADMIN
- `--dry-run` for every change
- Vendor list from the IEEE OUI registry, with a small built-in subset and `scripts/update-oui.sh`
- Takes macchanger 1.7.0's options, including `--endding`, `--another_any` and shortened long options like `--rand`, and prints the same `Current MAC:`, `Permanent MAC:` and `New MAC:` lines
- Man page and bash, zsh and fish completions
- .deb, .rpm and tarball builds for x86_64 and aarch64, all with a static musl binary
- MA-M (28 bit) and MA-S (36 bit) registries. `update-oui.sh` downloads them with MA-L into one CSV, addresses are looked up by their longest matching prefix, and `-l` matches prefixes of up to 9 hex digits

### Fixed

- An option given more than once is accepted like in macchanger, and the last value wins, instead of being a usage error
- A relative `XDG_DATA_HOME` is ignored, as the XDG spec says, by macchanger-rs and `update-oui.sh`, instead of being used relative to the current directory
- `scripts/compare.sh` loads an `OUI_FILE` whose path has a space in it
- `update-oui.sh` refuses a directory as the output path instead of saving the file in it under a random name
- A failed write to stdout, or a closed pipe, while the link is down no longer stops the old address from being restored
- `-e` keeps the whole prefix of an address in an MA-M or MA-S block, so the vendor stays the same
- A link that was taken down for the change and won't come back up with the new address gets its old address back and is brought up again, instead of being left down

[Unreleased]: https://github.com/rangertaha/macchanger-rs/compare/v0.1.1...HEAD
[0.1.1]: https://github.com/rangertaha/macchanger-rs/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/rangertaha/macchanger-rs/releases/tag/v0.1.0
