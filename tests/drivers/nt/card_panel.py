# SPDX-License-Identifier: MIT
"""Compare model snapshots before the stop command can turn the display off."""
import re
import time

import card_stop
from output_pattern import picture

ENGINE = b"NT display: engine started, "
READBACK = b"NT display: the output shows memory with "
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


def readbacks_ok(text):
    """A started 3D engine must supply a readback for its own monitor handover."""
    success = READBACK + b"0 wrong points, Ok(())"
    prefix, *starts = text.split(STARTED)
    if READBACK in prefix:
        return False
    for block in starts:
        active = block.partition(card_stop.STOPPED)[0]
        handover = re.search(HANDOVER, active)
        if READBACK not in block:
            if handover and ENGINE in active:
                return False
            continue
        if not handover or block.count(READBACK) != 1:
            return False
        before = active[:handover.start()]
        if success + b"\n" not in before and success + b"\r\n" not in before:
            return False
    return True


def monitor_result(text, restarts, panel):
    """Require one complete handover from each start before it stops."""
    if not readbacks_ok(text):
        return "MONITOR FAIL: incorrect or incomplete output readback"
    count = (restarts or 0) + 1
    starts = text.split(STARTED)
    if len(starts) != count + 1 or re.search(HANDOVER, starts[0]) or card_stop.CUT_OFF in text:
        return "MONITOR FAIL: unexpected start sequence"
    sizes = []
    for turn, block in enumerate(starts[1:], 1):
        active, _, stopped = block.partition(card_stop.STOPPED)
        lines = re.findall(HANDOVER, active)
        if (len(lines) != 1 or not handed_over(active, 1) or re.search(HANDOVER, stopped)):
            return f"MONITOR FAIL: expected one handover during start {turn}"
        try:
            width, height, _ = mode(lines[0], turn if panel else 1)
        except ValueError:
            return f"MONITOR FAIL: invalid handover for start {turn}"
        sizes.append(f"{width}x{height}")
    return f"MONITOR handed over {', '.join(sizes)}, somebody has to look at it"


def check_discovery(text, moved):
    """One gpusim start. No connected output means no picture of either kind."""
    if (text.count(STARTED) != 1 or text.count(card_stop.STOPPED) != 1
            or card_stop.CUT_OFF in text):
        return False
    active, _, status = text.partition(card_stop.STOPPED)
    if STARTED not in active or not status.startswith((b"0x0\n", b"0x0\r\n")):
        return False
    if moved is None:
        return not re.search(HANDOVER, text) and READBACK not in text
    if (text.count(READBACK) != 1 or not readbacks_ok(text)
            or len(re.findall(HANDOVER, text)) != 1 or not handed_over(active, 1)):
        return False
    match = re.search(HANDOVER, active)
    picture = MODE.fullmatch(match[0])
    return (picture is not None and int(picture[3]) == moved
            and active.index(STARTED) < text.index(READBACK) < match.start())


def check_no_mode(text, restarts):
    # Detection and EDID reads still happen. A VidPN mode step, even a
    # refused one, means the driver was asked to participate in mode setup.
    forbidden = (READBACK, b"NT display: mode, step ", b"NT display: test picture ",
                 b"NT display: no test picture,", card_stop.CUT_OFF)
    if any(marker in text for marker in forbidden):
        return False
    starts = text.split(STARTED)[1:]
    return len(starts) == restarts + 1 and all(
        block.count(card_stop.STOPPED) == 1 and
        re.search(re.escape(card_stop.STOPPED) + rb"0x0(?=\r?\n)", block)
        for block in starts)


def live_order(order, panel):
    base = order.removesuffix("\n")
    picture = ""
    for suffix in (" first", " none"):
        if base.endswith(suffix):
            base = base.removesuffix(suffix)
            picture = suffix
            break
    # Trace belongs only to the initial start. Only the two-image panel
    # rehearsal changes its picture request across the restart.
    return base.removesuffix(" trace") + " live" + (" second" if panel else picture) + "\n"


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
    if not readbacks_ok(text):
        return False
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
