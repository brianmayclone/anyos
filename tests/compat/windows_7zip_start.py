# SPDX-License-Identifier: MIT
"""Correlate a 7-Zip launch with its first compositor frame on the serial pipe."""
import re

from serial_log import elapsed_ns
from windows_7zip_close import MANAGER
from windows_apps import FAULT


def launch_markers(log, begin, end):
    """Use absolute byte offsets enclosing one command through launcher exit."""
    if not 0 <= begin < end <= len(log) or (begin and log[begin-1:begin] != b"\n"):
        raise ValueError("invalid command bounds")
    if re.compile(FAULT + rb"|\[FATAL\]").search(log, begin, end):
        raise ValueError("guest fault during launch")

    def one(pattern):
        hits = list(re.compile(rb"^(?:\[\d+\] )?" + pattern + rb"\r?\n", re.M).finditer(log, begin, end))
        if len(hits) != 1:
            raise ValueError("missing or ambiguous launch record")
        return hits[0]

    launcher = one(rb"spawn: '/System/bin/wxe' -> T(\d+) \(flat,[^\r\n]*\)")
    pe = one(rb"wxe spawn: '" + re.escape(MANAGER.encode()) + rb"' -> T(\d+) \(pe32\+,[^\r\n]*\)")
    ui = one(rb"spawn: '/System/bin/wxeui' -> T(\d+) \(flat,[^\r\n]*\)")
    # Match the TID before validating the payload. A later valid frame or
    # status must never conceal an earlier conflicting record.
    frame = one(rb"compositor: first_present tid=" + ui[1] + rb"\b([^\r\n]*)")
    if not re.fullmatch(rb" win=\d+ size=632x449", frame[1]):
        raise ValueError("unexpected first window")
    status = one(rb"wxe run: process " + pe[1] + rb"\b([^\r\n]*)")
    if status[1] != b" exited with 0":
        raise ValueError("unexpected process status")
    if len({launcher[1], pe[1], ui[1]}) != 3 or not (
            launcher.end() < pe.end() < ui.end() < frame.end() < status.end()):
        raise ValueError("invalid process chain")
    for child, parent in ((ui, pe), (pe, launcher), (launcher, None)):
        exit_line = one(rb"lxe exit: tid=" + child[1] + rb"\b([^\r\n]*)")
        result = re.fullmatch(rb" parent=(\d+) code=0 waiter=\d+ children_killed=0", exit_line[1])
        # finish_windows identifies the shell child. Its completed line
        # must be the launcher's own exit, not an unrelated process.
        if parent is None and exit_line.end() != end:
            raise ValueError("unexpected shell child exit")
        earliest = frame.end() if parent else status.end()
        if not result or exit_line.start() < earliest or (parent and result[1] != parent[1]):
            raise ValueError("unrelated child, failed or premature exit")
    return launcher.end(), frame.end()


def launch_ns(log, timings, begin, end):
    return elapsed_ns(log, timings, *launch_markers(log, begin, end))
