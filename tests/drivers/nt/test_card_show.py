# SPDX-License-Identifier: MIT
"""card.py --show: programs take turns on the desktop, and one that fails is not shown again."""
import sys
import tempfile
import types
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import card

EXIT = b"lxe exit: tid=9 parent=5 code=%d \n"


class Guest:
    done = rb"lxe exit: tid=\d+ parent=5 code=0 "

    def __init__(self, folder, clock, deaf=(), lost=0):
        self.log, self.clock, self.deaf = folder / "log", clock, deaf
        self.log.write_bytes(b"")
        self.typed, self.keys, self.due, self.lost = [], [], None, lost

    def enter(self, line):
        self.typed.append(line)
        if self.lost:
            self.lost -= 1
            with self.log.open("ab") as log:
                log.write(b"sys_spawn: FAILED path='/System/bin/indow'\n")
            self.due = None
            return
        kind, _, seconds = line.partition(" ")
        self.due = (self.clock.now + int(seconds), int(kind == "bad")) if seconds else None

    def key(self, key):
        self.keys.append(key)
        if key not in self.deaf:
            self.exit(1)

    def open_terminal(self):
        self.opened = True

    def exit(self, code):
        with self.log.open("ab") as log:
            log.write(EXIT % code)

    def passed(self):
        if self.due and self.clock.now >= self.due[0]:
            code, self.due = self.due[1], None
            self.exit(code)


def run(lines, seconds, **options):
    clock = types.SimpleNamespace(now=0.0)
    with tempfile.TemporaryDirectory() as folder:
        guest = Guest(Path(folder), clock, **options)

        def sleep(amount):
            clock.now += amount
            guest.passed()

        card.time = types.SimpleNamespace(monotonic=lambda: clock.now, sleep=sleep)
        said = card.show(guest, lines, lambda: clock.now < seconds)
    return guest, said


# They take turns, also when one ends by itself in time.
guest, said = run(["20:window", "25:good 20"], 90)
assert guest.typed[:4] == ["window", "good 20", "window", "good 20"], guest.typed
assert not any("FAIL" in line for line in said) and set(guest.keys) == {"esc"}, said
# One that fails, and one that ends at once, come only once. The good one goes on.
guest, said = run(["20:bad 9", "20:good 1", "20:window"], 100)
assert guest.typed[:4] == ["bad 9", "good 1", "window", "window"], guest.typed
assert sum("FAIL" in line for line in said) == 2, said
# Ctrl+C ends what does not know Escape.
guest, said = run(["20:window"], 30, deaf=["esc"])
assert guest.keys[:2] == ["esc", "ctrl-c"] and "FAIL" not in said[0], said
# After one that never ends nothing else is typed into it.
guest, said = run(["20:window", "20:other"], 200, deaf=["esc", "ctrl-c"])
assert guest.typed == ["window"] and "FAIL" in said[-1] and guest.opened, said
# The end comes while it measures and hears no key: it ends by itself, and then the terminal is free.
guest, said = run(["40:good 30"], 5, deaf=["esc", "ctrl-c"])
assert "FAIL" not in said[0] and guest.clock.now < 45 and not hasattr(guest, "opened"), said
# A lost letter: the line is typed again.
guest, said = run(["20:window"], 25, lost=2)
assert guest.typed == ["window"] * 3 and "FAIL" not in said[0], said
# What counts is the driver that the program has loaded, and the name only after that.
args = types.SimpleNamespace(vulkan_driver=Path("Vendor.dll"), expect="10de:2b85", rehearse=False)
line = "wxe run a.exe"
loaded = b"wxe loader: loaded '/System/Drivers/nt/x/vendor.dll' base=0x1\n"
assert card.drawn_by_card(loaded, loaded, line, args, set()) == ""
assert card.drawn_by_card(b"wxe loader: loaded '/x/wxe-vulkan.dll'", loaded, line, args, set())
right, wrong = (loaded + b'PROOF Vulkan card "A" %s Vulkan 1.4\n' % n for n in (b"10de:2b85", b"10005:0000"))
assert card.drawn_by_card(right, right, line, args, set()) == "" and "FAIL" in card.drawn_by_card(wrong, wrong, line, args, set())
# OpenGL has only the name, as the service tells it. It counts after another program with the numbers.
opengl, known = loaded + b'PROOF OpenGL card "Virtio-GPU Venus (A)" 4.6\n', set()
assert "FAIL" in card.drawn_by_card(opengl, opengl, line, args, known)
assert card.drawn_by_card(right, right, line, args, known) == card.drawn_by_card(opengl, opengl, line, args, known) == ""
service = b"Graphics service: starts with the Windows driver"
assert card.drawn_by_card(b"", service, "lxe gui x", args, set()) == "" and card.drawn_by_card(b"", b"", "lxe gui x", args, set())
print("card show: PASS")
