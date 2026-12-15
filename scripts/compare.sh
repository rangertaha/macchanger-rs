#!/bin/sh
# Compares macchanger-rs with the original macchanger, read-only.
# macchanger is only run as `macchanger -s IFACE` and `macchanger --list=KEYWORD`.
#
# Usage: scripts/compare.sh [iface...]
#   BIN       macchanger-rs binary (default target/release/macchanger-rs)
#   KEYWORDS  vendor search terms (default "VMware Intel Cisco Apple Realtek")
#   OUI_FILE  full IEEE oui.csv for macchanger-rs (default: built-in subset)
#   SHOW_ADDR set to 1 to print full addresses (default: last 3 bytes hidden)
set -eu

BIN=${BIN:-target/release/macchanger-rs}
KEYWORDS=${KEYWORDS:-"VMware Intel Cisco Apple Realtek"}
SHOW_ADDR=${SHOW_ADDR:-0}

command -v macchanger >/dev/null || { echo "macchanger is not installed" >&2; exit 1; }
[ -x "$BIN" ] || { echo "build first: cargo build --release" >&2; exit 1; }

# Passed in the environment, so a path with spaces stays one argument.
if [ -n "${OUI_FILE:-}" ]; then
    MACCHANGER_OUI_FILE=$OUI_FILE
    export MACCHANGER_OUI_FILE
fi

[ $# -gt 0 ] || set -- $(ls /sys/class/net)

mask() {
    if [ "$SHOW_ADDR" = 1 ] || [ "$1" = none ]; then echo "$1"; else echo "$1" | cut -d: -f1-3 | sed 's/$/:xx:xx:xx/'; fi
}

# Formats "address|note" for display.
show() {
    a=${1%%|*}; n=${1#*|}
    if [ -n "$n" ]; then echo "$(mask "$a") ($n)"; else mask "$a"; fi
}

# Prints "address|note" for a "Label: address (note)" line.
field() {
    sed -n "s/^$1 *\([0-9a-f:]\{17\}\|none\) *(\{0,1\}\([^]]*\))\{0,1\}.*/\1|\2/p" | sed 's/)[^)]*$//' | head -n 1
}

echo "== show (-s), 'none' counts as 00:00:00:00:00:00"
for ifc in "$@"; do
    theirs=$(macchanger -s "$ifc" 2>&1) || { echo "$ifc: macchanger failed: $theirs"; continue; }
    ours=$("$BIN" "$ifc" 2>&1) || { echo "$ifc: macchanger-rs failed: $ours"; continue; }
    for label in "Current MAC:" "Permanent MAC:"; do
        t=$(echo "$theirs" | field "$label")
        o=$(echo "$ours" | field "$label")
        ta=${t%%|*}; oa=${o%%|*}
        na=$oa; [ "$na" = none ] && na=00:00:00:00:00:00
        if [ "$ta" = "$na" ]; then same=same; else same=DIFFERENT; fi
        printf '%-10s %-14s %-9s macchanger: %s  macchanger-rs: %s\n' \
            "$ifc" "$label" "$same" "$(show "$t")" "$(show "$o")"
    done
done

echo
echo "== vendor search (-l)"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for k in $KEYWORDS; do
    macchanger --list="$k" | awk '/^[0-9]+ - /{print $3}' | sort -u > "$tmp/theirs"
    "$BIN" -l "$k" 2>/dev/null | awk '{print $1}' | sort -u > "$tmp/ours"
    printf '%-10s macchanger: %5d  macchanger-rs: %5d  both: %5d  only macchanger: %5d  only macchanger-rs: %5d\n' "$k" \
        "$(wc -l < "$tmp/theirs")" "$(wc -l < "$tmp/ours")" \
        "$(comm -12 "$tmp/theirs" "$tmp/ours" | wc -l)" \
        "$(comm -23 "$tmp/theirs" "$tmp/ours" | wc -l)" \
        "$(comm -13 "$tmp/theirs" "$tmp/ours" | wc -l)"
done
