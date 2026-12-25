# macchanger-rs

[![Build](https://github.com/rangertaha/macchanger-rs/actions/workflows/release.yml/badge.svg)](https://github.com/rangertaha/macchanger-rs/actions/workflows/release.yml) [![Coverage](https://img.shields.io/endpoint?url=https://rangertaha.github.io/macchanger-rs/coverage.json)](https://rangertaha.github.io/macchanger-rs/) [![Release](https://img.shields.io/github/v/release/rangertaha/macchanger-rs)](https://github.com/rangertaha/macchanger-rs/releases/latest) [![crates.io](https://img.shields.io/crates/v/macchanger-rs.svg)](https://crates.io/crates/macchanger-rs) [![Docs](https://img.shields.io/badge/docs-site-blue.svg)](https://rangertaha.github.io/macchanger-rs/) [![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE) [![Rust 1.85+](https://img.shields.io/badge/rust-1.85%2B-orange.svg)](https://www.rust-lang.org) [![Dependencies](https://deps.rs/repo/github/rangertaha/macchanger-rs/status.svg)](https://deps.rs/repo/github/rangertaha/macchanger-rs) [![Downloads](https://img.shields.io/github/downloads/rangertaha/macchanger-rs/total)](https://github.com/rangertaha/macchanger-rs/releases) [![Stars](https://img.shields.io/github/stars/rangertaha/macchanger-rs)](https://github.com/rangertaha/macchanger-rs/stargazers)

A Linux command line tool written in Rust to show and change network interface MAC addresses.

It talks to the kernel directly over rtnetlink and the ethtool ioctl, so it doesn't need `ip` or `ifconfig`.

![macchanger-rs -r --dry-run lo](docs/images/dry-run.png)

* Shows the current and permanent (burned-in) MAC, with vendor names
* Fully random MAC (locally administered, unicast)
* Keeps the vendor bytes and randomizes the rest
* Random vendor of the same kind (wired/wireless) or any kind
* Sets a specific MAC or resets to the permanent one
* Lists and searches vendors
* `--dry-run` to see what would change, `--json` for show output
* Refuses multicast and all-zero addresses

Only change MAC addresses on machines and networks you own or are allowed to test.

## Requirements

* Linux
* Root or `CAP_NET_ADMIN` to change an address. Showing, listing and `--dry-run` work as a normal user.
* [Rust](https://www.rust-lang.org/tools/install) 1.85 or newer to build it (edition 2024)

The packages don't set any capabilities, so changing an address needs sudo. To run it without sudo, you can give the binary the capability yourself:

```bash
sudo setcap cap_net_admin+ep /usr/bin/macchanger-rs
```

## Installation

Download the .deb, .rpm or tarball for x86_64 or aarch64 from the [Releases](https://github.com/rangertaha/macchanger-rs/releases) page. All of them hold a static binary, so they install on any distribution release.

```bash
sudo apt install ./macchanger-rs_0.1.1_amd64.deb     # Debian, Ubuntu (or _arm64.deb)
sudo dnf install ./macchanger-rs-0.1.1-1.x86_64.rpm  # Fedora, RHEL (or .aarch64.rpm)
```

The packages install the binary to `/usr/bin`, the man page (`man 8 macchanger-rs`), bash, zsh and fish completions, and the vendor subset and `update-oui.sh` to `/usr/share/macchanger-rs`. Check a download against `SHA256SUMS` from the same release.

With cargo:

```bash
cargo install --locked macchanger-rs
```

From source:

```bash
git clone https://github.com/rangertaha/macchanger-rs
cd macchanger-rs
make build        # target/release/macchanger-rs
make deb rpm      # target/dist, needs cargo-deb and cargo-generate-rpm
```

## Usage

Show an interface:

```
$ macchanger-rs lo
Current MAC:   00:00:00:00:00:00 (no address)
Permanent MAC: none
Interface:     lo (index 1, up, other)
```

The same as JSON:

```
$ macchanger-rs --json lo
{
  "interface": "lo",
  "index": 1,
  "up": true,
  "kind": "other",
  "current": {
    "address": "00:00:00:00:00:00",
    "vendor": null,
    "local": false
  },
  "permanent": null
}
```

The JSON fields are stable within 0.x releases. New fields may be added, existing ones won't be renamed or removed.

Preview a random address without changing anything:

```
$ macchanger-rs -r --dry-run lo
Current MAC:   00:00:00:00:00:00 (no address)
Permanent MAC: none
New MAC:       9a:61:83:e2:27:a9 (locally administered) [dry run, not applied]
lo is up. If the driver refuses a live change it would be brought down and back up.
Note: applying this needs root or CAP_NET_ADMIN.
```

Other changes use the same form:

```bash
macchanger-rs -e eth0                     # keep vendor, random ending
macchanger-rs -a wlan0                    # random vendor of the same kind
macchanger-rs -A eth0                     # random vendor of any kind
macchanger-rs -m 02:11:22:33:44:55 eth0   # specific address
macchanger-rs -p eth0                     # back to the permanent address
macchanger-rs -r -b eth0                  # random, without the locally administered bit
```

Bad input is refused:

```
$ macchanger-rs -m 01:00:5e:00:00:01 --dry-run lo
error: 01:00:5e:00:00:01 is a multicast address and can't be used on an interface

$ macchanger-rs -m 02:00:00:00:00:01 lo
error: changing the MAC needs root or CAP_NET_ADMIN. Run with sudo, or grant the capability with `sudo setcap cap_net_admin+ep <path to macchanger-rs>`. Use --dry-run to preview.
```

Results go to stdout and errors to stderr. Exit status is 0 on success, 1 on a runtime error (no such interface, no permission, bad OUI file) and 2 on a usage error (bad option or MAC address). macchanger-rs doesn't color its own output. `NO_COLOR` turns off the colors in `--help` and usage errors.

The address is set with an RTM_NEWLINK message. If the link is up and the driver returns EBUSY, the link is brought down, changed and brought back up, and it prints that it did so. If it can't be brought back up with the new address, the old address is set again and the link brought up with that, and it's an error (exit status 1). If the link still stays down, the error says which address it was left with. Links are not taken down otherwise. Ctrl-C (SIGINT), SIGTERM, SIGHUP and SIGQUIT are held back while the address is being set, so a link that was taken down is brought back up first. Then it prints that it was interrupted and ends with the signal (exit status 130 for Ctrl-C).

Setting an address was tested for real on dummy, veth and ifb interfaces in a throwaway user and network namespace (`make netns`), not on real hardware yet. None of those drivers refuses a live change, so for taking the link down and back up a small preload library (`tests/fixtures/ebusy.c`) answers the first change with EBUSY, and the rest runs for real. Showing the current and permanent address was tested on loopback, ethernet, wireless and bridge interfaces.

## Vendors

![macchanger-rs -l vmware](docs/images/list.png)

The vendor data comes from the IEEE public registries: [MA-L](https://standards-oui.ieee.org/oui/oui.csv) (24 bit OUIs), [MA-M](https://standards-oui.ieee.org/oui28/mam.csv) (28 bit blocks) and [MA-S](https://standards-oui.ieee.org/oui36/oui36.csv) (36 bit blocks). A small MA-L subset of about 100 entries is built in (`data/vendors.csv`). The `kind` column (wired, wireless or any) is my own rough tag by vendor and is what `-a` uses to pick a vendor of the same kind.

To use the full registries, download them (`update-oui.sh` saves all three as one CSV):

```bash
scripts/update-oui.sh                                     # for your user
sudo /usr/share/macchanger-rs/update-oui.sh /var/lib/macchanger-rs/oui.csv   # for everyone, incl. sudo
```

macchanger-rs loads `~/.local/share/macchanger-rs/oui.csv` or else `/var/lib/macchanger-rs/oui.csv` if they exist. You can also point to a file with `--oui-file PATH` or `MACCHANGER_OUI_FILE`. Entries that only come from the full registry are tagged `any`.

An address is looked up by its longest matching prefix, so `70:b3:d5:12:34:56` is named after its MA-S or MA-M block instead of IEEE Registration Authority, which owns the `70:b3:d5` OUI. `-l` lists blocks right after the OUI they belong to and takes prefixes of up to 9 hex digits (`-l 70:b3:d5:1`). `-a` and `-A` only pick from MA-L OUIs. `-e` keeps the whole block prefix, so the vendor stays the same.

## Compatibility with macchanger

macchanger-rs takes the options of [macchanger](https://github.com/alobbs/macchanger) 1.7.0 with the same meaning, so scripts like `macchanger -r eth0` or `macchanger -s eth0 | head -n 1` work after swapping the name. Output uses the same `Current MAC:`, `Permanent MAC:` and `New MAC:` lines, and unknown vendors are shown as `unknown`.

| macchanger | macchanger-rs |
|---|---|
| `-h`, `--help` | same |
| `-V`, `--version` | same, prints `macchanger-rs 0.1.1` |
| `-s`, `--show` | same, adds an `Interface:` line after the two address lines |
| `-e`, `--ending`, `--endding` | same (`--endding` is a hidden alias) |
| `-a`, `--another` | same |
| `-A`, `--another_any` | same (`--another_any` is a hidden alias), plus `--any` |
| `-p`, `--permanent` | same |
| `-r`, `--random` | same |
| `-l`, `--list[=keyword]` | same, `-l keyword` also works |
| `-b`, `--bia` | same, ignored with a warning without `-r` |
| `-m`, `--mac=XX:XX:XX:XX:XX:XX` | same |
| `--rand`, `--sh`, ... | same, long options can be shortened |

Intended differences:

* No permanent address is shown as `none` instead of `00:00:00:00:00:00 (XEROX CORPORATION)`, and locally administered addresses as `locally administered` instead of a vendor lookup.
* `-l` prints `OUI  kind  vendor` lines with a count on stderr instead of numbered sections. The search is case-insensitive and also matches OUIs, and `-l KEYWORD` searches too (macchanger lists everything then).
* Usage errors (unknown option, bad MAC, missing interface) exit with 2 and a short message. macchanger prints its help and exits with 0.
* Two actions at once, like `-r -e`, are an error. macchanger silently picks one.
* Arguments after the interface name are an error. macchanger ignores them.
* Setting the address the interface already has exits with 0 and says `(already set, nothing to do)`. macchanger prints `It's the same MAC!!` and exits with 1.
* MAC addresses can also be written with `-` or `.`, without separators or with one digit bytes, and bad hex digits are refused. Multicast and all-zero addresses are refused before touching the interface.
* Errors start with `error:` instead of `[ERROR]`.

## Compared with macchanger

`scripts/compare.sh` runs the original [macchanger](https://github.com/alobbs/macchanger) 1.7.0 next to macchanger-rs, read-only (`macchanger -s` and `macchanger --list=` only). `make compare` also runs both with every change option on a dummy interface inside a throwaway namespace (`unshare -rn`) and compares the output line by line and the exit status. No code or data was taken from macchanger, only its man page, its help and how it behaves were compared.

| macchanger | macchanger-rs |
|---|---|
| ![macchanger -s lo](docs/images/compare-macchanger.png) | ![macchanger-rs -s lo](docs/images/compare-macchanger-rs.png) |

On my machine (loopback, wired, wireless and a docker bridge):

* The current address matched on all 4 interfaces, and the permanent address matched on the wired and wireless ones.
* Where there's no permanent address (loopback, bridge) macchanger prints `00:00:00:00:00:00 (XEROX CORPORATION)` and macchanger-rs prints `none`. This is on purpose.
* macchanger showed `unknown` for the vendor of both network cards. macchanger-rs with the full IEEE file named both, since the registry is newer. Locally administered addresses are shown as such instead of looked up.

Vendor search, macchanger-rs with the full IEEE file:

| Keyword | macchanger | macchanger-rs | Both | Only macchanger |
|---|---|---|---|---|
| VMware | 4 | 4 | 4 | 0 |
| Intel | 159 | 914 | 157 | 2 |
| Cisco | 146 | 1395 | 146 | 0 |
| Apple | 284 | 1593 | 284 | 0 |

More detail is in the [docs](docs/comparison.md).

## Tests

```bash
make test       # unit and e2e tests
make check      # fmt, clippy and the tests, like CI
make e2e        # only the end to end tests
make netns      # opt-in real changes on dummy, veth and ifb interfaces in a namespace
make compare    # opt-in comparison with macchanger, if it's installed
make coverage   # line coverage with cargo-llvm-cov
```

`make test` doesn't change any interface. It covers address parsing and generation, the netlink message encoding, the CSV parser, the link down/up handling with a fake link, and the CLI with `--dry-run` and read-only show on `lo`. `make netns` runs real changes, but only inside a new user and network namespace made with `unshare -rn`, so it can't see the host's interfaces and doesn't need root. It needs `unshare`, `ip` and unprivileged user namespaces, and skips itself without them. The EBUSY tests also need a C compiler (`cc`).

## Releases

The release workflow is started by hand on a `vX.Y.Z` tag that matches the version in Cargo.toml. It runs the checks and tests, then builds the .deb, .rpm and tarball for x86_64 and aarch64 from a static musl binary, and attaches them with `SHA256SUMS` to a GitHub Release. Nothing builds on a push. The docs site in `docs/` and the coverage badge data are published to GitHub Pages by the same run. See [CHANGELOG.md](CHANGELOG.md).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md). Report security issues as described in [SECURITY.md](SECURITY.md).

## TODO

* Test setting an address on real hardware (wired, wireless, VMs)
* Better wired/wireless tags for vendors in the full IEEE registry

## License

MIT, see [LICENSE](LICENSE).
