#!/usr/bin/env python3
"""Fail when a Chinese UI literal has no entry in Localization.json."""
import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
SOURCES = ROOT / "macos-app" / "Sources" / "CleanX"
TABLE = ROOT / "macos-app" / "Resources" / "Localization.json"

CHINESE = re.compile(r"[一-鿿]")
LITERAL = re.compile(r'"((?:[^"\\]|\\.)*)"')


def main() -> int:
    table = json.loads(TABLE.read_text(encoding="utf-8"))
    missing: list[str] = []
    for path in sorted(SOURCES.glob("*.swift")):
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if line.strip().startswith("//"):
                continue
            for match in LITERAL.finditer(line):
                value = match.group(1)
                if not CHINESE.search(value):
                    continue
                if value not in table:
                    missing.append(f"{path.name}:{number} {value!r}")
                elif table[value]["en"] == value:
                    missing.append(f"{path.name}:{number} untranslated {value!r}")
    if missing:
        print("Missing or untranslated UI strings:")
        for item in missing:
            print("  " + item)
        return 1
    print(f"localization ok ({len(table)} entries)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
