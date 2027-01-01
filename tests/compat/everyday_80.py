"""Validate the mixed desktop report. Only count visually assessed attempts."""
import argparse
from collections import Counter
import re

from windows_programs import ROOT, catalog

REPORT = ROOT / "docs/everyday-80.md"
PLATFORMS = "RLAM"


def parse_report(text):
    windows = catalog()
    plan = {}
    names = set()
    attempts = {}
    section = None
    for line in text.splitlines():
        if line.startswith("## "):
            section = None
        if line.strip() == "| Windows | Linux | Android | macOS |":
            section = "plan"
        elif line.startswith("| Nr. |"):
            section = "attempts"
        elif section and line.startswith("|") and not line.startswith("| ---"):
            fields = [s.strip() for s in line.strip("|").split("|")]
            if section == "plan":
                row = len(plan) // 4 + 1
                for platform, cell in zip(PLATFORMS, fields, strict=True):
                    code, name = cell.split(maxsplit=1)
                    if platform == "R":
                        valid = (re.fullmatch(r"R[0-9]{3}", code)
                                 and int(code[1:]) in windows
                                 and windows[int(code[1:])][0] == name)
                    else:
                        valid = code == f"{platform}{row:02}"
                    product = platform, name.casefold()
                    if not valid or code in plan or product in names:
                        raise ValueError(f"invalid plan entry: {cell}")
                    names.add(product)
                    plan[code] = name
            else:
                number, code, source, download, install, start, task, note = fields
                marks = download, install, start, task
                if (number != f"{len(attempts)+1:02}" or code not in plan
                        or code in attempts or not source or not note
                        or set(marks) == {"?"}
                        or not set(marks) <= {"ja", "nein", "?"}
                        or (task == "ja" and start != "ja")):
                    raise ValueError(f"invalid attempt: {line}")
                attempts[code] = marks
    if len(plan) != 80 or not attempts:
        raise ValueError("expected 80 planned programs and a nonempty log")
    return plan, attempts


def parse(text):
    return parse_report(text)[1]


def stage_counts(results, platform=None):
    rows = [marks for code, marks in results.items()
            if platform is None or code[0] == platform]
    counts = {}
    for index, stage in enumerate(("download", "install", "start", "task")):
        column = Counter(row[index] for row in rows)
        counts[stage] = tuple(column[mark] for mark in ("ja", "nein", "?"))
    return counts


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--details", action="store_true",
                        help="include platform counts and programs not yet attempted")
    args = parser.parse_args()
    plan, results = parse_report(REPORT.read_text(encoding="utf-8"))
    print("attempts", len(results), Counter(code[0] for code in results))
    print("stage yes/no/unknown")
    for stage, counts in stage_counts(results).items():
        print(stage, *counts)
    if args.details:
        for platform in PLATFORMS:
            for stage, counts in stage_counts(results, platform).items():
                print(platform, stage, *counts)
        pending = plan.keys() - results.keys()
        print("pending", len(pending))
        for code in sorted(pending):
            print(code, plan[code])
