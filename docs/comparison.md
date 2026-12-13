# Compared with macchanger

`scripts/compare.sh` runs the original [macchanger](https://github.com/alobbs/macchanger) next to macchanger-rs and compares the output. It's read-only: macchanger is only run as `macchanger -s IFACE` and `macchanger --list=KEYWORD`. The last three bytes of real addresses are hidden unless `SHOW_ADDR=1` is set.

macchanger-rs is a clean-room rewrite. No code or vendor data was taken from macchanger. Only its documented options and its output were compared.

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

## Intended differences

* No permanent address is shown as `none`, and the JSON has `null`, instead of `00:00:00:00:00:00`.
* `-l KEYWORD` is case-insensitive and also matches OUIs. macchanger needs `--list=KEYWORD`, is case-sensitive, and `-l KEYWORD` lists everything.
* Vendors come from the IEEE registry. `-a` uses the built-in wired/wireless tags.
* `--dry-run`, `--json` and `--oui-file` are new.
* Multicast and all-zero addresses are refused.
* Without root or CAP_NET_ADMIN it stops with an error before touching the interface.
* The link is only taken down if the driver refuses a live change, and it says so.
