"""Measure one AXE launch from serial receive times, independent of disk flushes."""
import re


def startup_ns(log: bytes, timings: list[tuple[int, int]], *, offset=0) -> int:
    """Return elapsed host nanoseconds between the complete spawn and ready markers."""
    def marker(pattern, until=len(log)):
        matches = list(re.compile(pattern).finditer(log, offset, until))
        if len(matches) != 1:
            raise ValueError(f"expected one {pattern!r} in the launch log")
        return matches[0]

    prepared = marker(rb"\bAXE_PREPARED\b")
    ready = marker(rb"AXE_WINDOW_READY[^\n]*\n")
    # Background AXE helpers can start after the first frame.
    start = marker(rb"spawn: '/System/bin/axe' -> T[0-9]+ ", ready.start())
    bound = marker(rb"AXE_BIND org\.anyos\.axe\.orbit ")
    closed = marker(rb"AXE_WINDOW_CLOSED[^\n]*\n")
    if (not start.end() <= prepared.start() < bound.start() < ready.start() < closed.start()
            or b"AXE_UNPACKED" in log[offset:ready.start()]
            or ready[0].rstrip(b"\r\n") != b"AXE_WINDOW_READY 420x629"
            or closed[0].rstrip(b"\r\n") != b"AXE_WINDOW_CLOSED 0"):
        raise ValueError("unexpected AXE lifecycle")

    end = last = 0
    begin = finish = None
    for position, stamp in timings:
        if position <= end or stamp < last:
            raise ValueError("invalid serial timing order")
        if end < start.end() <= position:
            begin = stamp
        if end < ready.end() <= position:
            finish = stamp
        end, last = position, stamp
    if end != len(log) or begin is None or finish is None or finish <= begin:
        raise ValueError("missing or indistinguishable serial timestamps")
    return finish - begin
