"""Check a Mouse Test serial log for #2684 on a 1024×768 desktop.

Place the pointer at (458, 420) before opening Mouse Test. Leave it there.
Click left, click right, then scroll one notch up and one down. Drag the
title bar 40 pixels right and 18 down. Return to (458, 420), click left
and repeat both notches. Close the window with Alt+F4. Repeat with a fresh
window for each theme and scale. Use dark 100/150/200%, then light 200/150/100%.
Run python3 tests/compat/mouse_wheel.py <verify.log>.
"""
import re
import sys
from pathlib import Path

CASES = ("dark 100", "dark 150", "dark 200", "light 200", "light 150", "light 100")
CLICK = ("DOWN btn=0x1", "UP btn=0x0")
WHEEL = ("WHEEL up dz=1", "WHEEL down dz=-1")
STEPS = CLICK + ("DOWN btn=0x2", "UP btn=0x0") + WHEEL + CLICK + WHEEL
PAIR = r"\((-?\d+),(-?\d+)\)"
FIELDS = re.compile(rf"(.+?) canvas={PAIR} desktop={PAIR} M0 local={PAIR}(.*)")


def verify(log):
    events = re.findall(r"\[mousetest\] +((?:DOWN|UP|WHEEL)\b[^\r\n]*)", log)
    expected = len(CASES) * len(STEPS)
    if len(events) != expected:
        raise ValueError(f"{len(events)} events, expected {expected}")
    for case, offset in zip(CASES, range(0, expected, len(STEPS))):
        points = []
        up = down = 0
        for index, step in enumerate(STEPS):
            event = events[offset + index]
            match = FIELDS.fullmatch(event)
            if not match or match[1] != step:
                raise ValueError(f"{case} expected {step}, got {event}")
            x, y, dx, dy, mx, my = map(int, match.groups()[1:7])
            if min(x, y) < 0 or max(abs(dx-458), abs(dy-420), abs(mx-458), abs(my-420)) > 1:
                raise ValueError(f"{case} wrong position in {event}")
            points.append((x, y))
            if step in WHEEL:
                up += step == WHEEL[0]
                down += step == WHEEL[1]
                if match[8].strip() != f"up={up} down={down}":
                    raise ValueError(f"{case} wrong counts in {event}")
        if len(set(points[:6])) != 1 or len(set(points[6:])) != 1 or points[0] == points[-1]:
            raise ValueError(f"{case} unexpected canvas points {points}")
        print(case, points[0], "->", points[-1], up, down)


if __name__ == "__main__":
    verify(Path(sys.argv[1]).read_text(errors="replace"))
