#!/bin/bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "${ROOT_DIR}"

BIN="${BIN:-${ROOT_DIR}/target/release/cleanx}"
if [ ! -x "${BIN}" ]; then
  cargo build --release --bin cleanx
fi

echo "binary: ${BIN}"
echo "scope:  ${SCAN_SCOPE:-all}"
echo "root:   ${SCAN_ROOT:-$HOME}"

/usr/bin/time -l "${BIN}" scan --scope "${SCAN_SCOPE:-all}" ${SCAN_ROOT:+--root "${SCAN_ROOT}"} --json \
  > /tmp/cleanx-bench.json 2> /tmp/cleanx-bench.time

python3 - <<'PY'
import json
data = json.load(open('/tmp/cleanx-bench.json'))
print(f"items:      {len(data['items'])}")
print(f"total:      {data['total_mb']:.1f} MB")
print(f"roots:      {len(data['roots'])}")
print(f"warnings:   {len(data['warnings'])}")
PY
grep -E "real|maximum resident" /tmp/cleanx-bench.time || true
