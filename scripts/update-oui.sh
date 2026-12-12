#!/bin/sh
# Downloads the IEEE MA-L registry (oui.csv) for macchanger-rs.
# Usage: scripts/update-oui.sh [output path]
set -eu

URL="https://standards-oui.ieee.org/oui/oui.csv"
OUT="${1:-${XDG_DATA_HOME:-$HOME/.local/share}/macchanger-rs/oui.csv}"

mkdir -p "$(dirname "$OUT")"
# Download next to the output so the final mv is an atomic rename, and remove
# the partial file if anything fails. On a signal, clean up and end with that
# signal, so the caller sees it was interrupted (exit status 130 for Ctrl-C).
TMP=
trap 'rm -f "$TMP"' EXIT
for sig in HUP INT TERM; do
    trap 'rm -f "$TMP"; trap - EXIT '"$sig"'; kill -'"$sig"' $$' "$sig"
done
TMP=$(mktemp "$OUT.XXXXXX")

curl -fsSL -o "$TMP" "$URL"

if ! head -n 1 "$TMP" | grep -q '^Registry,Assignment,Organization Name'; then
    echo "unexpected response from $URL" >&2
    exit 1
fi

# mktemp creates the file 0600, but the system wide copy is read by every user.
chmod 644 "$TMP"
mv "$TMP" "$OUT"
echo "saved $(($(wc -l < "$OUT") - 1)) entries to $OUT"
