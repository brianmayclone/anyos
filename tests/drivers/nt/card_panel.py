# SPDX-License-Identifier: MIT
"""Compare model snapshots before the stop command can turn the display off."""
import re
import time

import card_stop
from output_pattern import picture

STARTED = b"NT display: started, "
HANDOVER = rb"NT display: test picture [^\r\n]*"
MODE = re.compile(rb"NT display: test picture ([1-9][0-9]{0,3})x([1-9][0-9]{0,3}) handed over, moved by (0|64)")


def handed_over(text, turn):
    # The serial stream may end in the middle of the displacement field.
    return len(re.findall(HANDOVER + rb"(?=\r?\n)", text)) >= turn


def mode(line, turn):
    match = MODE.fullmatch(line)
    if not match or turn not in (1, 2) or int(match[3]) != (turn - 1) * 64:
        raise ValueError(f"unexpected picture handover for start {turn}")
    return tuple(map(int, match.groups()))


def live_order(order, panel):
    base = order.removesuffix("\n")
    if panel:
        base = base.removesuffix(" first")
    base = base.removesuffix(" none").removesuffix(" trace")
    return base + (" live second\n" if panel else " live\n")


def arm_restart(work):
    """Snapshot the surface writes after the first stop and before the next start."""
    (work / "panel-restart.request").touch(exist_ok=False)
    deadline = time.monotonic() + 8
    while not (work / "panel-restart.ready").exists():
        if time.monotonic() >= deadline:
            return False
        time.sleep(.05)
    return True


def request(work, turn, before_capture):
    from PIL import Image
    base = work / f"panel-{turn}"
    result = base.with_suffix(".result")
    if result.exists() or base.with_suffix(".png").exists():
        raise ValueError("stale capture")
    base.with_suffix(".request").touch(exist_ok=False)
    deadline = time.monotonic() + 8
    while not result.exists():
        if time.monotonic() >= deadline:
            raise ValueError("model did not acknowledge")
        time.sleep(.05)
    detail = result.read_text()
    if not detail.startswith("pipe "):
        raise ValueError(detail)
    modes = re.findall(HANDOVER, before_capture)
    if len(modes) != turn:
        raise ValueError(f"expected handover {turn}")
    width, height, moved = mode(modes[-1], turn)
    expected = picture(width, height, x_offset=moved)
    expected.save(work / f"expected-{turn}.png")
    with Image.open(base.with_suffix(".png")) as actual:
        if expected.size != actual.size:
            raise ValueError("different dimensions")
        if expected.tobytes() != actual.convert("RGB").tobytes():
            raise ValueError("different pixels")
    return f"panel {turn}: {detail}, {width}x{height} RGB matches, moved by {moved}"


def check_stops(text, drawn):
    # A trailing partial status can still grow from 0x0 to 0x01.
    clean = card_stop.STOPPED + b"0x0"
    if len(re.findall(re.escape(clean) + rb"(?=\r?\n)", text)) != 2:
        return False
    events = re.findall(b"|".join((re.escape(STARTED), re.escape(drawn), HANDOVER,
                                   re.escape(card_stop.STOPPED))), text)
    modes = re.findall(HANDOVER, text)
    if len(modes) != 2 or card_stop.CUT_OFF in text:
        return False
    try:
        for turn, line in enumerate(modes, 1):
            mode(line, turn)
    except ValueError:
        return False
    return events == [event for line in modes for event in (STARTED, drawn, line, card_stop.STOPPED)]
