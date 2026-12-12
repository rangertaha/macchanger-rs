# Vendors

![macchanger-rs -l vmware](images/list.png)

The vendor data comes from the [IEEE MA-L public registry](https://standards-oui.ieee.org/oui/oui.csv). About 100 entries are built in (`data/vendors.csv`). The `kind` column (wired, wireless or any) is my own rough tag by vendor, and it's what `-a` uses to pick a vendor of the same kind as the interface. Interfaces are wireless if sysfs has `wireless` or `phy80211` for them, wired if they're ethernet, and other otherwise.

To use the full registry:

```bash
scripts/update-oui.sh                                                        # ~/.local/share/macchanger-rs/oui.csv
sudo /usr/share/macchanger-rs/update-oui.sh /var/lib/macchanger-rs/oui.csv   # system wide, also used under sudo
```

macchanger-rs loads the first of these that exists:

1. `--oui-file PATH` or `MACCHANGER_OUI_FILE`
2. `$XDG_DATA_HOME/macchanger-rs/oui.csv` (default `~/.local/share/macchanger-rs/oui.csv`)
3. `/var/lib/macchanger-rs/oui.csv`

Only MA-L (24 bit) rows are used. Entries that only come from the full registry are tagged `any`.

`-l` searches names case-insensitively and also matches OUIs (`-l 00:50:56`, `-l 005056`, `-l 00:0c`, `-l 000c`). The rows go to stdout and a `N of M vendors (source)` line to stderr.
