#!/bin/sh
# Downloads the IEEE MA-L registry (oui.csv) for macchanger-rs.
# Usage: scripts/update-oui.sh [output path]
set -eu

URL="https://standards-oui.ieee.org/oui/oui.csv"
OUT="${1:-${XDG_DATA_HOME:-$HOME/.local/share}/macchanger-rs/oui.csv}"
TMP="$OUT.tmp"

mkdir -p "$(dirname "$OUT")"
curl -fsSL -o "$TMP" "$URL"

if ! head -n 1 "$TMP" | grep -q '^Registry,Assignment,Organization Name'; then
    echo "unexpected response from $URL" >&2
    rm -f "$TMP"
    exit 1
fi

mv "$TMP" "$OUT"
echo "saved $(($(wc -l < "$OUT") - 1)) entries to $OUT"
