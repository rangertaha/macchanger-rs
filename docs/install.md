# Installation

## Packages

Download the .deb, .rpm or tarball for x86_64 or aarch64 from the [Releases](https://github.com/rangertaha/macchanger-rs/releases) page. All of them hold a static musl binary. Check it against `SHA256SUMS` from the same release:

```bash
sha256sum -c SHA256SUMS --ignore-missing
sudo apt install ./macchanger-rs_0.1.1_amd64.deb     # Debian, Ubuntu (or _arm64.deb)
sudo dnf install ./macchanger-rs-0.1.1-1.x86_64.rpm  # Fedora, RHEL (or .aarch64.rpm)
```

Release artifacts built while the repository is public also have build provenance attestations:

```bash
gh attestation verify macchanger-rs_0.1.1_amd64.deb --repo rangertaha/macchanger-rs
```

The packages install:

* `/usr/bin/macchanger-rs`
* `/usr/share/man/man8/macchanger-rs.8.gz`
* bash, zsh and fish completions
* `/usr/share/macchanger-rs/vendors.csv` and `update-oui.sh`
* `/usr/share/doc/macchanger-rs/` (README, CHANGELOG, LICENSE)

They don't set any capabilities, so changing an address needs root. If you want it to work without sudo:

```bash
sudo setcap cap_net_admin+ep /usr/bin/macchanger-rs
```

## Cargo

```bash
cargo install --locked macchanger-rs
```

## From source

Needs Rust 1.85 or newer.

```bash
git clone https://github.com/rangertaha/macchanger-rs
cd macchanger-rs
make build    # target/release/macchanger-rs
make assets   # man page and completions in target/assets
make deb rpm  # target/dist, needs cargo-deb and cargo-generate-rpm
```
