# Compared with macchanger

`scripts/compare.sh` runs the original [macchanger](https://github.com/alobbs/macchanger) next to macchanger-rs and compares the output. It's read-only: macchanger is only run as `macchanger -s IFACE` and `macchanger --list=KEYWORD`. The last three bytes of real addresses are hidden unless `SHOW_ADDR=1` is set. `cargo test --test compare -- --ignored` also compares changes, but only on a dummy interface inside a throwaway user and network namespace (`unshare -rn`), so no real interface is touched.

macchanger-rs is a clean-room rewrite. No code or vendor data was taken from macchanger. Only its man page, its help and how it behaves were compared.

```bash
make build
scripts/compare.sh                                        # all interfaces
OUI_FILE=~/.local/share/macchanger-rs/oui.csv scripts/compare.sh lo eth0
cargo test --test compare -- --ignored                    # same checks as a test
```

## Results

Run on Kali Linux (kernel 6.16) with GNU MAC Changer 1.7.0, on loopback, a wired card, a wireless card and a docker bridge.

![macchanger -s lo](images/compare-macchanger.png)

![macchanger-rs -s lo](images/compare-macchanger-rs.png)

Show:

* The current address matched on all 4 interfaces.
* The permanent address matched on the wired and wireless cards.
* Loopback and the bridge have no permanent address. macchanger prints `00:00:00:00:00:00 (XEROX CORPORATION)`, macchanger-rs prints `none`.
* macchanger printed `unknown` for the vendor of both cards. With the full IEEE file, macchanger-rs named both. With only the built-in subset it prints `unknown` for them too, like macchanger.
* For the bridge's locally administered address macchanger prints `unknown`, macchanger-rs prints `locally administered`.
* For a missing interface macchanger prints `[ERROR] Set device name: No such device`, macchanger-rs prints `error: no such interface: NAME`. Both exit with 1.

Vendor search, macchanger-rs with the full IEEE file:

| Keyword | macchanger | macchanger-rs | Both | Only macchanger | Only macchanger-rs |
|---|---|---|---|---|---|
| VMware | 4 | 4 | 4 | 0 | 0 |
| Intel | 159 | 914 | 157 | 2 | 757 |
| Cisco | 146 | 1395 | 146 | 0 | 1249 |
| Apple | 284 | 1593 | 284 | 0 | 1309 |
| Realtek | 0 | 2 | 0 | 0 | 2 |

The extra matches come from the newer registry and from the case-insensitive search. The 2 Intel entries only in macchanger aren't listed under an Intel name in the current IEEE file.

With only the built-in subset, macchanger-rs finds the same 4 VMware OUIs and a few entries for the others.

Changes, on a dummy with the VMware address 00:50:56:01:02:03 in a namespace, for `-s`, no option, `-m`, `--mac=`, `-e`, `--endding`, `-r`, `-r -b`, `-a`, `-A`, `--another_any` and a missing interface:

* The exit status was the same for all of them.
* The `Current MAC:` line was identical, and so was the `New MAC:` line for `-m`. For `-e` the kept vendor bytes and the vendor name matched.
* Every line had the same label in the same 15 character column, in the same order. Show has one more line, `Interface:`, after the two address lines.
* For `-r` macchanger looks the random first bytes up in its list and mostly prints `unknown`, macchanger-rs prints `locally administered`.

## Options

| macchanger 1.7.0 | macchanger-rs | |
|---|---|---|
| `-h`, `--help` | `-h`, `--help` | same |
| `-V`, `--version` | `-V`, `--version` | same option, prints `macchanger-rs VERSION` |
| `-s`, `--show` | `-s`, `--show` | same |
| `-e`, `--ending`, `--endding` | `-e`, `--ending`, `--endding` | same, `--endding` is a hidden alias |
| `-a`, `--another` | `-a`, `--another` | same |
| `-A`, `--another_any` | `-A`, `--another_any`, `--any` | same, `--another_any` is a hidden alias and `--any` is new |
| `-p`, `--permanent` | `-p`, `--permanent` | same |
| `-r`, `--random` | `-r`, `--random` | same |
| `-l`, `--list[=keyword]` | `-l`, `--list [KEYWORD]` | same, the keyword can also follow a space |
| `-b`, `--bia` | `-b`, `--bia` | same, ignored with a warning without `-r` |
| `-m`, `--mac XX:XX:XX:XX:XX:XX` | `-m`, `--mac MAC` | same, more address forms |
| shortened long options (`--rand`) | the same | same, `--a` and `--an` are ambiguous in both |
| | `-n`, `--dry-run`, `-j`, `--json`, `--oui-file` | new |

No option of macchanger is missing and no short option means something else.

## Intended differences

* No permanent address is shown as `none`, and the JSON has `null`, instead of `00:00:00:00:00:00`.
* `-l KEYWORD` is case-insensitive and also matches OUIs. macchanger needs `--list=KEYWORD`, is case-sensitive, and `-l KEYWORD` lists everything.
* `-l` prints `OUI  kind  vendor` lines and a count on stderr, instead of numbered sections.
* Show adds an `Interface:` line with the index, state and kind after the two address lines.
* Usage errors exit with 2 and a short message. macchanger prints its help and exits with 0, even for an unknown option.
* Two actions at once, like `-r -e` or `-s -r`, are a usage error. macchanger silently picks one.
* Arguments after the interface name are a usage error. macchanger ignores them.
* Setting the address the interface already has exits with 0 and says `(already set, nothing to do)`. macchanger prints `It's the same MAC!!` and exits with 1.
* MAC addresses can also be written with `-` or `.`, without separators or with one digit bytes. macchanger needs 17 characters with colons and reads bad hex digits loosely (`5G` becomes `05`), macchanger-rs refuses them.
* Errors start with `error:` instead of `[ERROR]`, warnings with `warning:` instead of `[WARNING]`.
* `-V` prints `macchanger-rs VERSION` only.
* Vendors come from the IEEE registry. `-a` uses the built-in wired/wireless tags.
* `--dry-run`, `--json` and `--oui-file` are new.
* Multicast and all-zero addresses are refused.
* Without root or CAP_NET_ADMIN it stops with an error before touching the interface.
* The link is only taken down if the driver refuses a live change, and it says so.
