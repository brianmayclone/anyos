# SPDX-License-Identifier: MIT
"""Consent and live removal checks for the synthetic USB mono fixture."""
import re
import time

from synthetic_microphone import answer


def verify_result(data: bytes, allowed: bool) -> None:
    stop = b"MIC denied or stopped"
    result = re.search(rb"MIC bytes=(\d+) rising=(\d+) after=None\b", data)
    if (data.count(stop) != 1 or data.count(b"MIC bytes=") != 1
            or not result or data.index(stop) > result.start()):
        raise ValueError("missing or ambiguous stop and final read")
    size, edges = map(int, result.groups())
    if allowed:
        # The guest receives 48 kHz stereo S16 from a 1 kHz mono source.
        if not (19200 <= size < 1920000 and size % 4 == 0 and abs(edges * 192 - size) <= 384):
            raise ValueError(f"unexpected captured size or crossings {size}/{edges}")
    elif size or edges:
        raise ValueError("data after denial")


def capture(guest, mouse, fixture, allowed):
    previous = fixture.read_bytes().count(b"start packets")
    start = guest.log.stat().st_size
    guest.offset = start
    guest.enter("miccheck")
    guest.wait(b"MIC pending, broker operations denied", 10)

    def decide(*events):
        if fixture.read_bytes().count(b"start packets") != previous:
            raise ValueError("fixture started before consent")
        mouse(*events)

    answer(guest, decide, guest.log.parent, "allow" if allowed else "deny", allow=allowed)
    if not allowed:
        guest.wait(b"MIC bytes=.*?after=None", 10)
        verify_result(guest.log.read_bytes()[start:], False)
        if fixture.read_bytes().count(b"start packets") != previous:
            raise ValueError("fixture started despite denial")
        print("PASS denied, no fixture start or captured bytes")
        return
    time.sleep(2)
    if fixture.read_bytes().count(b"start packets") != previous + 1:
        raise ValueError("missing or repeated synthetic stream start")
    guest.screenshot("active")
    if b"MIC denied or stopped" in guest.log.read_bytes()[start:]:
        raise ValueError("capture stopped before test action")
    return start


def verify_stopped(trace: bytes) -> None:
    if not re.fullmatch(rb"alternate 1 packets 0\nstart packets 0\n"
                        rb"stop packets ([1-9][0-9]*)\nalternate 0 packets \1\n", trace):
        raise ValueError(f"unexpected USB capture sequence {trace!r}")


def stop_recording(guest, mouse, fixture, start):
    from PIL import Image

    mouse((946, 12), "left-down", "left-up", (500, 300))
    time.sleep(1)
    guest.screenshot("stop")
    image = Image.open(guest.log.parent / "verify-stop.png").convert("RGB")
    if image.getpixel((760, 169)) != (189, 48, 65):
        raise ValueError("stop recording button missing")
    mouse((760, 169))
    if b"stop packets" in fixture.read_bytes():
        raise ValueError("USB stream stopped before click")
    guest.offset = guest.log.stat().st_size
    mouse("left-down", "left-up", (500, 300))
    guest.wait(b"MIC denied or stopped", 5)
    guest.wait(b"MIC bytes=.*?after=None", 5)
    verify_result(guest.log.read_bytes()[start:], True)
    verify_stopped(fixture.read_bytes())
    print("PASS menu stopped USB capture and released the streaming interface")
