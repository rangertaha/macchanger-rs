#!/bin/sh
# Downloads the IEEE MA-L registry (oui.csv) for macchanger-rs.
# Usage: scripts/update-oui.sh [output path]
set -eu

URL="https://standards-oui.ieee.org/oui/oui.csv"
OUT="${1:-${XDG_DATA_HOME:-$HOME/.local/share}/macchanger-rs/oui.csv}"

mkdir -p "$(dirname "$OUT")"
# Download next to the output so the final mv is an atomic rename, and remove
# the partial file if anything fails.
TMP=$(mktemp "$OUT.XXXXXX")
trap 'rm -f "$TMP"' EXIT
trap 'exit 1' HUP INT TERM

curl -fsSL -o "$TMP" "$URL"

if ! head -n 1 "$TMP" | grep -q '^Registry,Assignment,Organization Name'; then
    echo "unexpected response from $URL" >&2
    exit 1
fi

# mktemp creates the file 0600, but the system wide copy is read by every user.
chmod 644 "$TMP"
mv "$TMP" "$OUT"
echo "saved $(($(wc -l < "$OUT") - 1)) entries to $OUT"
