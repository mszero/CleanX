#!/bin/bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "${ROOT_DIR}"

if [ -n "${VERSION:-}" ]; then
  echo "${VERSION}"
  exit 0
fi

# Source archives and shallow clones may not have the release tag.
BASE="$(git describe --tags --abbrev=0 --match 'v[0-9]*.[0-9]*.[0-9]*' HEAD 2>/dev/null || true)"
if [[ "$BASE" =~ ^v([1-9][0-9]*)\.([0-9]+)\.([0-9]+)$ ]]; then
  COMMITS="$(git rev-list --count "$BASE..HEAD")"
  echo "${BASH_REMATCH[1]}.${BASH_REMATCH[2]}.$((10#${BASH_REMATCH[3]} + COMMITS))"
else
  echo '1.0.0'
fi
