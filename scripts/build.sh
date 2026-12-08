#!/bin/bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "${ROOT_DIR}"

VERSION="$("${ROOT_DIR}/scripts/version.sh")"
if [ -n "${CLEANX_VERSION:-}" ]; then
  VERSION="${CLEANX_VERSION}"
fi
echo "Building cleanx ${VERSION}"

export CLEANX_BUILD_VERSION="${VERSION}"
export CLEANX_BUILD_COMMITS="$(git rev-list --count HEAD 2>/dev/null || echo 0)"

exec cargo build "$@"
