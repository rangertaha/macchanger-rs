#!/bin/sh
# Prints the CHANGELOG.md section for a version: scripts/release-notes.sh 0.1.0
set -eu
version=${1:?usage: release-notes.sh VERSION}
notes=$(awk -v v="$version" '
    /^## \[/ { if (found) exit; if (index($0, "## [" v "]") == 1) { found = 1; next } }
    found && /^\[[^]]+\]: / { exit }
    found { print }
' "${2:-CHANGELOG.md}" | sed -e '/./,$!d')
[ -n "$notes" ] || { echo "no CHANGELOG.md section for $version" >&2; exit 1; }
printf '%s\n' "$notes"
