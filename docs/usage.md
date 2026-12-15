# Usage

```
macchanger-rs [OPTIONS] [INTERFACE]
```

| Option | What it does |
|---|---|
| `-s`, `--show` | Show the current and permanent MAC (default) |
| `-e`, `--ending` | Keep the vendor bytes and randomize the rest |
| `-a`, `--another` | Random vendor of the same kind (wired/wireless) |
| `-A`, `--any` | Random vendor of any kind |
| `-r`, `--random` | Fully random locally administered unicast MAC |
| `-p`, `--permanent` | Reset to the permanent (burned-in) MAC |
| `-m`, `--mac MAC` | Set a specific MAC |
| `-l`, `--list [KEYWORD]` | List known vendors, optionally filtered by name or OUI |
| `-b`, `--bia` | With `-r`, clear the locally administered bit |
| `-n`, `--dry-run` | Print what would change without changing anything |
| `-j`, `--json` | JSON output for show |
| `--oui-file PATH` | IEEE oui.csv to load on top of the built-in subset |

The options are the same as macchanger 1.7.0's. `--endding` is accepted for `--ending` and `--another_any` for `-A`, long options can be shortened as long as they are unambiguous (`--rand`), and `-b` without `-r` is ignored with a warning. See [Compared with macchanger](comparison.md) for the differences.

MAC addresses can be written as `00:11:22:aa:bb:cc`, `00-11-22-aa-bb-cc`, `0011.22aa.bbcc` or `001122aabbcc`.

## Show

![macchanger-rs lo](images/show.png)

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

`kind` is `wired`, `wireless` or `other`. `current` and `permanent` are `null` when there's no address. The JSON fields are stable within 0.x releases: new fields may be added, existing ones won't be renamed or removed.

## Change

![macchanger-rs -r --dry-run lo](images/dry-run.png)

```bash
macchanger-rs -e eth0                     # keep vendor, random ending
macchanger-rs -a wlan0                    # random vendor of the same kind
macchanger-rs -A eth0                     # random vendor of any kind
macchanger-rs -m 02:11:22:33:44:55 eth0   # specific address
macchanger-rs -p eth0                     # back to the permanent address
macchanger-rs -r -b eth0                  # random, without the locally administered bit
```

Changing an address needs root or `CAP_NET_ADMIN`. Without them it stops before touching the interface:

```
$ macchanger-rs -m 02:00:00:00:00:01 lo
error: changing the MAC needs root or CAP_NET_ADMIN. Run with sudo, or grant the capability with `sudo setcap cap_net_admin+ep <path to macchanger-rs>`. Use --dry-run to preview.
```

The address is set with an RTM_NEWLINK message. If the link is up and the driver returns EBUSY, the link is brought down, changed and brought back up, and it prints that it did so. If it can't be brought back up with the new address, the old address is set again and the link brought up with that, and it's an error (exit status 1). If the link still stays down, the error says which address it was left with. Links are not taken down otherwise. Ctrl-C (SIGINT), SIGTERM, SIGHUP and SIGQUIT are held back while the address is being set, so a link that was taken down is brought back up first. Then it prints that it was interrupted and ends with the signal (exit status 130 for Ctrl-C). Multicast and all-zero addresses are refused.

## Output and exit status

Results go to stdout, errors and the `-l` summary line to stderr.

* 0: success
* 1: runtime error (no such interface, no permission, bad OUI file)
* 2: usage error (bad option or MAC address)

macchanger-rs doesn't color its own output. `NO_COLOR` turns off the colors in `--help` and usage errors.
