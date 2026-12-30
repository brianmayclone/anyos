"""Measure one approved x64 Store installation in a single-boot serial log."""

import argparse
import re
from pathlib import Path
from uuid import UUID


def measure(log, child, product):
    def one(pattern):
        matches = list(re.finditer(r"^\[(\d+)\] " + pattern, log, re.MULTILINE))
        if len(matches) != 1:
            raise ValueError(f"expected one event matching {pattern}, found {len(matches)}")
        return tuple(map(int, matches[0].groups()))

    def exited(tid):
        return one(rf"lxe exit: tid={tid} parent=(\d+) code=0 ")

    def engine(tid):
        return one(r"wxe spawn: '[^']*/Windows/System32/msiexec\.exe'"
                   rf" -> T{tid} \(pe32\+,")[0]

    child_end, parent = exited(child)
    parent_end, wrapper = exited(parent)
    wrapper_end, _ = exited(wrapper)
    wrapper_start = one(rf"spawn: '/System/bin/wxe' -> T{wrapper} ")[0]
    parent_start, child_start = engine(parent), engine(child)
    owner = one(r"\[exfat-commit\] path=.+/MSI-" + str(product).upper()
                + r"/wxe-ownership\.bin size=[1-9]\d* entry_dirty=true durable=true")[0]

    # Exclude download files inside stage directories and later MSI operations.
    stages = re.findall(
        r"^\[(\d+)\] \[exfat-commit\] path=.+/\.msstore/stage-[0-9a-f]{16} "
        r"size=[1-9]\d* entry_dirty=true durable=true", log, re.MULTILINE)
    wrappers = re.findall(r"^\[(\d+)\] spawn: '/System/bin/wxe' -> T\d+ ", log, re.MULTILINE)
    stop = min((int(t) for t in wrappers if int(t) > wrapper_end), default=float("inf"))
    candidates = [int(t) for t in stages if wrapper_start <= int(t) < stop]
    if len(candidates) != 1:
        raise ValueError("missing or ambiguous receipt stage")
    stage = candidates[0]
    events = [wrapper_start, parent_start, child_start, owner, child_end,
              parent_end, wrapper_end, stage]
    if events != sorted(events):
        raise ValueError("unexpected event order")
    return (child_start - parent_start, child_end - child_start,
            wrapper_end - child_end, stage - wrapper_end)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("child", type=int, help="approved msiexec child TID")
    parser.add_argument("product", type=UUID, help="MSI ProductCode")
    args = parser.parse_args()
    try:
        intervals = measure(args.log.read_text(errors="replace"), args.child, args.product)
    except ValueError as error:
        parser.error(str(error))
    print("ms: before_child child through_wxe_exit to_first_stage_commit")
    print(*intervals)
