# SPDX-License-Identifier: MIT
"""Summarize serial msiexec runs in a completed WXE log, without a guest."""
import argparse
import json
from pathlib import Path
import re


START = re.compile(rb"wxe spawn: '([^'\r\n]*/msiexec\.exe)'", re.I)
ENGINE = re.compile(rb" -> T(\d+) \((pe32\+?)[,)]", re.I)
END = re.compile(rb"lxe exit: tid=(\d+) parent=\d+ code=(-?\d+) ")
LAUNCHER = re.compile(rb"wxe run: process (\d+) exited with (-?\d+)\b")
ACTION = re.compile(rb"\[wxe-msi\] action ([!-~]{1,128}) failed: (\d+)\r?$", re.M)


def reports(data):
    # Action notes have no TID. Only accept sequential invocations with
    # both end records. Neither a child exit nor an action ends the run.
    starts = list(START.finditer(data))
    if not starts:
        raise ValueError("no msiexec start")
    records = {}
    for pattern in (END, LAUNCHER):
        for event in pattern.finditer(data):
            records.setdefault((pattern, event[1]), []).append(event)
    result = []
    for index, start in enumerate(starts):
        stop = starts[index + 1].start() if index + 1 < len(starts) else len(data)
        engine = ENGINE.match(data, start.end())
        path = start[1].lower().rsplit(b"/", 3)
        if not engine or len(path) != 4 or path[1] != b"windows" or path[2] not in (b"system32", b"syswow64"):
            raise ValueError("unknown msiexec location or ABI")
        tid = engine[1]
        folder, abi = path[2].decode(), engine[2].lower().decode()
        if abi != {"system32": "pe32+", "syswow64": "pe32"}[folder]:
            raise ValueError("unexpected msiexec ABI")
        ends = []
        for pattern in (END, LAUNCHER):
            matches = records.get((pattern, tid), [])
            if len(matches) != 1 or not engine.end() <= matches[0].start() < stop:
                raise ValueError(f"T{int(tid)} missing, duplicate or overlapping end")
            ends.append(matches[0])
        if ends[0][2] != ends[1][2]:
            raise ValueError(f"T{int(tid)} inconsistent exit status")
        window = data[engine.end():min(end.start() for end in ends)]
        failures = ACTION.findall(window)
        if len(failures) != window.count(b"[wxe-msi] action "):
            raise ValueError("incomplete action note")
        result.append(dict(tid=int(tid), folder=folder, abi=abi, exit=int(ends[0][2]),
                           first_failed_action=failures[0][0].decode() if failures else None,
                           first_action_status=int(failures[0][1]) if failures else None,
                           cost_finalize_failures=[int(code) for name, code in failures
                                                   if name == b"CostFinalize"]))
    return result


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("log", type=Path)
    print(json.dumps(reports(cli.parse_args().log.read_bytes()), indent=2))
