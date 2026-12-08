#!/bin/bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "${ROOT_DIR}"

VERSION="$("${ROOT_DIR}/scripts/version.sh")"
COMMITS=$(git rev-list --count HEAD 2>/dev/null || echo 0)

printf 'CLEANX_VERSION = %s\nCLEANX_BUILD_NUMBER = %s\n' "${VERSION}" "${COMMITS}" > macos-app/Version.xcconfig

if [ -n "${GITHUB_OUTPUT:-}" ]; then
  printf 'version=%s\nbuild=%s\n' "${VERSION}" "${COMMITS}" >> "${GITHUB_OUTPUT}"
fi
if [ -n "${GITHUB_ENV:-}" ]; then
  printf 'CLEANX_VERSION=%s\nCLEANX_BUILD_NUMBER=%s\n' "${VERSION}" "${COMMITS}" >> "${GITHUB_ENV}"
fi

echo "macOS app version ${VERSION} (build ${COMMITS})"
