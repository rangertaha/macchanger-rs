#!/bin/sh
# Runs the tests with cargo-llvm-cov and writes a shields.io endpoint file.
# Usage: scripts/coverage-badge.sh [output path]   (default target/coverage.json)
set -eu
OUT=${1:-target/coverage.json}
mkdir -p "$(dirname "$OUT")" target
cargo llvm-cov --locked --json --summary-only --output-path target/llvm-cov.json
pct=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["data"][0]["totals"]["lines"]["percent"])' target/llvm-cov.json)
pct=$(printf '%.0f' "$pct")
if [ "$pct" -ge 90 ]; then color=brightgreen
elif [ "$pct" -ge 80 ]; then color=green
elif [ "$pct" -ge 70 ]; then color=yellowgreen
elif [ "$pct" -ge 60 ]; then color=yellow
else color=red
fi
printf '{"schemaVersion":1,"label":"coverage","message":"%s%%","color":"%s"}\n' "$pct" "$color" > "$OUT"
cat "$OUT"
