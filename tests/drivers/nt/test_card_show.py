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
# One that fails, and one that ends at once, get their next turn as well. All are counted.
guest, said = run(["20:bad 9", "20:good 1", "20:window"], 100)
assert guest.typed[:6] == ["bad 9", "good 1", "window"] * 2, guest.typed
assert said[-3:-1] == [f"SHOW {n} in all: 0 times right, {guest.typed.count(line)} times FAIL" for n, line in ((1, "bad 9"), (2, "good 1"))], said
assert said[-1] == f"SHOW 3 in all: {guest.typed.count('window')} times right, 0 times wrong", said
# If nothing works any more it is over.
guest, said = run(["20:bad 9", "20:good 1"], 9000)
assert len(guest.typed) == 6, guest.typed
# Ctrl+C ends what does not know Escape.
guest, said = run(["20:window"], 30, deaf=["esc"])
assert guest.keys[:2] == ["esc", "ctrl-c"] and "FAIL" not in said[0], said
# After one that never ends nothing else is typed into it.
guest, said = run(["20:window", "20:other"], 200, deaf=["esc", "ctrl-c"])
assert guest.typed == ["window", "other", "window"] and "2 times FAIL" in said[-2] and guest.opened, said
# The end comes while it measures and hears no key: it ends by itself, and then the terminal is free.
guest, said = run(["40:good 30"], 5, deaf=["esc", "ctrl-c"])
assert "FAIL" not in said[0] and guest.clock.now < 45 and not hasattr(guest, "opened"), said
# A program may have a key of its own, and what it tells of its speed is kept.
guest, said = run(["20,ctrl-q:window"], 25, deaf=["esc", "ctrl-c"])
assert guest.keys[0] == "ctrl-q" and "FAIL" not in said[-1], said
assert len(card.RATE.findall(b"a\n300 frames in 5.0 seconds = 60.000 FPS\nPROOF x: 9.1 pictures per second\nb\n")) == 2
# A lost letter: the line is typed again.
guest, said = run(["20:window"], 25, lost=2)
assert guest.typed == ["window"] * 3 and "FAIL" not in said[0], said
# What counts is the driver that the program has loaded, and the name only after that.
args = types.SimpleNamespace(vulkan_driver=Path("Vendor.dll"), expect="10de:2b85", rehearse=False)
line = "wxe run a.exe"
loaded = b"wxe loader: loaded '/System/Drivers/nt/x/vendor.dll' base=0x1\n"
assert card.drawn_by_card(loaded, loaded, line, args, set()) == ""
assert card.drawn_by_card(b"wxe loader: loaded '/x/wxe-vulkan.dll'", loaded, line, args, set())
failed = loaded + b'PROOF Vulkan scene: 9 of 9 points wrong\nPROOF Vulkan FAIL\r\n'
assert card.drawn_by_card(failed, failed, line, args, set()) and not card.OWN_FAILURE.search(b"PROOF Vulkan FAILSAFE\nPROOF x: PASS\n")
right, wrong = (loaded + b'PROOF Vulkan card "A" %s Vulkan 1.4\n' % n for n in (b"10de:2b85", b"10005:0000"))
assert card.drawn_by_card(right, right, line, args, set()) == "" and "FAIL" in card.drawn_by_card(wrong, wrong, line, args, set())
# OpenGL has only the name, as the service tells it. It counts after another program with the numbers.
opengl, known = loaded + b'PROOF OpenGL card "Virtio-GPU Venus (A)" 4.6\n', set()
assert "FAIL" in card.drawn_by_card(opengl, opengl, line, args, known)
assert card.drawn_by_card(right, right, line, args, known) == card.drawn_by_card(opengl, opengl, line, args, known) == ""
service = b"Graphics service: starts with the Windows driver"
# Metal names its device, and the processor is none.
mac = lambda said: card.drawn_by_card(said, service, "mxe run x", args, set())
assert mac(b"MXE Metal: Venus device Virtio-GPU Venus (NVIDIA GeForce RTX 5090)") == ""
assert mac(b"") and mac(b"MXE Metal: Venus device Virtio-GPU Venus (llvmpipe)")
assert mac(b"MXE Metal: Venus device NVIDIA\nMXE Metal: local device llvmpipe")
# With the trace of the service the driver of the card has to get the work of this very worker.
metal = b"graphics open: worker=7\ngraphics open: worker=8\nMXE Metal: Venus device Virtio-GPU Venus (NVIDIA A)\n"
traced = lambda said: card.drawn_by_card(said, service + said, "mxe run x", args, set())
assert traced(metal + b"graphics submit: worker=8 module=C:\\x\\vendor.dll\n") == ""
assert traced(metal) and traced(metal + b"graphics submit: worker=7 module=C:\\x\\vendor.dll\n")
assert traced(metal + b"graphics submit: worker=8 module=C:\\x\\real.dll\n")
# An OpenGL window must use Zink through Venus, prove every picture and name its own driver.
gl = lambda said: card.drawn_by_card(said, service + said, "mxe run /Users/Shared/openglshow-arm64", args, set())
wheel = (b'graphics open: worker=7\ngraphics open: worker=8\n'
         b'MXE_GL name="zink Vulkan 1.4(Virtio-GPU Venus (NVIDIA GeForce RTX 5090))"\n'
         b'graphics submit: worker=8 module=C:\\x\\vendor.dll\n'
         b'MXE_GL 88.5 pictures per second, longest picture 25.40 ms\nMXE_GL pictures=708 failures=0\n')
