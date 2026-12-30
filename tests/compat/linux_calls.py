#!/usr/bin/env python3
"""Check the x86-64 LXE inventory against Linux UAPI numbers and Rust dispatch arms."""
import argparse
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LINUX = ROOT / "kernel/src/syscall/linux"
DOC = ROOT / "docs/lxe/linux-calls.md"
HEADERS = (Path("/usr/include/x86_64-linux-gnu/asm/unistd_64.h"), Path("/usr/include/asm/unistd_64.h"))


def block(text, start, end):
    _, found, rest = text.partition(start)
    body, closed, _ = rest.partition(end)
    if not found or not closed:
        raise ValueError(f"expected a block between {start!r} and {end!r}")
    return body


def dispatch(source, queues, calls):
    numbers = {name: int(n) for name, n in re.findall(
        r"^const LINUX_SYS_(\w+): u64 = (\d+);", source, re.M)}
    arms = block(source, "let result = match nr {", "_ => linux_unsupported_syscall(")
    entries, refused = set(), set()
    for arm, result in re.findall(r"^        (\S[^\n]*?) =>(.*)$", arms, re.M):
        pattern = arm.split(" if ", 1)[0]
        if pattern.startswith("0x4159_"):  # Private LXE extensions.
            continue
        span = re.fullmatch(r"nr @ (\d+)\.\.=(\d+)", pattern)
        if span and result.strip().startswith("mqueue::syscall("):
            # The outer range also includes numbers refused by the second match.
            first, last = map(int, span.groups())
            group = set(range(first, last + 1))
            cases = block(queues, "fn syscall(", "_ => Err(ENOSYS)")
            supported = {int(n) for case in re.findall(r"^\s*([\d |]+) =>", cases, re.M)
                         for n in case.split("|")}
            entries.update(group)
            refused.update(group - supported)
            continue
        for part in pattern.split(" | "):
            name = part.removeprefix("LINUX_SYS_")
            if name not in numbers:
                raise ValueError(f"unrecognised dispatch arm: {arm}")
            number = numbers[name]
            if calls.get(number, "").upper() != name:
                raise ValueError(f"{part} = {number}, Linux names it {calls.get(number)}")
            entries.add(number)
            if result.strip() == "linux_err(ENOSYS),":
                refused.add(number)
    return entries, refused


def check(header, source, queues, doc):
    calls = {int(n): name for name, n in re.findall(r"^#define __NR_(\w+) (\d+)$", header, re.M)}
    entries, refused = dispatch(source, queues, calls)
    missing = calls.keys() - entries
    summary = f"{len(calls)} numbers, {len(entries)} entries, {len(missing)} missing entries"
    for title, numbers in [("No dispatch entry", missing), ("Always ENOSYS", refused)]:
        section = block(doc + "\n## ", "## " + title + "\n", "\n## ")
        found = [(int(n), name) for name, n in re.findall(r"`(\w+)` \((\d+)\)", section)]
        expected = {(n, calls[n]) for n in numbers}
        if len(found) != len(expected) or set(found) != expected:
            raise ValueError(f"{title}: missing {sorted(expected - set(found))}, "
                             f"extra {sorted(set(found) - expected)}, duplicates {len(found) - len(set(found))}")
    if summary not in doc:
        raise ValueError("update the count in " + DOC.name)
    print(summary)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--header", type=Path, help="Linux 7.0 x86-64 asm/unistd_64.h")
    args = parser.parse_args()
    header = args.header or next((p for p in HEADERS if p.exists()), None)
    hint = "Use --header PATH to select Linux 7.0 x86-64 asm/unistd_64.h for this inventory."
    if not header:
        parser.error(hint)
    try:
        check(header.read_text(), (LINUX / "mod.rs").read_text(),
              (LINUX / "mqueue.rs").read_text(), DOC.read_text())
    except (OSError, ValueError) as exc:
        parser.error(f"{exc}\n{hint}")
