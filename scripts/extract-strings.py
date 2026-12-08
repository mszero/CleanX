#!/usr/bin/env python3
"""Collect Chinese user-facing literals from the SwiftUI sources into a JSON table."""
import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
SOURCES = ROOT / "macos-app" / "Sources" / "CleanX"
OUTPUT = ROOT / "macos-app" / "Resources" / "Localization.json"

CHINESE = re.compile(r"[一-鿿]")
LITERAL = re.compile(r'"((?:[^"\\]|\\.)*)"')


def collect() -> list[str]:
    found: set[str] = set()
    for path in sorted(SOURCES.glob("*.swift")):
        text = path.read_text(encoding="utf-8")
        for line in text.splitlines():
            stripped = line.strip()
            if stripped.startswith("//"):
                continue
            for match in LITERAL.finditer(line):
                value = match.group(1)
                if CHINESE.search(value):
                    found.add(value)
    return sorted(found)


def main() -> int:
    values = collect()
    existing: dict[str, dict[str, str]] = {}
    if OUTPUT.exists():
        existing = json.loads(OUTPUT.read_text(encoding="utf-8"))

    table: dict[str, dict[str, str]] = {}
    for value in values:
        entry = existing.get(value) or {}
        table[value] = {
            "zh-Hans": value,
            "en": entry.get("en", value),
        }

    OUTPUT.parent.mkdir(parents=True, exist_ok=True)
    OUTPUT.write_text(
        json.dumps(table, ensure_ascii=False, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
    )
    pending = [value for value, entry in table.items() if entry["en"] == value]
    print(f"{len(values)} strings -> {OUTPUT.relative_to(ROOT)}")
    if pending:
        print(f"{len(pending)} still need an English translation")
    return 0


if __name__ == "__main__":
    sys.exit(main())