assert gl(wheel) == ""
for old, new in ((b"NVIDIA", b"AMD"), (b"NVIDIA", b"NVIDIA llvmpipe"), (b"zink", b"x"),
                 (b"Venus", b"x"), (b"submit: worker=8", b"submit: worker=7"), (b"vendor.dll", b"notvendor.dll"),
                 (b"failures=0", b"failures=01"), (b"pictures=708", b"pictures=1"), (b"88.5", b"0.0")):
    assert gl(wheel.replace(old, new)), old
assert not gl(wheel.replace(b'5090))"', b'5090))[1108703] lxe exit: tid=7')), "a line of the kernel in between"
assert gl(metal) and gl(wheel + b'MXE_GL name="llvmpipe"\n')
# The kernel writes its own line into the name, and the quote comes on the next one.
cut = wheel.replace(b'))"\n', b'))[1108703] lxe exit: tid=202693 parent=0 code=0\n"\n')
assert cut != wheel and not gl(cut) and gl(cut.replace(b"NVIDIA GeForce RTX 5090", b"llvmpipe (LLVM 19)"))
# One picture of the desktop that the processor drew is one too many.
assert len(card.GAVE_UP.findall(b"a\ncompositor: GPU fallback late 190 ms\r\ncompositor: GPU draw failed\nb\n")) == 2
linux = lambda said, log=service: card.drawn_by_card(said, log, "lxe gui x", args, set())
assert linux(b"Selected GPU 0: Virtio-GPU Venus (A), type: DiscreteGpu\n") == linux(b"GL_RENDERER   = zink (Virtio-GPU Venus (A))\n") == ""
assert linux(b"") and linux(b"GL_RENDERER   = llvmpipe (LLVM 15)\n") and linux(b"GL_RENDERER   = zink (Virtio-GPU Venus (llvmpipe (LLVM 19)))\n")
assert linux(b"GL_RENDERER   = zink (Virtio-GPU Venus (A))\n", b"")
# An app of anyOS runs in the session, not below the terminal. Others that end do not count.
class App(Guest):
    def enter(self, line):
        with self.log.open("ab") as log:
            log.write(b"spawn: '/Applications/Game.app/Game' -> T77 (flat)\n")
        super().enter("good 30")
        self.typed[-1] = line

    def exit(self, code):
        with self.log.open("ab") as log:
            log.write(b"lxe exit: tid=78 parent=0 code=1 waiter=0\nlxe exit: tid=77 parent=13 code=%d waiter=0\n" % code)


plain, Guest = Guest, App
guest, said = run(["40:/Applications/Game.app/Game --measure=20"], 60)
assert said[-1] == f"SHOW 1 in all: {len(guest.typed)} times right, 0 times wrong" and not hasattr(guest, "opened"), said


# One that hangs is ended by force, with its own number, and the others go on getting their turns.
class Hung(plain):
    def enter(self, line):
        path = line.split()[0]
        path = path if path[0] == "/" else "/System/bin/" + path
        self.number = 77 if "Game" in path else 9
        if path != "/System/bin/kill":
            with self.log.open("ab") as log:
                if self.number == 9:
                    log.write(b"wxe spawn: '%s' -> T5 (pe)\n" % path.encode())
                log.write(b"spawn: '%s' -> T%d (flat)\n" % (path.encode(), self.number))
        super().enter("good 5" if path.endswith("good") else "hangs")
        self.typed[-1] = line
        if line == f"kill {getattr(self, 'hangs', 0)}":
            self.exit(1)
        self.hangs = self.number

    def exit(self, code):
        with self.log.open("ab") as log:
            log.write(b"lxe exit: tid=%d parent=5 code=%d waiter=0\n" % (self.hangs, code))


