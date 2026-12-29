# SPDX-License-Identifier: MIT
"""Attribute post-playback gain reads on the single-codec duplex fixture."""
import re


def idle_reader(log: bytes, count: int, tail: list[int]) -> int:
    # Without a reset or wrap, each CORB slot identifies one command.
    if not 2 <= len(tail) <= count < 256 or any(v != 0x004b2000 for v in tail):
        raise ValueError("need distinct idle slots containing only input gain reads")
    starts = list(re.finditer(rb"spawn: '/System/audiomon' -> T(\d+)\b", log))
    if len(starts) != 1:
        raise ValueError("expected one audiomon launch")
    start, = starts
    tid = int(start[1])
    first = count - len(tail) + 1
    reads = []
    for match in re.finditer(rb"HDA gain read T(\d+) slot=(\d+)\b", log):
        caller, slot = map(int, match.groups())
        if slot >= first:
            if match.start() < start.end():
                raise ValueError("idle command before audiomon launch")
            reads.append((caller, slot))
    if reads != [(tid, slot) for slot in range(first, count + 1)]:
        raise ValueError(f"unmatched idle gain reads {reads}")
    return tid


def check_menu(guest, mouse):
    """Observe two closed intervals around an explicit tray click."""
    import time

    def reads():
        return guest.log.read_bytes().count(b"HDA gain read T")

    def quiet():
        before = reads()
        time.sleep(4)
        if reads() != before:
            raise ValueError("input gain polled with sound menu closed")
        print("PASS closed menu, four seconds without gain reads")
        return before

    before = quiet()
    mouse((946, 12), "left-down", "left-up")
    time.sleep(1.5)
    guest.screenshot("gain-open")
    if reads() < before + 2:
        raise ValueError("no periodic reads in open sound menu")
    mouse((946, 12), "left-down", "left-up")
    time.sleep(1)
    guest.screenshot("gain-closed")
    quiet()
