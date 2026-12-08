#!/bin/bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "${ROOT_DIR}"

if [ -n "${VERSION:-}" ]; then
  echo "${VERSION}"
  exit 0
fi

if ! git rev-parse --git-dir >/dev/null 2>&1; then
  echo "0.1.0"
  exit 0
fi

BASE=$(git tag --list 'v*' --sort=-v:refname | head -1)
if [ -n "${BASE}" ]; then
  COMMITS=$(git rev-list --count "${BASE}..HEAD")
  PATCH=${BASE#v}
  MAJOR=$(echo "${PATCH}" | cut -d. -f1)
  MINOR=$(echo "${PATCH}" | cut -d. -f2)
  BUILD=$(echo "${PATCH}" | cut -d. -f3)
  echo "${MAJOR}.${MINOR}.$((BUILD + COMMITS))"
else
  echo "0.1.$(git rev-list --count HEAD)"
fi
