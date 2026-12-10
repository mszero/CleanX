#!/bin/bash
# Compiles the app's pure button logic together with its checks.
#
# The Xcode project has no test target, so XCTest is not available. swiftc allows
# top-level expressions only in a file named main.swift, so the checks are copied
# under that name before compiling.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$(mktemp -d)"
trap 'rm -rf "${OUT}"' EXIT

cp "${ROOT_DIR}/macos-app/Tests/SelectionLogicTests.swift" "${OUT}/main.swift"
swiftc -o "${OUT}/selection-tests" \
  "${OUT}/main.swift" \
  "${ROOT_DIR}/macos-app/Sources/CleanX/SelectionLogic.swift"

"${OUT}/selection-tests"
