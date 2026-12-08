#!/bin/bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "${ROOT_DIR}"

VERSION="$("${ROOT_DIR}/scripts/version.sh")"
COMMITS=$(git rev-list --count HEAD 2>/dev/null || echo 0)

printf 'CLEANX_VERSION = %s\nCLEANX_BUILD_NUMBER = %s\n' "${VERSION}" "${COMMITS}" > macos-app/Version.xcconfig
textutil -convert txt -stdout macos-app/Version.xcconfig >/dev/null 2>&1 || true
echo "macOS app version ${VERSION} (build ${COMMITS})"
