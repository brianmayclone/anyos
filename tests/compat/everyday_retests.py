"""Check the 0.6.10009 retests against the original desktop trial."""
from collections import Counter

from everyday_80 import REPORT, parse_report


RETESTS = REPORT.with_name("everyday-10009.md")
HEADER = "| ID | Programm | Version | Installation | Start | Befund |"
FRESH_HEADER = "| Linux-ID | Programm | Paketversion | Installation | Beleg |"
MARKS = ("ja", "nein", "?")


def parse_retests(text, original):
    plan, first = parse_report(original)
    if plan.keys() != first.keys():
        raise ValueError("incomplete first trial")
    install = {code for code, row in first.items() if row[1] in ("nein", "?")}
    start = {code for code, row in first.items() if row[2] == "nein"}
    expected = install | start
    results = {}
    lines = text.splitlines()
    if lines.count(HEADER) != 1:
        raise ValueError("expected one retest table")
    for line in lines[lines.index(HEADER) + 1:]:
        if not line.startswith("|"):
            break
        if line.startswith("| ---"):
            continue
        code, name, version, setup, launch, note = (
            field.strip() for field in line.strip("|").split("|"))
        if (code not in expected or code in results or name != plan[code]
                or not version or not note):
            raise ValueError(f"invalid retest: {line}")
        for mark, group in ((setup, install), (launch, start)):
            if mark not in (MARKS if code in group else ("–",)):
                raise ValueError(f"invalid retest stage: {line}")
        results[code] = setup, launch
    if results.keys() != expected:
        raise ValueError(f"missing retests: {sorted(expected - results.keys())}")
    return results


def counts(results):
    for index, stage in enumerate(("install", "start")):
        column = Counter(row[index] for row in results.values())
        yield stage, tuple(column[mark] for mark in MARKS)


def fresh_counts(text, original):
    """Count optional clean Linux installs independently of the upgraded disk."""
    lines = text.splitlines()
    if not any(line.startswith("| Linux-ID") for line in lines):
        return None
    if lines.count(FRESH_HEADER) != 1:
        raise ValueError("expected one fresh Linux installation table")
    plan, _ = parse_report(original)
    remaining = {code for code in plan if code.startswith("L")}
    column = Counter()
    for line in lines[lines.index(FRESH_HEADER) + 1:]:
        if not line.startswith("|"):
            break
        if line.startswith("| ---"):
            continue
        code, name, version, setup, note = (
            field.strip() for field in line.strip("|").split("|"))
        if (code not in remaining or name != plan[code] or not version
                or setup not in MARKS or not note):
            raise ValueError(f"invalid fresh Linux installation: {line}")
        remaining.remove(code)
        column[setup] += 1
    if remaining:
        raise ValueError(f"missing fresh Linux installations: {sorted(remaining)}")
    return tuple(column[mark] for mark in MARKS)


if __name__ == "__main__":
    text = RETESTS.read_text(encoding="utf-8")
    original = REPORT.read_text(encoding="utf-8")
    results = parse_retests(text, original)
    fresh = fresh_counts(text, original)
    print("distinct programs", len(results))
    print("stage total yes/no/unknown")
    for stage, values in counts(results):
        print(stage, sum(values), *values)
    if fresh is not None:
        print("fresh-linux-install", sum(fresh), *fresh)
