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
WRAPPED = re.compile(r"\bL\($")


def main() -> int:
    table = json.loads(TABLE.read_text(encoding="utf-8"))
    missing: list[str] = []
    unwrapped: list[str] = []
    for path in sorted(SOURCES.glob("*.swift")):
        if path.name == "Localization.swift":
            continue
        inside_doc = False
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if line.strip().startswith("//"):
                continue
            if 'static let body = """' in line or 'static let skillBody = """' in line:
                inside_doc = True
                continue
            if inside_doc:
                if line.strip() == '"""':
                    inside_doc = False
                continue
            for match in LITERAL.finditer(line):
                value = match.group(1)
                if not CHINESE.search(value):
                    continue
                if not WRAPPED.search(line[: match.start()]):
                    unwrapped.append(f"{path.name}:{number} {value!r}")
                elif r"\(" in value:
                    missing.append(f"{path.name}:{number} use format arguments instead of interpolation: {value!r}")
                if value not in table:
                    missing.append(f"{path.name}:{number} {value!r}")
                elif table[value]["en"] == value:
                    missing.append(f"{path.name}:{number} untranslated {value!r}")
    if unwrapped:
        print("Chinese literals not wrapped in L():")
        for item in unwrapped:
            print("  " + item)
    if missing:
        print("Missing or untranslated UI strings:")
        for item in missing:
            print("  " + item)
    if missing or unwrapped:
        return 1
    print(f"localization ok ({len(table)} entries)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
