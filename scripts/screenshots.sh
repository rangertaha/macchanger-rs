#!/bin/sh
# Regenerates docs/images/*.png. Only uses lo, and macchanger only with -s.
set -eu
BIN=${BIN:-target/release/macchanger-rs}
SHOT="python3 scripts/term_screenshot.py --cols 90 --max-lines 16"
mkdir -p docs/images

$SHOT -o docs/images/show.png --title macchanger-rs --prompt "macchanger-rs lo" -- "$BIN" lo
$SHOT -o docs/images/dry-run.png --title macchanger-rs --prompt "macchanger-rs -r --dry-run lo" -- "$BIN" -r --dry-run lo
$SHOT -o docs/images/list.png --title macchanger-rs --prompt "macchanger-rs -l vmware" -- "$BIN" -l vmware
if command -v macchanger >/dev/null; then
    $SHOT -o docs/images/compare-macchanger.png --title macchanger --prompt "macchanger -s lo" -- macchanger -s lo
    $SHOT -o docs/images/compare-macchanger-rs.png --title macchanger-rs --prompt "macchanger-rs -s lo" -- "$BIN" -s lo
fi
