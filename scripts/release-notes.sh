#!/usr/bin/env bash
# Print the CHANGELOG.md section of a version, without its heading: scripts/release-notes.sh 0.4.18
# Fails when the section is missing or empty, so that no release goes out without notes.
set -euo pipefail

version="${1:?usage: release-notes.sh <version>}"
notes="$(awk -v head="## [$version]" '
  /^## / { on = index($0, head) == 1; next }
  on' "$(dirname "$0")/../CHANGELOG.md")"

if ! grep -q '^[^#[:space:]]' <<<"$notes"; then
  echo "CHANGELOG.md has no entries under \"## [$version]\"" >&2
  exit 1
fi
printf '%s\n' "$notes" | sed '/./,$!d'
