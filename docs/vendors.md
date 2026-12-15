# Vendors

![macchanger-rs -l vmware](images/list.png)

The vendor data comes from the IEEE public registries: [MA-L](https://standards-oui.ieee.org/oui/oui.csv) (24 bit OUIs), [MA-M](https://standards-oui.ieee.org/oui28/mam.csv) (28 bit blocks) and [MA-S](https://standards-oui.ieee.org/oui36/oui36.csv) (36 bit blocks). About 100 MA-L entries are built in (`data/vendors.csv`). The `kind` column (wired, wireless or any) is my own rough tag by vendor, and it's what `-a` uses to pick a vendor of the same kind as the interface. Interfaces are wireless if sysfs has `wireless` or `phy80211` for them, wired if they're ethernet, and other otherwise.

To use the full registries (`update-oui.sh` downloads all three and saves them as one CSV):

```bash
scripts/update-oui.sh                                                        # ~/.local/share/macchanger-rs/oui.csv
sudo /usr/share/macchanger-rs/update-oui.sh /var/lib/macchanger-rs/oui.csv   # system wide, also used under sudo
```

macchanger-rs loads the first of these that exists:

1. `--oui-file PATH` or `MACCHANGER_OUI_FILE`
2. `$XDG_DATA_HOME/macchanger-rs/oui.csv` (default `~/.local/share/macchanger-rs/oui.csv`, also used when `XDG_DATA_HOME` is a relative path)
3. `/var/lib/macchanger-rs/oui.csv`

MA-L, MA-M and MA-S rows are used; other registries in the file (CID, IAB) are skipped. Entries that only come from the full registry are tagged `any`.

An address is looked up by its longest matching prefix: an MA-S block, then an MA-M block, then the OUI. IEEE Registration Authority owns the OUIs these blocks are carved from (`70:b3:d5`, `8c:1f:64` and others), so without the blocks every address in them would show up under that name. `-a` and `-A` only pick from MA-L OUIs, since a random address keeps just the first 24 bits. `-e` keeps the whole prefix of the block an address is in, so the vendor stays the same.

`-l` searches names case-insensitively and also matches prefixes of up to 9 hex digits (`-l 00:50:56`, `-l 005056`, `-l 00:0c`, `-l 70:b3:d5:1`). Blocks are listed right after the OUI they belong to. The rows go to stdout and a `N of M vendors (source)` line to stderr.
