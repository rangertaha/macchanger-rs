# macchanger-rs

A Linux command line tool written in Rust to show and change network interface MAC addresses.

It talks to the kernel directly over rtnetlink and the ethtool ioctl, so it doesn't need `ip` or `ifconfig`.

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
* [Rust](https://www.rust-lang.org/tools/install) 1.85 or newer (edition 2024)
* Root or `CAP_NET_ADMIN` to change an address. Showing, listing and `--dry-run` work as a normal user.

To run it without sudo, give the binary the capability:

```bash
sudo setcap cap_net_admin+ep target/release/macchanger-rs
```

## Build

```bash
cargo build --release
```

## Usage

Show an interface:

```
$ macchanger-rs lo
Interface:     lo (index 1, up, other)
Current MAC:   00:00:00:00:00:00 (no address)
Permanent MAC: none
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

The address is set with an RTM_NEWLINK message. If the link is up and the driver returns EBUSY, the link is brought down, changed and brought back up, and it prints that it did so. Links are not taken down otherwise.

So far setting an address has only been tested with `--dry-run`. Showing the current and permanent address was tested on loopback, ethernet, wireless and bridge interfaces.

## Vendors

```
$ macchanger-rs -l vmware
00:05:69  wired     VMware, Inc.
00:0c:29  wired     VMware, Inc.
00:1c:14  wired     VMware, Inc.
00:50:56  wired     VMware, Inc.
4 of 101 vendors (built-in subset)
```

The vendor data comes from the [IEEE MA-L public registry](https://standards-oui.ieee.org/oui/oui.csv). A small subset of about 100 entries is built in (`data/vendors.csv`). The `kind` column (wired, wireless or any) is my own rough tag by vendor and is what `-a` uses to pick a vendor of the same kind.

To use the full registry, download it:

```bash
scripts/update-oui.sh
```

This saves `oui.csv` to `~/.local/share/macchanger-rs/oui.csv`, which is loaded automatically. You can also point to a file with `--oui-file PATH` or `MACCHANGER_OUI_FILE`. Entries that only come from the full registry are tagged `any`.

## Tests

```bash
cargo test
```

The tests don't change any interface. They cover address parsing and generation, the netlink message encoding, the CSV parser, and the CLI with `--dry-run` and read-only show on `lo`.

## TODO

* Test setting an address on real hardware (wired, wireless, VMs)
* Better wired/wireless tags for vendors in the full IEEE registry
* MA-M and MA-S registries
* Restore the previous address on failure when the link was taken down
* Man page and shell completions

## License

MIT, see [LICENSE](LICENSE).
