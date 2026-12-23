"""Update or verify the compatibility page from its individually tested rows."""
import argparse
from pathlib import Path
import re

PAGE = Path(__file__).resolve().parents[2] / "docs/app-compatibility.md"
PLATFORMS = ("Linux · LXE", "Windows · WXE", "Android · AXE", "macOS · MXE")


def summarize(text):
    groups = {name: {} for name in PLATFORMS}
    for line in text.splitlines():
        if not line.startswith("| ") or line.count("|") < 6 or line.startswith("| Software |"):
            continue
        fields = [part.strip() for part in line.split("|")[1:-1]]
        if len(fields) != 5:
            raise ValueError(f"Unexpected columns in {line}")
        app, platform, install, usable, task = fields
        if platform not in groups or not app or not task:
            raise ValueError(f"Incomplete or unknown entry in {line}")
        if not {install, usable} <= {"✓", "✗", "?"}:
            raise ValueError(f"Invalid result in {line}")
        name = app.split("](")[0].lstrip("[").casefold()
        if name in groups[platform]:
            raise ValueError(f"Duplicate {platform} result for {app}")
        groups[platform][name] = (install, usable)
    if not all(groups.values()):
        raise ValueError("Missing platform results")
    total = sum(map(len, groups.values()))
    header = [f"**{total} app and platform combinations**"]
    for platform, results in groups.items():
        header.append(f"{len(results)} {platform.split()[0]}")
        print(platform, "entries", len(results),
              "installed", sum(i == "✓" for i, u in results.values()),
              "task passed", sum(u == "✓" for i, u in results.values()),
              "both", sum(i == u == "✓" for i, u in results.values()),
              "task failed", sum(u == "✗" for i, u in results.values()),
              "task unverified", sum(u == "?" for i, u in results.values()))
    return " · ".join(header)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true", help="refresh the row counts")
    args = parser.parse_args()
    text = PAGE.read_text(encoding="utf-8")
    header = summarize(text)
    updated, count = re.subn(r"^\*\*\d+ app and platform combinations\*\*.*$", header,
                             text, flags=re.MULTILINE)
    if count != 1:
        raise SystemExit("Expected one compatibility summary")
    if updated != text:
        if not args.write:
            raise SystemExit(f"Outdated counts. Expected {header}")
        PAGE.write_text(updated, encoding="utf-8")


if __name__ == "__main__":
    main()
