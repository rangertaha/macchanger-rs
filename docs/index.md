# macchanger-rs

[![Build](https://github.com/rangertaha/macchanger-rs/actions/workflows/release.yml/badge.svg)](https://github.com/rangertaha/macchanger-rs/actions/workflows/release.yml) [![Coverage](https://img.shields.io/endpoint?url=https://rangertaha.github.io/macchanger-rs/coverage.json)](https://rangertaha.github.io/macchanger-rs/) [![Release](https://img.shields.io/github/v/release/rangertaha/macchanger-rs)](https://github.com/rangertaha/macchanger-rs/releases/latest) [![crates.io](https://img.shields.io/crates/v/macchanger-rs.svg)](https://crates.io/crates/macchanger-rs) [![Docs](https://img.shields.io/badge/docs-site-blue.svg)](https://rangertaha.github.io/macchanger-rs/) [![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/rangertaha/macchanger-rs/blob/main/LICENSE) [![Rust 1.85+](https://img.shields.io/badge/rust-1.85%2B-orange.svg)](https://www.rust-lang.org) [![Dependencies](https://deps.rs/repo/github/rangertaha/macchanger-rs/status.svg)](https://deps.rs/repo/github/rangertaha/macchanger-rs) [![Downloads](https://img.shields.io/github/downloads/rangertaha/macchanger-rs/total)](https://github.com/rangertaha/macchanger-rs/releases) [![Stars](https://img.shields.io/github/stars/rangertaha/macchanger-rs)](https://github.com/rangertaha/macchanger-rs/stargazers)

A Linux command line tool written in Rust to show and change network interface MAC addresses.

It talks to the kernel directly over rtnetlink and the ethtool ioctl, so it doesn't need `ip` or `ifconfig`.

![macchanger-rs lo](images/show.png)

* Shows the current and permanent (burned-in) MAC, with vendor names
* Fully random MAC (locally administered, unicast)
* Keeps the vendor bytes and randomizes the rest
* Random vendor of the same kind (wired/wireless) or any kind
* Sets a specific MAC or resets to the permanent one
* Lists and searches vendors
* `--dry-run` to see what would change, `--json` for show output
* Refuses multicast and all-zero addresses

Only change MAC addresses on machines and networks you own or are allowed to test.

Setting an address was tested for real on dummy, veth and ifb interfaces in a throwaway user and network namespace (`make netns`), not on real hardware yet. None of those drivers refuses a live change, so for taking the link down and back up a small preload library (`tests/fixtures/ebusy.c`) answers the first change with EBUSY, and the rest runs for real. Showing the current and permanent address was tested on loopback, ethernet, wireless and bridge interfaces.

Source: <https://github.com/rangertaha/macchanger-rs>. MIT license.
