#!/bin/sh
# Downloads the IEEE MA-L, MA-M and MA-S registries for macchanger-rs and saves
# them as one CSV (one header, then the rows of all three).
# Usage: scripts/update-oui.sh [output path]
set -eu

URLS="https://standards-oui.ieee.org/oui/oui.csv
https://standards-oui.ieee.org/oui28/mam.csv
https://standards-oui.ieee.org/oui36/oui36.csv"
# A relative XDG_DATA_HOME is invalid by the XDG spec, so it is ignored, as macchanger-rs does.
case ${XDG_DATA_HOME:-} in
    /*) DATA=$XDG_DATA_HOME ;;
    *) DATA=$HOME/.local/share ;;
esac
OUT="${1:-$DATA/macchanger-rs/oui.csv}"

if [ -d "$OUT" ]; then
    echo "$OUT is a directory, give the path of the file to save" >&2
    exit 1
fi
mkdir -p "$(dirname "$OUT")"
# Download next to the output so the final mv is an atomic rename, and remove
# the partial files if anything fails. On a signal, clean up and end with that
# signal, so the caller sees it was interrupted (exit status 130 for Ctrl-C).
TMP=
PART=
trap 'rm -f "$TMP" "$PART"' EXIT
for sig in HUP INT TERM; do
    trap 'rm -f "$TMP" "$PART"; trap - EXIT '"$sig"'; kill -'"$sig"' $$' "$sig"
done
TMP=$(mktemp "$OUT.XXXXXX")
PART=$(mktemp "$OUT.XXXXXX")

first=1
for url in $URLS; do
    curl -fsSL -o "$PART" "$url"
    if ! head -n 1 "$PART" | grep -q '^Registry,Assignment,Organization Name'; then
        echo "unexpected response from $url" >&2
        exit 1
    fi
    # Keep the first header only, and don't glue a file without a final
    # newline to the next one.
    if [ "$first" = 1 ]; then
        cat "$PART" > "$TMP"
        first=0
    else
        tail -n +2 "$PART" >> "$TMP"
    fi
    [ -z "$(tail -c 1 "$TMP")" ] || echo >> "$TMP"
done
rm -f "$PART"

# mktemp creates the file 0600, but the system wide copy is read by every user.
chmod 644 "$TMP"
mv "$TMP" "$OUT"
echo "saved $(($(wc -l < "$OUT") - 1)) entries to $OUT"
