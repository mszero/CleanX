#!/usr/bin/env python3
"""Fail when a workflow uses a mutable action tag instead of a commit SHA."""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
WORKFLOWS = ROOT / ".github" / "workflows"
USES = re.compile(r"^\s*-?\s*uses:\s*(\S+)", re.MULTILINE)
PINNED = re.compile(r"@[0-9a-f]{40}$")


def main() -> int:
    bad = []
    for path in sorted(WORKFLOWS.glob("*.yml")):
        text = path.read_text(encoding="utf-8")
        for match in USES.finditer(text):
            ref = match.group(1)
            if ref.startswith("./") or ref.startswith("docker://"):
                continue
            if not PINNED.search(ref):
                line = text[: match.start()].count("\n") + 1
                bad.append(f"{path.name}:{line} {ref}")
    if bad:
        print("Unpinned actions (use a 40-character commit SHA):")
        for item in bad:
            print("  " + item)
        return 1
    print("all workflow actions are pinned to commit SHAs")
    return 0


if __name__ == "__main__":
    sys.exit(main())