Guest = Hung
for hangs, number in (("/Applications/Game.app/Game", 77), ("wxe run x.exe", 9)):
    guest, said = run(["20:" + hangs, "20:good"], 200, deaf=("esc", "ctrl-c"))
    assert guest.typed[:4] == [hangs, f"kill {number}", "good", hangs], guest.typed
    assert "SHOW 1 was ended by force" in said and " 0 times right" in said[-2], said
    assert " 0 times wrong" in said[-1] and not said[-1].startswith("SHOW 2 in all: 0"), said


# One that never ends, and no terminal comes after it: the show is over, but the run goes on.
class Stuck(plain):
    def open_terminal(self):
        raise TimeoutError("no window")


Guest = Stuck
guest, said = run(["20:window"], 90, deaf=("esc", "ctrl-c"))
assert any("no terminal afterwards, FAIL" in line for line in said) and "1 times FAIL" in said[-1], said

# Clips that the card decodes: only the exact numbers count, and one picture may take less than three seconds.
CLIP = "wxe run /system/bin/graphics-video.exe /video %s 10de:2b85 C:/anyos-card/card.json"
AVCP = b"PROOF avcp matched=350208 decoded=19\r\nPROOF avcp PASS\r\n"
assert not card.video_failure(CLIP % "avcp", AVCP) and not card.video_failure("wxe run /system/bin/other.exe", b"")
for wrong in (b"", AVCP.replace(b"=19", b"=18"), AVCP.replace(b"=350208", b"=3502080"), AVCP.replace(b"PASS", b"FAIL"),
              AVCP.replace(b"avcp", b"avc"), AVCP + AVCP, b"PROOF avcp error=no device decoded=0\r\n"):
    assert card.video_failure(CLIP % "avcp", wrong), wrong
assert card.video_failure(CLIP % "other", b"PROOF other PASS")


class Clip(plain):
    result = AVCP

    def enter(self, line):
        super().enter("good 1")
        self.typed[-1] = line
        with self.log.open("ab") as log:
            log.write(self.result)


Guest = Clip
guest, said = run(["20:" + CLIP % "avcp"], 30)
assert said[-1] == f"SHOW 1 in all: {len(guest.typed)} times right, 0 times wrong", said
Clip.result = AVCP.replace(b"=19", b"=0")
guest, said = run(["20:" + CLIP % "avcp"], 30)
assert " 0 times right" in said[-1] and any("expected matched=350208 decoded=19" in line for line in said), said
guest, said = run(["20:wxe run /system/bin/other.exe"], 30)
assert " 0 times right" in said[-1], said

# The counters of the compositor at the end of a run
sys.path.insert(0, str(Path(__file__).parents[2] / "graphics"))
for log, rehearse, want in ((b"DESKTOP_COMPOSE gpu=1 cpu=0\r\nx\r\nDESKTOP_COMPOSE gpu=90 cpu=0\r\n", False, "PASS: 90 "),
                            (b"DESKTOP_COMPOSE gpu=90 cpu=0\nDESKTOP_COMPOSE gpu=91 cpu=1\n", False, "FAIL"),
                            (b"DESKTOP_COMPOSE gpu=0 cpu=0\n", True, "FAIL"), (b"", False, "FAIL"), (b"", True, "does not count")):
    assert want in card.composed(log, rehearse), (log, card.composed(log, rehearse))

# What the memory went to: each process once, whatever the number of its threads
FREE = "Mem:      8352632 KiB  1232528 KiB  7120104 KiB\r\nHeap:       47800 KiB    29273 KiB    18526 KiB\r\n"
PS = """TID    PPID   USER       PRI    STATE    PAGES    IO-R       IO-W       NAME
3      0      root       5      Blocked  0        0B         0B         idle
81     0      root       5      Blocked  5000     1.5M       12.0K      compositor\r
82     81     root       5      Ready    5000     1.5M       12.0K      compositor\r
90     7      user       5      Running  100      0B         3.0K      Forger beta
"""
assert card.kinds(FREE, PS) == ("MEMORY kinds in KiB: kernel heap 47800, programs 20400 (compositor 20000, Forger beta 400), "
                                "files, drivers and others 1164328"), card.kinds(FREE, PS)
print("card show: PASS")
