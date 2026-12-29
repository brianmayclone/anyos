"""Optional host timing of an exact wizard region on the default desktop."""
import hashlib
from pathlib import Path
import time

from run import check


def add_reference(cli):
    cli.add_argument("--reference", type=Path, help="previously inspected 1024x768 wizard screenshot")


def launch(guest, command, reference):
    if reference is None:
        guest.enter(command)
        return

    from PIL import Image

    def region(path):
        with Image.open(path) as frame:
            check(frame.size == (1024, 768), "expected a 1024x768 desktop")
            return frame.crop((272, 160, 752, 608)).convert("RGB").tobytes()

    expected = region(reference)
    print("Reference region SHA-256", hashlib.sha256(expected).hexdigest())
    folder = guest.log.parent
    sample = folder / "sample.png"
    previous = folder / "before.png"

    def capture():
        sample.unlink(missing_ok=True)
        begin = time.monotonic_ns()
        guest.send(f'screendump "{sample}" -f png')
        end = time.monotonic_ns()
        return begin, end, region(sample) == expected

    guest.text(command)
    _, _, match = capture()
    check(not match, "reference already matched before launch")
    sample.replace(previous)
    start = time.monotonic_ns()
    guest.key("ret")
    lower = 0
    while time.monotonic_ns() - start < 30_000_000_000:
        begin, end, match = capture()
        if match:
            sample.replace(folder / "match.png")
            print("Host ms from Return, last nonmatch capture start and first match capture end",
                  lower // 1_000_000, (end - start + 999_999) // 1_000_000)
            return
        sample.replace(previous)
        lower = begin - start
        time.sleep(.15)
    raise TimeoutError("wizard region did not match within 30 seconds")
