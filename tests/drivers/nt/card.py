#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""First start of a maker's unmodified display driver on a real card in a VM.

    python3 tests/drivers/nt/card.py --driver FILE.sys --kernel KERNEL.elf --output DIR \\
        --card 0000:01:00.0 [--limit 90] [--machine q35] [--look | --trace] [--dry]

The card must already belong to vfio-pci. This script never binds or unbinds a
card, never loads or unloads a driver of the host and needs no rights of root.
The guest runs from an overlay that is deleted afterwards. The desktop of the
guest stays on QEMU's own card. The order for the driver is good for one start.

With --vulkan a program computes and draws through the Vulkan driver of the package,
see tests/graphics/vulkan_probe/build-windows.sh. It needs --disk, the UEFI image
of the same build as the kernel. If that works and --service is given, a native
program does the same through the graphics service, see docs/graphics-api.md.
Each --run is a further command for the terminal after that, like the programs of
tests/graphics/card_proof. It gets a picture of the screen at its PASS or FAIL.
With --forger the game Forger of the image plays at the end, as libgl and all native
programs would use the card: name of the device, frame rate and verify-forger.png. The
name has to be the one that a program of --run has found with the numbers of --expect.

With --linux-programs Debian's vulkaninfo, vkcube and glxgears do so in place of --vulkan,
see tests/compat/linux_graphics_card.py. --disk is then an image that has them, and in which
somebody has signed in and `wxe setup` has run, so that the time of the card is enough.

With --restarts N the driver stops its card after the first pictures, and starts and
draws again N times in the same system. With 0 it only stops. It is stopped at the end
too, so the host gets a card back that its driver has left. It needs --live-start, see
live_start. With that and programs that draw the driver stops its card after them.
With a kernel that has the feature display-endurance-test the card draws all the time
between start and stop, so --stay 1800 is half an hour of work.

The steps are read from the serial log. "Started" is not "shows a picture".
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "graphics"))
sys.path.insert(1, str(Path(__file__).resolve().parents[1]))
import card_stop
import card_panel
import card_model
import display
import forger_service
from display import DISK, inject_esp_kernel, linux_gui, overlay
import mxe_graphics_card
from linux_graphics_card import PROCESSOR, prove
from overlay_files import inject
import prepared_disk
from test_board import board
import vfct

DRAWN = b"NT display: the card draws, proven"
STARTED = card_panel.STARTED
LOADED = b": loaded at "
# What ends the use of a card, and what ends everything
OVER = [card_stop.STOPPED, card_stop.CUT_OFF, b"NT display: stopped, ", b"starting the device failed",
        b"adding the device failed", b"DriverEntry failed", b"exception in driver code, device stopped"]
DEAD = [b"PANIC", b"FATAL: "]
STEADY, WRONG = b"NT display: endurance ", b"NT display: endurance FAILED"
STEPS = [
    ("loaded", LOADED),
    ("registered", b"registered with version"),
    ("started", STARTED),
    ("engine", card_panel.ENGINE),
    ("first work done", b"NT display: the card has finished its first work"),
    ("picture read back right", b"NT display: the card draws, proven"),
]
ENDS = [b"DriverEntry failed", b"NT display: stopped", b"NT driver: exception", b"abandon", b"starting the device",
        b"adding the device", b"PANIC", b"FATAL: ", b"panicked", b"is not the one that was ordered", b"order for a start ignored",
        b"NT display: no 3D with this card", b"did not finish its first work", b"NT display: no picture from the card",
        b"NT display: the card draws"]
ON_CARD = b"NT display: the desktop is on this card"
LOST = [b"NT display: the driver starts once more", b"NT display: no driver can show a picture", b"NT display: the desktop is back on"]
# The compositor has drawn with the processor, if only for one picture.
GAVE_UP = re.compile(rb"(?m)^.*compositor: GPU (?:draw failed|fallback)[^\r\n]*")
TESTED = b"compositor: Vulkan 2D pixel test passed"
MAKERS = {"10de": b"NVIDIA", "1002": b"AMD", "8086": b"Intel"}
WITHOUT_STOP = [e for e in ENDS[:-1] if e != b"NT display: stopped"]
NO_TEST_PICTURE = b"NT display: no test picture,"
SLOT = 8
VIRTUAL = (0x1af4, 0x1050, 0x1af4, 0x1100, 1)
DISGUISE = {
    "amd": (0x1002, 0x13c0, *board(), 0xc1),
    "intel": (0x8086, 0x9b41, *board(), 2),
}
# Register models in place of a card: program with its arguments, and the place in the guest
MODELS = {
    "intel": (["intel_gpu.py", "--panel", "--reserved", "--firmware", "--notebook"], "00:02.0"),
    "amd": (["amd_raphael.py"], "01:00.0"),
}


# The package of the model card has spaces in its names, and the driver in a folder of its own.
MODEL, PARTS = "my model.json", "my parts"
C_DRIVE, VULKAN = "/System/var/wxe/drive_c/", "anyos-card"


class Guest(display.Guest):
    programs = False
    ends = ENDS[:-1]

    def login(self, *args, **options):
        """The driver starts before the login, and without programs only the log counts."""
        if self.programs:
            threading.Thread(target=self.watch, daemon=True).start()
            super().login(*args, **options)

    def watch(self):
        """Without the card there is nothing to wait for, so a failure ends the VM."""
        while self.process.poll() is None:
            text = self.log.read_bytes()
            if any(e in text for e in self.ends) and not in_use(text):
                time.sleep(4)
                self.process.terminate()
                return
            time.sleep(1)

    def open_terminal(self):
        if self.programs:
            super(display.Guest, self).open_terminal()


def over(text, monitor):
    """Whether the run has its result. With a monitor that is the picture there, which comes after the proof."""
    if not monitor:
        return any(e in text for e in ENDS)
    return any(e in text for e in ENDS[:-1]) or NO_TEST_PICTURE in text or card_panel.handed_over(text, 1)


def named(card, told, known):
    """Programs also pass when the processor draws, so the line about the card has to name this one.
    Some programs know only its name. It counts if another one has found the right numbers with it.
    `known` has these names."""
    # The processor has a maker's number with five digits. A line that is not understood has no name that counts.
    lines = re.findall(rb'PROOF \S+ card "([^\r\n]*)" (?:([0-9a-f]+:[0-9a-f]+)|)', told)
    # OpenGL names the card as the service does, which puts its name in brackets.
    lines = [(re.sub(rb"^Virtio-GPU Venus \((.*)\)$", rb"\1", name), numbers) for name, numbers in lines]
    known.update(name for name, numbers in lines if numbers == card.lower().encode())
    right = bool(lines) and all(numbers == card.lower().encode() or not numbers and name in known for name, numbers in lines)
    what = b" ".join(numbers or name for name, numbers in lines)
    return f"CARD {'PASS' if right else 'FAIL'} expected {card}, named {what.decode() or 'nothing'}"


# Direct3D 12 takes the driver of the processor only after that of the card has failed, and DXGI
# names the card all the same. Programs of others, like Godot, cannot tell.
TWELVE = re.compile(rb"PROOF (Direct3D-12|Godot-d3d12) ")
FELL_BACK = re.compile(rb"[/\\\\]wxe-vulkan\.dll' base=|Failed to create Vulkan device")


def finished(told):
    """Nothing if a program of --run said PASS and ended by itself with 0, otherwise what is missing"""
    if TWELVE.search(told) and FELL_BACK.search(told):
        return ["PROOF FAIL: the card made no device for Direct3D 12, the processor drew"]
    passed = re.search(rb"PROOF \S+ PASS", told) and not re.search(rb"PROOF \S+ FAIL", told)
    ended = re.search(rb"exited with (\d+)", told)
    if passed and ended and ended[1] == b"0":
        return []
    how = f"ended with {ended[1].decode()}" if ended else "did not end"
    return [f"PROOF FAIL: {'passed' if passed else 'never passed'} and {how}"]


def shown_by(device, card, known):
    """Whether libgl has drawn with the card. It tells only the name, which the service puts in
    brackets, so a program of --run has to have found the numbers of the card with the same name."""
    inner = re.fullmatch(r"Virtio-GPU Venus \((.*)\)", device)
    return (inner[1] if inner else device).encode() in known if card else True


def forger(guest, args, left, known):
    """Forger through libgl, after the programs of --run. Without a real card any device will do."""
    try:
        device, frames = forger_service.measure(guest, limit=left())
    except Exception as e:
        return f"FORGER FAIL {e}"
    told = forger_service.summary(device, frames)
    if not shown_by(device, args.expect, known):
        names = b", ".join(sorted(known)).decode(errors="replace") or "no name"
        return f"FORGER FAIL {told}, but {args.expect} has {names}"
    return f"FORGER PASS {told}"


def start(guest, line, left):
    """Types a command and sees to it that its Windows program starts. The window of the program
    before takes the keyboard with it for a moment, and then the first letters are lost."""
    program = line.split()[2].replace("\\", "/").rsplit("/", 1)[-1] if line.startswith("wxe run ") else ""
    time.sleep(1)
    for attempt in range(3):
        guest.offset = guest.log.stat().st_size
        guest.enter(line + " &")
        if not program:
            return
        begun = rb"(?i)wxe spawn: '[^'\r\n]*" + re.escape(program).encode()
        try:
            if b"sys_spawn: FAILED" not in guest.wait(begun + rb"|sys_spawn: FAILED[^\r\n]*", min(left(), 15)):
                return
        except TimeoutError:
            pass
        print("typed again:", line)
        time.sleep(1)
    raise TimeoutError("did not start: " + line)


def card_memory(log):
    """Whether the driver of the service, from tests/compat/windows_vulkan_card_memory.h, has used the card"""
    right = [log.count(b"card memory: pages that the service gave back are right")]
    right.append(len(re.findall(rb"card memory: \d+ pages of a program are right", log)))
    wrong = re.search(rb"card memory: [^\r\n]*(?:WRONG|gives)[^\r\n]*", log)
    if wrong or not all(right):
        return "PROBE FAIL: " + (wrong[0].decode(errors="replace") if wrong else "the card was not given any memory of a program")
    return f"PROBE PASS: the card wrote into {right[1]} pieces of memory of a program, {right[0]} of them were given back before"


def free(guest, left):
    """Free memory of anyOS in KiB"""
    time.sleep(3)  # The worker of a program ends after it.
    told = guest.command("free", min(left(), 20)).decode(errors="replace")
    return int(re.search(r"\d+ KiB +\d+ KiB +(\d+) KiB", told)[1])


def kinds(free, processes):
    """What the used memory is, from what `free` and `ps -vax` tell, in KiB"""
    used = int(re.search(r"Mem: +\d+ KiB +(\d+) KiB", free)[1])
    heap = int(re.search(r"Heap: +(\d+) KiB", free)[1])
    # Each thread is a line with the pages of its whole process.
    rows = set(re.findall(r"^\d+ +\d+ +\S+ +\d+ +\S+ +([1-9]\d*) +\d\S*(?: [KMGT]?i?B)? +\d\S*(?: [KMGT]?i?B)? +(\S[^\r\n]*?) *\r?$", processes, re.M))
    rows = sorted(((int(pages) * 4, name) for pages, name in rows), reverse=True)
    programs = sum(size for size, _ in rows)
    most = ", ".join(f"{name} {size}" for size, name in rows[:6])
    return f"MEMORY kinds in KiB: kernel heap {heap}, programs {programs} ({most}), files, drivers and others {used - heap - programs}"


def tell_kinds(guest):
    try:
        print(kinds(*(guest.command(c, 20).decode(errors="replace") for c in ("free", "ps -vax"))), flush=True)
    except (RuntimeError, TimeoutError, TypeError) as e:
        print(f"MEMORY kinds unknown ({type(e).__name__})", flush=True)


def again(guest, times, left):
    """Whether the native program leaves memory behind when it runs again and again"""
    left_over = [free(guest, left)]
    for turn in range(times):
        guest.offset = guest.log.stat().st_size
        guest.enter("/System/bin/probe-native 5 &")
        if b"PROBE PASS" not in guest.wait(rb"PROBE (?:PASS|FAIL)[^\r\n]*", left()):
            return f"PROBE FAIL: its run {turn + 2} went wrong"
        left_over.append(free(guest, left))
    each = [before - after for before, after in zip(left_over, left_over[1:])]
    # The first two still load things that stay.
    counted = each[2:] or each
    lost = sum(counted) // len(counted)
    # What comes back with the service was its own, the rest has no owner.
    ended = b"Killed " in guest.command("killall graphics-service", min(left(), 20))
    back = free(guest, left) - left_over[-1]
    # Each run has some 250 pieces of memory. One page lost of each of them would be 1 MiB.
    return (f"PROBE {'PASS' if lost < 1024 else 'FAIL'}: {times} more runs, each took {lost} KiB for good "
            f"({', '.join(map(str, each))}), {back} KiB came back {'with the end' if ended else 'WITHOUT an end'} of the service")


def draw(guest, args, end):
    """Vulkan of the package, first alone and then for all programs. Returns what they said."""
    said = []

    def show(output):
        said.extend(l.strip().decode(errors="replace") for l in output.splitlines() if b"PROBE " in l)

    left = lambda: max(5, end - time.monotonic())
    if args.live_start:
        card_stop.guard(guest, left())
    guest.offset = 0
    # A driver started live counts as running only after its first pictures. Before that
    # `wxe` leaves the card out, and programs find none.
    ready = b"NT display: the card draws" if args.live_start else b"NT display: engine started"
    if ready not in guest.wait(b"|".join([ready, *ENDS]), left()):
        return ["PROBE not started, the card takes no work"]
    if not (args.linux_programs or args.macos_programs):
        guest.command("wxe setup", left())
    # The card began to run after the system had looked for such cards.
    # It writes nt.running anew, but only two files of the package are here, elsewhere.
    guest.command("wxe --refresh-graphics" + (
        "" if args.as_installed else "; cp /System/Drivers/nt.test /System/Drivers/nt.running"), left())
    guest.offset = guest.log.stat().st_size
    if args.linux_programs or args.macos_programs:
        run_programs = mxe_graphics_card.prove if args.macos_programs else prove
        told = run_programs(guest, guest.log.parent, left, model=args.rehearse, photos=not args.photo_at_end)
        text = guest.log.read_bytes()
        gone = [sign for sign in (card_stop.GONE, card_stop.STOPPED, card_stop.CUT_OFF) if sign in text]
        linux_gui.check(not gone, "the programs ended only after the card was taken away")
        return told
    memory = []

    def note_memory():
        # Only a number to read, a run on a card must not end for it.
        try:
            memory.append(free(guest, left))
        except (RuntimeError, TimeoutError, TypeError) as e:
            memory.append(f"unknown ({type(e).__name__})")

    note_memory()
    # In the background, or one that hangs keeps the shell from stopping the card.
    guest.enter(f"wxe run /system/bin/probe64.exe c:/{VULKAN}/{args.vulkan_driver.name} 5 &")
    output = guest.wait(rb"PROBE PASS|PROBE FAIL[^\r\n]*|wxe run: process \d+ exited with \d+", left())
    # Its end must not be taken for that of the next command.
    if b"exited with" not in output:
        output += guest.wait(rb"wxe run: process \d+ exited with \d+", left())
    show(output)
    if b"PROBE PASS" in output and args.service:
        guest.enter("/System/bin/probe-native 5 &")
        told = guest.wait(rb"PROBE (?:PASS|FAIL)[^\r\n]*", left())
        show(told)
        text = guest.log.read_bytes()
        with_driver = (b"Graphics service: starts with the Windows driver" in text
                       and b"Graphics service: the Windows driver does not work" not in text)
        if not with_driver or not args.rehearse and PROCESSOR.search(told.decode(errors="replace")):
            said.append("PROBE FAIL: through the service the processor has drawn, not the card")
        if args.card_memory:
            said.append(card_memory(guest.log.read_bytes()))
        if args.again and b"PROBE PASS" in told:
            said.append(again(guest, args.again, left))
    known = set()
    for i, line in enumerate(args.run if b"PROBE PASS" in output else []):
        start(guest, line, left)
        told = b""
        ends = rb"wxe run: process \d+ exited with \d+"
        try:
            told = guest.wait(rb"PROOF \S+ (?:PASS|FAIL)|" + ends, min(left(), args.run_limit))
            time.sleep(args.photo_after)
            if not args.photo_at_end:
                guest.screenshot(f"run{i}")
            if not re.search(ends, told):
                told += guest.wait(ends, min(left(), args.run_limit))
        finally:
            said.append("RUN " + line)
            said.extend(l.strip().decode(errors="replace") for l in told.splitlines() if re.search(rb"PROOF |exited with", l))
            if args.expect:
                said.append(named(args.expect, told, known))
                said.extend(finished(told))
    if args.forger and b"PROBE PASS" in output:
        said.append(forger(guest, args, left, known))
    # Only to read: what was loaded for the first time stays, so this is no loss yet.
    if left() > 30 and b"PROBE PASS" in output:
        note_memory()
        said.append("MEMORY free before the programs {} KiB, after them {} KiB".format(*memory))
    return said


def stop(guest, turn):
    """Lets the driver stop its card, for the `turn`th time. Returns whether it did so, and that in words."""
    guest.ends = WITHOUT_STOP
    return card_stop.stop(guest, turn)


def in_use(text):
    """Whether a driver works with the card or still starts it, so that the VM must not end"""
    last = max((text.rfind(sign) for sign in (LOADED, STARTED)))
    return last >= 0 and not any(text.rfind(sign) > last for sign in OVER) and not any(sign in text for sign in DEAD)


def starting(text):
    return in_use(text) and text.rfind(LOADED) > text.rfind(STARTED)


def panel_ready(text, turn):
    """Both the normal and fallback stop need this start's own handover."""
    if not in_use(text) or starting(text) or card_stop.CUT_OFF in text:
        return False
    if text.count(STARTED) != turn or text.count(card_stop.STOPPED) != turn - 1:
        return False
    if text.rfind(STARTED) < text.rfind(card_stop.STOPPED):
        return False
    current = text.rpartition(STARTED)[2]
    # Count partial lines too. A second handover may still be arriving.
    lines = list(re.finditer(card_panel.HANDOVER, current))
    if len(lines) != 1 or not current.startswith((b"\n", b"\r\n"), lines[0].end()):
        return False
    if current.count(DRAWN) != 1 or current.index(DRAWN) > lines[0].start():
        return False
    try:
        card_panel.mode(lines[0].group(), turn)
    except ValueError:
        return False
    return True


def restarts(guest, args, end, stop=stop, patience=130):
    """Stop and start the driver again and again. Returns what happened."""
    said = []
    try:
        turns(guest, args, end, said, stop)
    except Exception as error:
        said.append(f"RESTART FAIL: {error}")
    # The kernel gives a start 120 s. Nothing can stop the card before it has ended.
    late = time.monotonic() + patience
    while starting(guest.log.read_bytes()) and guest.process.poll() is None and time.monotonic() < late:
        time.sleep(.2)
    text = guest.log.read_bytes()
    if starting(text):
        return said + ["RESTART FAIL: the VM ended while the driver still started the card, WITHOUT a stop"]
    # A start without a right picture has a card that works, too.
    if in_use(text) and guest.process.poll() is None and not any("NOT STOPPED" in s for s in said):
        before = text.count(card_stop.STOPPED) + text.count(card_stop.CUT_OFF)
        # A failed proof causes the kernel to stop the device itself.
        if getattr(args, "intel_panel", False) and not panel_ready(text, before + 1):
            return said + ["RESTART FAIL: panel start incomplete, WITHOUT a stop"]
        said.append("STOP " + stop(guest, before + 1)[1])
    return said


# What programs tell of their speed
RATE = re.compile(rb"(?im)^.*(?:pictures per second|longest picture|shown: \d+ pictures|\bfps\b|verification_fps|minCodedExtent|frames in [\d.]+ seconds).*$")
OWN_FAILURE = re.compile(rb"(?m)^PROOF [^\r\n]*\bFAIL\b")
# vkcube says so itself, OpenGL programs with -info
LINUX_DEVICE = re.compile(rb"(?:GL_RENDERER\s*=|Selected GPU \d+:)[^\r\n]*Venus \(([^\r\n]+)\)")


# graphics-video.exe of tests/graphics/video_decode.py --service compares each value of the pictures
# with those of FFmpeg. How many have to match, and how many pictures the card has to decode.
VIDEO = {"avc": (17766, 1), "hevc": (92160, 1), "main10": (92160, 1), "avcp": (350208, 19),
         "og8": (1198080, 13), "og10": (1198080, 13), "hd8": (40435200, 13)}


def video_clip(line):
    """The clip that this line lets the card decode, or nothing"""
    told = re.match(r"wxe run \S*graphics-video\.exe /video (\S+) ", line)
    return told and told[1]


def video_failure(line, text):
    """Nothing if it is no line of a clip, or if each value of its pictures was right, otherwise why not"""
    clip = video_clip(line)
    if not clip:
        return ""
    if clip not in VIDEO:
        return f"unknown clip {clip}"
    told = re.findall(rb"(?m)^PROOF " + re.escape(clip.encode()) + rb" (matched=\d+ decoded=\d+|error=[^\r\n]*)", text)
    right = b"matched=%d decoded=%d" % VIDEO[clip]
    if told == [right] and re.search(rb"(?m)^PROOF " + re.escape(clip.encode()) + rb" PASS\r?$", text):
        return ""
    return f"clip {clip}: {told[-1].decode(errors='replace') if told else 'no result'}, expected {right.decode()}"


def drawn_by_card(text, whole, line, args, known):
    """Nothing if the program of this line has drawn with the driver of the card, otherwise why not.
    `text`: what it said, `whole`: the log so far"""
    # Its exit code says nothing if it was still busy when its time was over.
    if OWN_FAILURE.search(text):
        return "it says itself that it failed"
    if failure := video_failure(line, text):
        return failure
    if not args.vulkan_driver:
        return ""
    if line.startswith("wxe run "):
        if not re.search(rb"loader: loaded '[^'\r\n]*/" + re.escape(args.vulkan_driver.name.encode()) + b"'", text, re.I):
            return "never loaded the driver of the card"
        if TWELVE.search(text) and FELL_BACK.search(text) and not args.rehearse:
            return "the processor drew"
        failure = forger_service.showcase_failure(line, text, not args.rehearse)
        if failure:
            return failure
        told = named(args.expect, text, known) if args.expect and b"PROOF " in text else ""
        return told if " FAIL " in told else ""
    if line.startswith("mxe run /Users/Shared/openglshow-"):
        # A local OpenGL context can draw the entire test correctly on the CPU.
        # A line of the kernel may begin in the middle of this one.
        device = re.search(rb'MXE_GL name="zink [^"\r\n]*Venus \(([^"\r\n]+?)(?:\)"|\)?\[\d+\] )', text)
        maker = MAKERS.get((args.expect or "").split(":")[0].lower())
        if not device or text.count(b"MXE_GL name=") != 1:
            return "OpenGL did not select Zink on Venus"
        cpu = PROCESSOR.search(device[1].decode(errors="replace"))
        if not args.rehearse and (cpu or not maker or maker not in device[1]):
            return "OpenGL did not select the expected card"
        stats = re.search(rb"MXE_GL (\d+\.\d+) pictures per second, longest picture (\d+\.\d+) ms", text)
        result = re.search(rb"MXE_GL pictures=(\d+) failures=0(?=\r?$|\[\d+\])", text, re.M)
        if not stats or min(float(stats[1]), float(stats[2])) <= 0 or not result or int(result[1]) < 2:
            return "missing OpenGL timing or incorrect pictures"
        if getattr(args, "release", False):
            return ""
        opened = re.findall(rb"graphics open: worker=([1-9]\d*)\r?$", text[:device.start()], re.M)
        module = opened and re.search(rb"graphics submit: worker=" + opened[-1] + rb" module=([^\r\n]+)",
                                      text[:result.start()])
        expected = b"real.dll" if args.rehearse else args.vulkan_driver.name.lower().encode()
        if not module or re.split(rb"[\\/]", module[1].strip())[-1].lower() != expected:
            return "missing OpenGL submit through the expected driver"
    elif line.startswith("mxe run ") and args.expect:
        device = re.search(rb"MXE Metal: Venus device[^\r\n]*", text)
        maker = MAKERS.get(args.expect.split(":")[0].lower(), b"llvmpipe")
        if not device or maker not in device[0] or re.search(rb"MXE Metal(?:: local device| FAIL)", text):
            return "Metal has no device of the card"
        # The service tells its worker, and with its trace also the module that took the work.
        opened = re.findall(rb"graphics open: worker=(\d+)", text[:device.start()])
        if b"graphics open: worker=" in whole and not getattr(args, "release", False):
            module = opened and re.search(rb"graphics submit: worker=" + opened[-1] + rb" module=([^\r\n]+)", text)
            # The stand-in card of the model passes the work on to real.dll.
            names = [args.vulkan_driver.name.lower().encode()] + [b"real.dll"] * args.rehearse
            if not module or not module[1].strip().lower().endswith(tuple(names)):
                return "the driver of the card got no work from Metal"
    if line.startswith("lxe gui "):
        device = LINUX_DEVICE.search(text)
        if not device or (PROCESSOR.search(device[1].decode(errors="replace")) and not args.rehearse):
            return "the processor drew" if device else "named no card"
    service = b"Graphics service: starts with the Windows driver" in whole
    return "" if service and b"Graphics service: the Windows driver does not work" not in whole else "the service has no driver of the card"


def program_end(line, text, over):
    """Where the program of this line tells its end. One of anyOS with a folder of its own
    runs in the session and not below the terminal, so its own number counts."""
    path = line.split()[0]
    if not re.match(r"/Applications/[^/]+\.app/", path):
        return re.search(over, text)
    own = re.search(rb"spawn: '" + re.escape(path.encode()) + rb"' -> T(\d+)", text)
    return own and re.compile(rb"lxe exit: tid=" + own[1] + rb" parent=\d+ code=\d+ ").search(text, own.end())


def program_number(line, text):
    """The number of the process that this line started, to end it by force"""
    path = line.split()[0]
    path = path if path.startswith("/") else "/System/bin/" + path
    own = re.search(rb"(?<!wxe )spawn: '" + re.escape(path.encode()) + rb"' -> T(\d+)", text)
    return own and int(own[1])


def show(guest, lines, going, args=argparse.Namespace(vulkan_driver=None), after_round=lambda: None):
    """Programs on the desktop, one after the other and again from the first, each for its
    seconds. Escape ends it, or else Ctrl+C in its terminal. One that failed gets its next
    turn as well, and all are counted. One that does not end is killed, and the next one comes.
    If nothing works three times in a row, it is over."""
    said, known, row = [], set(), 0
    counts = [[0, 0] for _ in lines]
    over = guest.done.replace(b"code=0 ", rb"code=\d+ ")
    turn = 0
    while going() and row < 3 * len(lines):
        number, turn = turn % len(lines), turn + 1
        seconds, line = lines[number].split(":", 1)
        seconds, _, own = seconds.partition(",")
        # The window of the program before takes the first letters for a moment.
        for attempt in range(3):
            time.sleep(1.5)
            begin = guest.log.stat().st_size
            guest.enter(line)
            time.sleep(2)
            if b"sys_spawn: FAILED" not in guest.log.read_bytes()[begin:]:
                break
            print("typed again:", line, flush=True)
        began = time.monotonic()
        until = began + int(seconds)
        ended = lambda: program_end(line, guest.log.read_bytes()[begin:], over)
        while time.monotonic() < until and going() and not ended():
            time.sleep(.5)
        over_now = ended()
        # One picture of a clip takes no time. Its numbers say whether all was done.
        early = over_now and (b"code=0 " not in over_now[0] or not video_clip(line) and time.monotonic() - began < 3)
        for key in ([own] if own else []) + ["esc", "ctrl-c"]:
            if ended():
                break
            guest.key(key)
            late = time.monotonic() + 8
            while time.monotonic() < late and not ended():
                time.sleep(.3)
        # While it measures it hears no key, but it ends by itself after its seconds.
        late = max(until, time.monotonic()) + 30
        while time.monotonic() < late and not ended():
            time.sleep(.5)
        whole = guest.log.read_bytes()
        other = drawn_by_card(whole[begin:], whole, lines[number].split(":", 1)[1], args, known)
        wrong = bool(early or not ended() or other)
        counts[number][wrong] += 1
        row = row + 1 if wrong else 0
        if ended() and number == len(lines) - 1:
            after_round()
        elif ended() and getattr(args, "memory_each", False):
            after_round(number + 1)
        for told in RATE.findall(whole[begin:]):
            said.append(f"   {number + 1}: " + told.strip().decode(errors="replace")[:160])
            print(said[-1], flush=True)
        if other:
            said.append(f"SHOW {number + 1} FAIL, {other}")
            print(said[-1], flush=True)
        said.append(f"SHOW {number + 1} {'failed or was too short, FAIL' if early else 'shown' if ended() else 'does not end, FAIL'}: {line}")
        # Other work on this computer slows the programs, so their speed says little without it.
        print(f"LOAD of the computer after SHOW {number + 1}: {os.getloadavg()[0]:.0f} on {os.cpu_count()} processors", flush=True)
        print(said[-1], flush=True)
        if not ended():
            try:
                guest.open_terminal()  # the next line would only go to this program
            except (AssertionError, TimeoutError, RuntimeError) as why:
                # The driver still has to stop its card.
                said.append(f"SHOW no terminal afterwards, FAIL: {str(why)[:120]}")
                print(said[-1], flush=True)
                break
            # Only this program ends. The others still get their turns.
            own = program_number(line, guest.log.read_bytes()[begin:])
            if own:
                guest.enter(f"kill {own}")
            late = time.monotonic() + 15
            while time.monotonic() < late and not ended():
                time.sleep(.5)
            said.append(f"SHOW {number + 1} {'was ended by force' if ended() else 'is still there'}")
            print(said[-1], flush=True)
    for number, (good, bad) in enumerate(counts, 1):
        said.append(f"SHOW {number} in all: {good} times right, {bad} times {'FAIL' if bad else 'wrong'}")
        print(said[-1], flush=True)
    return said


def photo(guest, args):
    """Whether the card draws the desktop itself: what the compositor says, and a picture that
    is fetched after the end. Needs the compositor with desktop-proof."""
    import desktop_photo
    wait = time.monotonic() + 60
    while TESTED not in guest.log.read_bytes() and time.monotonic() < wait:
        time.sleep(.5)
    if args.rehearse:
        # The compositor takes only a stand-in card that says it is a real one.
        try:
            told = desktop_photo.request(guest, 1)
            who = "its stand-in card" if "card=true" in told else "the processor"
            return f"DESKTOP PHOTO of the model, {who} draws it: {told}"
        except (RuntimeError, TimeoutError) as e:
            return f"DESKTOP PHOTO FAIL: {e}"
    size = re.findall(rb"the desktop is on this card, (\d+)x(\d+)", guest.log.read_bytes())[-1]
    place = int(args.bus, 16) << 8 | (0 if args.machine == "q35" else SLOT) << 3
    try:
        told = desktop_photo.prove_desktop(guest, 1, (f"{place:04x}", args.expect.lower()), tuple(map(int, size)))
    except (RuntimeError, TimeoutError) as e:
        return f"DESKTOP PHOTO FAIL: {e}"
    return f"DESKTOP PHOTO PASS: the card draws it, {told}"


def composed(log, rehearse):
    """What the counters of the compositor say at the end of a run: after its change to the card
    the processor may not put together a single picture of the desktop."""
    import desktop_photo
    if rehearse and b"DESKTOP_COMPOSE " not in log:
        return "DESKTOP COMPOSE: this compositor does not count"
    try:
        return f"DESKTOP COMPOSE PASS: {desktop_photo.check_composition(log)} pictures by the card, 0 by the processor"
    except RuntimeError as e:
        counts = re.findall(rb"DESKTOP_COMPOSE ([^\r\n]*)", log)
        return f"DESKTOP COMPOSE FAIL: {e}, {counts[-1].decode(errors='replace') if counts else 'no counter'}"


def desktop(guest, args, end):
    """The desktop moves from the picture of the firmware to the driver. At the end anyOS
    restarts, and has to stop the card before that: nothing else can."""
    def until(sign, seconds):
        late = min(end, time.monotonic() + seconds)
        while time.monotonic() < late:
            if sign in guest.log.read_bytes():
                return True
            if guest.process.poll() is not None:
                break
            time.sleep(.2)
        return sign in guest.log.read_bytes()

    guest.enter("live_start /System/gfx/order-live")
    if until(ON_CARD, 240):  # with display-stages-test it comes after the test pictures
        said = ["DESKTOP is on the card, somebody has to look at it"]
        rest = time.monotonic() + args.stay if args.stay else end - 170  # time for the last program to end, and to stop the card
        stop = guest.log.parent / "end"
        print(f"DESKTOP is there. This file ends it: {stop}", flush=True)
        going = lambda: time.monotonic() < rest and guest.process.poll() is None and not stop.exists()
        if args.vulkan_driver:
            # As `draw` does it: the programs and the service learn of a card that came later.
            guest.command("wxe setup", 60)
            guest.command("wxe --refresh-graphics", 60)
        if args.desktop_photo:
            said.append(photo(guest, args))
        if args.show:
            for line in args.before:
                guest.command(line, 60)
            clock = lambda: 60
            memory = [free(guest, clock)]
            tell_kinds(guest)
            def after_round(program=0):
                try:
                    if program:
                        print(f"MEMORY free {free(guest, clock)} KiB after program {program}", flush=True)
                        return
                    memory.append(free(guest, clock))
                    print(f"MEMORY free {memory[-1]} KiB after round {len(memory) - 1}", flush=True)
                    tell_kinds(guest)
                except (RuntimeError, TimeoutError, TypeError) as e:
                    print(f"MEMORY unknown ({type(e).__name__})", flush=True)
            said += show(guest, args.show, going, args, after_round)
            # anyOS keeps the files of programs for 300 seconds after their end.
            quiet = time.monotonic() + args.settle
            while time.monotonic() < quiet and guest.process.poll() is None:
                time.sleep(1)
            try:
                memory.append(free(guest, clock))
                tell_kinds(guest)
                said.append(f"MEMORY free before {memory[0]} KiB, after {memory[-1]} KiB, {memory[0] - memory[-1]} KiB less, {memory[min(1, len(memory) - 1)] - memory[-1]} KiB of it after the first round")
            except (RuntimeError, TimeoutError, TypeError) as e:
                said.append(f"MEMORY unknown ({type(e).__name__})")
            print(said[-1], flush=True)
        while going():
            if not args.show:
                guest.enter("ls /System/bin")  # something that moves
            for _ in range(10):
                if going():
                    time.sleep(.5)
        if any(sign in guest.log.read_bytes() for sign in LOST):
            said.append("DESKTOP FAIL: the driver lost it")
        # This is memory of the card. Only somebody at the monitor knows what is seen there.
        given = re.findall(rb"for the monitor has Some\(Ok\(\((\d+), (\d+)\)\)\)", guest.log.read_bytes())
        if not given or any(int(wrong) or not int(others) for wrong, others in given):
            said.append(f"DESKTOP FAIL: pictures given to the monitor (wrong points, points unlike the first): {given}")
        else:
            said.append(f"DESKTOP: {len(given)} pictures given to the monitor were right and of more than one colour")
        if args.desktop_photo:
            said.append(composed(guest.log.read_bytes(), args.rehearse))
            print(said[-1], flush=True)
        if (args.desktop_photo or args.release) and not args.rehearse:
            text = guest.log.read_bytes()
            gave_up = GAVE_UP.findall(text)
            if gave_up or text.count(TESTED) != 1:
                said.append(f"DESKTOP FAIL: the processor drew it {len(gave_up)} times, the card was tested {text.count(TESTED)} times")
                said += ["   " + line.decode(errors="replace").strip()[:160] for line in gave_up[:20]]
            elif args.release:
                said.append("DESKTOP RELEASE PASS: the card was tested once, and the processor never took over")
    else:
        said = ["DESKTOP FAIL: it did not come to the card"]
    guest.enter("reboot")
    clean = until(card_stop.STOPPED + b"0x0", 60)
    return said + ["DESKTOP STOP by its driver" if clean else "DESKTOP FAIL: NOT STOPPED before the restart"]


def turns(guest, args, end, said, stop):
    panel = getattr(args, "intel_panel", None)
    monitor = panel or getattr(args, "monitor", False)

    def until(sign, times):
        while time.monotonic() < end and guest.process.poll() is None:
            text = guest.log.read_bytes()
            if monitor and text.count(card_stop.STOPPED) + text.count(card_stop.CUT_OFF) >= times:
                return False
            if not monitor and text.count(sign) >= times:
                return True
            if monitor and text.count(STARTED) == times:
                # The drawing proof can precede monitor setup. Start --stay
                # only after this start's handover, even for zero seconds.
                current = text.rpartition(STARTED)[2]
                if NO_TEST_PICTURE in current:
                    return False
                if sign in current and card_panel.handed_over(current, 1):
                    return True
            if any(e in text for e in WITHOUT_STOP) and not starting(text):
                return False
            time.sleep(.2)
        return False

    for turn in range(1, args.restarts + 2):
        if turn > 1:
            if panel and not card_panel.arm_restart(guest.log.parent):
                return said.append("FAIL model did not acknowledge restart")
            guest.command("live_start /System/gfx/order-live", max(5, end - time.monotonic()), expected_status=0)
        if not until(DRAWN, turn):
            return said.append(f"RESTART start {turn}: no right pictures")
        before = guest.log.stat().st_size
        rest = time.monotonic() + args.stay
        while time.monotonic() < rest and guest.process.poll() is None and WRONG not in guest.log.read_bytes():
            time.sleep(1)
        told = [l for l in guest.log.read_bytes()[before:].splitlines() if STEADY in l]
        if told:
            said.append("WORK " + told[-1].split(STEADY)[1].decode(errors="replace"))
        seconds = [int(l.split(STEADY)[1].split()[0]) for l in told if WRONG not in l]
        if args.work and max(seconds, default=0) < args.stay - 15:
            return said.append(f"RESTART start {turn}: the card did not work until the end")
        if WRONG in guest.log.read_bytes() or guest.process.poll() is not None:
            return said.append(f"RESTART start {turn}: failed while it ran")
        if panel:
            try:
                said.append(card_panel.request(guest.log.parent, turn, guest.log.read_bytes()))
            except Exception as error:
                # A missing picture must never bypass the driver's stop.
                said.append(f"FAIL panel {turn}: {error}")
        if panel and not panel_ready(guest.log.read_bytes(), turn):
            return said.append(f"FAIL panel {turn}: no current handover, WITHOUT a stop")
        clean, how = stop(guest, turn)
        proof = "drawing self-test passed" if monitor else "right pictures"
        said.append(f"RESTART start {turn}: {proof}, {args.stay} s of rest, {how}")
        if not clean:
            return
    if panel and (any(line.startswith("FAIL") for line in said)
                  or not card_panel.check_stops(guest.log.read_bytes(), DRAWN)):
        return said.append("FAIL panel restart")
    if monitor and not panel and "FAIL" in card_panel.monitor_result(guest.log.read_bytes(), args.restarts, False):
        return said.append("RESTART FAIL: monitor check failed")
    said.append("RESTART PASS")


linux_gui.Guest = Guest


def read(card, name):
    return int((Path("/sys/bus/pci/devices") / card / name).read_text(), 16)


def machine(command, args, memory):
    """The card at a fixed place of the guest, without its own start program"""
    command[command.index("-m") + 1] = str(memory)
    if args.cpu:
        command[command.index("-cpu") + 1] = args.cpu
    # Room for a memory window of 32 GiB
    command += ["-fw_cfg", "name=opt/ovmf/X-PciMmio64Mb,string=131072"]
    if args.vfct:
        command += ["-acpitable", f"file={args.vfct}"]
    if args.verbose:
        command += ["-fw_cfg", "name=opt/org.anyos/verbose,string=1"]
    if args.desktop:
        # Keep one PCI display adapter even when the boot picture is in RAM.
        command[command.index("-vga") + 1] = "none"
        if args.vfct or args.ramfb_only:
            # Without a first picture anyOS
            # starts no desktop, so QEMU shows one that belongs to no card.
            command += ["-device", "ramfb"]
    place = f"addr={SLOT}"
    if args.registers:
        for name in ("vfio_region_read", "vfio_region_write", "vfio_pci_write_config"):
            command += ["-trace", name]
        command += ["-D", str(args.record)]
    if args.model:
        bus, slot = MODELS[args.model][1].split(":")
        where = {"addr": slot.lstrip("0")}
        if bus != "00":  # behind a port, as in a real computer
            command += ["-device", f"pcie-root-port,id=slot8,chassis=1,slot=1,addr={SLOT}"]
            where = {"bus": "slot8", "addr": "0"}
        # QEMU gives the first free place to others before it comes to this card.
        places = {"ahci,id=ahci0": "9", "virtio-net-pci,netdev=n0": "0xa"}
        command = [f"{c},addr={places[c]}" if c in places else c for c in command]
        return command + ["-object", f"memory-backend-memfd,id=ram,size={memory}M,share=on",
                          "-machine", "q35,memory-backend=ram", "-device", json.dumps({
                              "driver": "vfio-user-pci", **where,
                              "socket": {"type": "unix", "path": str(args.socket)}})]
    if args.machine == "q35":
        command += ["-machine", "q35", "-device", f"pcie-root-port,id=slot8,chassis=1,slot=1,addr={SLOT}"]
        place = "bus=slot8,addr=0"
    # As in the real computer the sound of the monitor is function 1 of the same card.
    first, second = (f"{place}.0,multifunction=on", f"{place}.1") if args.sound else (place, "")
    if args.rehearse:
        sound = ["-device", f"intel-hda,id=sound8,{second}", "-device", "hda-output,bus=sound8.0"] if second else []
        return command + ["-device", f"{'virtio-vga' if args.desktop and not args.ramfb_only else 'virtio-gpu-pci'},{first}"] + sound
    sound = ["-device", f"vfio-pci,host={sound_of(args.card)},{second},rombar=0"] if second else []
    return command + ["-device", f"vfio-pci,host={args.card},{first},rombar={int(args.desktop and not args.ramfb_only)}{',x-no-mmap=on' if args.registers else ''}"] + sound


def sound_of(card):
    return card.rsplit(".", 1)[0] + ".1"


def main():
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--driver", type=Path, required=True)
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--card", required=True, help="place of the card at the host, like 0000:01:00.0")
    cli.add_argument("--base", type=Path, default=display.REPO / "build/common-base/clean")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--limit", type=int, default=120, help="seconds from the start of the VM to its end")
    cli.add_argument("--memory", type=int, default=8192, help="MiB for the guest")
    cli.add_argument("--machine", choices=["pc", "q35"], default="pc")
    cli.add_argument("--bus", default="00", help="bus of the card in the guest, 01 or later with q35")
    cli.add_argument("--look", action="store_true", help="only ask about the card, give it no work, name all calls")
    cli.add_argument("--trace", action="store_true", help="name all calls of the driver, and give the card work")
    cli.add_argument("--as-installed", action="store_true", help="the service finds the Vulkan driver as on the computer of a "
                     "user: in the folder of the package, through what wxe writes. On a real card needs --package")
    cli.add_argument("--package", type=Path, help="folder of the driver package with its INF file and its settings")
    cli.add_argument("--with", dest="extra", action="append", default=[], metavar="NAME",
                     help="further file of the package that the driver reads, may be repeated")
    cli.add_argument("--registers", action="store_true",
                     help="let QEMU write down each access of the guest to the card with its value, slow")
    cli.add_argument("--setting", action="append", default=[], metavar="NAME=VALUE",
                     help="tell the driver this as well, for its messages, may be repeated")
    cli.add_argument("--vulkan", type=Path, metavar="PROGRAM", help="let this program compute and draw")
    cli.add_argument("--macos-programs", type=Path, help="directory with Metal probes, traced MXE host, Shotcut.app and card.mp4")
    cli.add_argument("--linux-programs", action="store_true", help="programs of Debian draw through the graphics service")
    cli.add_argument("--photo-at-end", action="store_true",
                     help="no photo of the screen while programs draw: each one stops the guest and makes its waits look long")
    cli.add_argument("--vulkan-driver", type=Path, metavar="DLL", help="the Vulkan driver of the package")
    cli.add_argument("--beside", type=Path, action="append", default=[], metavar="DLL", help="what it needs in its folder")
    cli.add_argument("--restarts", type=int, metavar="N", help="stop the driver and start it again N times, 0 only stops it")
    cli.add_argument("--replace", type=int, default=0, metavar="N",
                     help="N times stop the driver, also by force, and start it again in the running system, then restart the guest")
    cli.add_argument("--work", action="store_true",
                     help="with --restarts: the kernel has display-endurance-test, and the card has to work all the time")
    cli.add_argument("--intel-panel", action="store_true",
                     help="verify the initial and shifted test pictures on the Intel model")
    cli.add_argument("--monitor", action="store_true",
                     help="a monitor is connected to the card and has to get the test picture, see --stay")
    cli.add_argument("--no-mode", action="store_true",
                     help="with --restarts: the driver is never asked about modes, also with a monitor")
    cli.add_argument("--desktop", action="store_true",
                     help="the card is the only one and gets the desktop of anyOS for --stay seconds. Needs --live-start. "
                     "With --rehearse the kernel has display-firmware-picture-test")
    cli.add_argument("--ramfb-only", action="store_true",
                     help="test --desktop with the initial picture in RAM and the PCI option ROM hidden. "
                     "Use a test kernel that reports no firmware picture to the card driver")
    cli.add_argument("--stay", type=int, default=5, help="seconds between the pictures and the stop, with --restarts "
                     "or --desktop. 0 with --desktop: until a file named end is beside the log, or --limit")
    cli.add_argument("--memory-each", action="store_true", help="with --show: the free memory after each program, not only after each round")
    cli.add_argument("--settle", type=int, default=0, help="with --show: seconds without a program before the last look at the memory")
    cli.add_argument("--release", action="store_true", help="with --show: the image is one of a release. Its graphics "
                     "service does not name the module that took the work, and its compositor does not count pictures. So a "
                     "program only has to name the card, and the compositor must never tell that the processor took over")
    cli.add_argument("--desktop-photo", action="store_true", help="with --desktop and --expect: the card has to draw the desktop "
                     "itself, and a picture of it is kept. Needs the compositor with desktop-proof")
    cli.add_argument("--show", action="append", default=[], metavar="SECONDS[,KEY]:LINE",
                     help="with --desktop: a program on it, may be repeated. They take turns until the end. "
                     "KEY ends it, like ctrl-q, otherwise Escape does")
    cli.add_argument("--before", action="append", default=[], metavar="LINE",
                     help="with --show: a command in the terminal before the first program, may be repeated")
    cli.add_argument("--live-start", type=Path, metavar="FILE", help="the program of tests/drivers/nt/live_start")
    cli.add_argument("--service", type=Path, help="graphics-service.exe, with --native")
    cli.add_argument("--native", type=Path, help="tests/graphics/native_vulkan")
    cli.add_argument("--card-memory", action="store_true", help="with --native: the Vulkan driver is the one of "
                     "tests/compat/windows_vulkan_as_card.c with -DCARD_MEMORY, and the card has to have written for it")
    cli.add_argument("--again", type=int, default=0, metavar="TIMES", help="with --native: run it again, and see whether memory is lost")
    cli.add_argument("--forger", action="store_true", help="with --vulkan and --service: play Forger, about 60 seconds more")
    cli.add_argument("--run", action="append", default=[], metavar="LINE", help="a command after that, may be repeated")
    cli.add_argument("--run-limit", type=int, default=45, metavar="SECONDS", help="for each half of such a command")
    cli.add_argument("--disk", type=Path, help="image in place of --base")
    cli.add_argument("--vfct", type=Path, metavar="TABLE", help="copy of the host's VFCT, for AMD's built-in graphics")
    cli.add_argument("--vfct-card", type=lambda t: tuple(int(n, 16) for n in t.split(":")), metavar="1002:13c0",
                     help="whose entry, for --rehearse")
    cli.add_argument("--photo-after", type=int, default=1, metavar="SECONDS",
                     help="with --run: time from the result of a program to the photo, for one that goes on to be watched")
    cli.add_argument("--file", action="append", default=[], metavar="FILE=PATH", help="a further file and its place in the guest")
    cli.add_argument("--expect", metavar="VENDOR:DEVICE", help="with --run: the card that has to draw, like 10de:2b85")
    cli.add_argument("--rehearse", action="store_true", help="a virtual card in place of the real one, tests this script")
    cli.add_argument("--disguise", choices=DISGUISE,
                     help="with --rehearse: whose numbers the kernel gives the card, see display-disguise-test")
    cli.add_argument("--model", choices=MODELS, help="with --rehearse: a model of the registers of such a card")
    cli.add_argument("--cpu", help="processor of the VM for QEMU, if not that of the host")
    cli.add_argument("--model-monitor", type=int, metavar="NUMBER", help="with --model amd: a monitor is plugged in at this connector")
    cli.add_argument("--verbose", action="store_true", help="the log also has what programs of Windows say to a debugger")
    cli.add_argument("--sound", action="store_true", help="also hand over function 1 of the card, the sound of its monitor")
    cli.add_argument("--prepare", type=Path, metavar="DISK", help="only make this disk, from --disk and all files of the run. With it as --disk a run starts at once")
    cli.add_argument("--dry", action="store_true", help="show the QEMU arguments for the card and stop")
    args = cli.parse_args()
    programs = bool(args.vulkan or args.linux_programs or args.macos_programs)
    if args.replace and (not args.live_start or args.restarts is not None or args.desktop or args.look or programs):
        cli.error("--replace needs --live-start and goes only with --monitor and --stay")
    if programs and not (args.vulkan_driver and args.disk) or args.vulkan and args.service and not args.native:
        cli.error("graphics programs need --vulkan-driver and --disk, --service needs --native")
    if args.macos_programs and (args.linux_programs or args.vulkan or not args.service or args.photo_at_end):
        cli.error("--macos-programs needs --service and screen captures, and runs alone")
    if args.linux_programs and (args.vulkan or not args.service):
        cli.error("--linux-programs needs --service and goes without --vulkan")
    if args.as_installed and not (args.service and (args.rehearse or args.package)):
        cli.error("--as-installed needs --service, and --package on a real card")
    if args.forger and not (args.vulkan and args.service):
        cli.error("--forger needs --vulkan and --service")
    if args.forger and not args.rehearse and not (args.expect and args.run):
        cli.error("--forger on a real card needs --expect, and --run with a program that names it")
    if args.run and not (args.expect or args.rehearse):
        cli.error("--run on a real card needs --expect")
    if args.expect and not re.fullmatch("[0-9a-fA-F]{4,5}:[0-9a-fA-F]{4}", args.expect):
        cli.error("--expect needs two numbers like 10de:2b85")
    if args.desktop and (not args.live_start or args.restarts is not None or args.look or args.monitor):
        cli.error("--desktop needs --live-start and goes only with programs for --show")
    if args.ramfb_only and (not args.desktop or args.vfct or args.model):
        cli.error("--ramfb-only needs --desktop without --vfct or --model")
    if args.desktop_photo and not (args.desktop and args.expect):
        cli.error("--desktop-photo needs --desktop and --expect")
    if args.show and not (args.desktop and all(re.match(r"\d+(,[a-z0-9-]+)?:.", line) for line in args.show)):
        cli.error("--show needs --desktop, and seconds before each line")
    if args.monitor and args.look:
        cli.error("--monitor needs a test picture and cannot run with query-only --look")
    if args.no_mode and (args.monitor or args.intel_panel or args.look or args.restarts is None):
        cli.error("--no-mode needs --restarts and excludes --monitor, --intel-panel and --look")
    if args.restarts is not None and (args.restarts < 0 or not args.live_start or programs or args.look):
        cli.error("--restarts needs --live-start and goes neither with programs that draw nor with --look")
    if args.model and not args.rehearse:
        cli.error("--model needs --rehearse")
    args.socket, args.record = None, "registers.log"
    if args.model:
        args.bus = MODELS[args.model][1].split(":")[0]
    if args.intel_panel and (not args.rehearse or args.model != "intel" or args.restarts != 1):
        cli.error("--intel-panel needs --rehearse --model intel --restarts 1 --live-start")
    if args.dry:
        command = ["qemu-system-x86_64", "-m", "0", "-vga", "std"]
        if args.cpu:
            command += ["-cpu", args.cpu]
        print(" ".join(machine(command, args, args.memory)))
        return
    if not args.rehearse and not args.prepare:
        for function in (args.card, *([sound_of(args.card)] if args.sound else [])):
            owner = (Path("/sys/bus/pci/devices") / function / "driver").resolve().name
            linux_gui.check(owner == "vfio-pci", f"{function} belongs to {owner}, not to vfio-pci")
    if args.prepare and not args.disk:
        cli.error("--prepare needs --disk")
    work = args.output.resolve() / time.strftime("%H%M%S")
    work.mkdir(parents=True)
    args.record = work / "registers.log"
    if args.intel_panel:
        (work / "check-panel").touch()
    flat = work / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    names = ("vendor", "device", "subsystem_vendor", "subsystem_device", "revision")
    ids = dict(zip(names, DISGUISE.get(args.model or args.disguise, VIRTUAL))) if args.rehearse else {n: read(args.card, n) for n in names}
    if args.vfct:
        # The card has another place in the guest.
        copy = work / "vfct.bin"
        copy.write_bytes(vfct.moved(args.vfct.read_bytes(), args.vfct_card or (ids["vendor"], ids["device"]),
                                    (int(args.bus, 16), 0 if args.machine == "q35" else SLOT, 0)))
        args.vfct = copy
    package = work / "driver.conf"
    package.write_text(f"service={args.driver.stem}\nimage={args.driver.name}\nclass=display\n"
                       f"match={ids['vendor']:04X}:{ids['device']:04X}\n")
    place = f"{args.bus}:{0 if args.machine == 'q35' else SLOT:02x}.0"
    if args.model:
        place = MODELS[args.model][1]
    order = work / "nt.display"
    options = " look" if args.look else " trace" if args.trace else ""
    if args.intel_panel or args.monitor:
        options += " first"
    elif args.no_mode:
        options += " none"
    order.write_text(f"{place} {ids['vendor']:04x}:{ids['device']:04x} "
                     f"{ids['subsystem_device']:04x}:{ids['subsystem_vendor']:04x} {ids['revision']:02x} "
                     f"{hashlib.sha256(args.driver.read_bytes()).hexdigest()}{options}\n")
    folder = f"/System/Drivers/nt/{ids['vendor']:04x}-{ids['device']:04x}/"
    disk = work / "vm.qcow2"
    files = [(order, "/System/Drivers/nt.display"), (flat, "/System/kernel.bin")]
    settings = [package]
    if args.package:
        settings = sorted(args.package.glob("*.inf")) + [args.package / name for name in args.extra]
        linux_gui.check(sum(f.suffix == ".inf" for f in settings) == 1, "the package needs exactly one INF file")
    files += [(f, folder + f.name) for f in [*settings, args.driver]]
    if args.setting:
        more = work / "nt.settings"
        more.write_text("\n".join(args.setting) + "\n")
        files.append((more, "/System/Drivers/nt.settings"))
    if args.rehearse and not args.package:
        # With it `wxe` writes nt.running itself, as for the package of a real card.
        about = work / "install.conf"
        about.write_text(f"device={ids['vendor']:04X}:{ids['device']:04X}\nclass=display\ninf=model.inf\nname=Model of a card\n"
                         f"provider=anyOS\nversion=1.0.0.0\ndate=01/01/2027\nuser=VulkanDriverName|%13%\\{MODEL}\n")
        files += [(about, folder + about.name)]
    if args.desktop:
        files = [f for f in files if f[1] != "/System/Drivers/nt.display"]
    files += [(Path(name), path) for name, path in (f.split("=", 1) for f in args.file)]
    if args.live_start:
        Guest.programs = True
        if args.restarts is not None or args.replace:
            Guest.ends = WITHOUT_STOP
        live = work / "order-live"
        live.write_text(card_panel.live_order(order.read_text(), args.intel_panel))
        files += [(args.live_start, "/System/bin/live_start"), (live, "/System/gfx/order-live")]
        # While a card has no driver, or still starts, the first sign-in waits for the user in
        # Settings. Then there is no terminal to stop the card. This program ends at once there.
        files += [(args.live_start, "/Applications/Settings.app/Settings")]
    if programs:
        Guest.programs = True
        if args.vulkan:
            files += [(args.vulkan, "/System/bin/probe64.exe")]
        files += [(f, f"{C_DRIVE}{VULKAN}/{f.name}") for f in [args.vulkan_driver, *args.beside]]
        if args.service:
            about, running = work / "card.json", work / "nt.running"
            about.write_text(json.dumps({"file_format_version": "1.0.0", "ICD": {
                "library_path": f".\\{args.vulkan_driver.name}", "api_version": "1.3.0"}}))
            running.write_text(f"name=card\nvulkan=C:\\{VULKAN}\\card.json\n")
            if args.as_installed:
                parts = "" if args.package else PARTS + "/"
                files += [(f, folder + parts + f.name) for f in [args.vulkan_driver, *args.beside]]
                if not args.package:
                    inner = work / "model.json"
                    inner.write_text(about.read_text().replace(".\\\\", f".\\\\{PARTS}\\\\"))
                    files += [(inner, folder + MODEL)]
            files += [(about, f"{C_DRIVE}{VULKAN}/card.json"), (running, "/System/Drivers/nt.test"),
                      (args.service, "/System/bin/graphics-service.exe")]
            if args.native:
                files += [(args.native, "/System/bin/probe-native")]
    if args.macos_programs:
        files += mxe_graphics_card.files(args.macos_programs)
    if args.disk:
        image = args.disk.resolve(strict=True)
        if args.prepare:
            prepared_disk.prepare(image, args.prepare.resolve(), [f for f in files if f[0] != flat], inject)
            print("prepared:", args.prepare)
            return
        every, files = len(files), prepared_disk.missing(image, files)
        print(f"files: {len(files)} of {every} are packed now", flush=True)
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", image, disk], check=True)
        inject(image, disk, files)
    else:
        base = args.base.resolve(strict=True)
        image = base / DISK
        overlay(base, disk, files)
    inject_esp_kernel(image, disk, flat)
    boot = argparse.Namespace(output=work, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                              persistent_overlay=args.desktop_photo, adjust_qemu=lambda c: machine(c, args, args.memory))
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "WDDM/card")
    log = work / "verify.log"
    failed, said, asked, model, sockets = None, [], None, None, None
    end = time.monotonic() + args.limit
    try:
        if args.model:
            program, *more = MODELS[args.model][0]
            if args.model_monitor is not None:
                more += ["--monitor", str(args.model_monitor)]
            # Keep the Unix socket path below 108 bytes.
            sockets = tempfile.TemporaryDirectory(prefix="anyos-card-")
            args.socket = Path(sockets.name) / "card"
            command = [sys.executable, display.REPO / "tests/drivers" / program, *more,
                       "--socket", args.socket, "--trace", work / "model.trace", "--picture", work / "model.png"]
            model = card_model.start(command, work / "model.log")
        with linux_gui.boot(boot, disk, fresh=bool(args.vulkan or args.desktop or args.replace or args.restarts is not None)) as guest:
            if args.desktop:
                said, end = desktop(guest, args, end), 0
            elif args.replace:
                said, end = card_stop.replaced(guest, DRAWN, args.stay, args.replace), 0
            elif programs or args.restarts is not None:
                # Programs leave time for the driver to stop its card.
                try:
                    said = draw(guest, args, end - 15 * bool(args.live_start)) if programs else restarts(guest, args, end)
                finally:
                    asked = log.stat().st_size
                    if programs and args.live_start and guest.process.poll() is None:
                        said.append("STOP " + stop(guest, 1)[1])
                end = 0
            while time.monotonic() < end and guest.process.poll() is None:
                text = log.read_bytes()
                if over(text, args.monitor):
                    time.sleep(3)
                    break
                time.sleep(1)
            if not args.desktop and not args.replace:
                guest.screenshot("desktop")
    except Exception as e:
        failed = e
    finally:
        if args.desktop_photo and disk.exists():
            try:
                import desktop_photo
                said.append("DESKTOP PHOTO %dx%d kept" % desktop_photo.collect(disk, 1, work / "desktop-1.png"))
            except Exception as e:
                said.append(f"DESKTOP PHOTO FAIL: not fetched, {e}")
        disk.unlink(missing_ok=True)
        if args.vfct:
            args.vfct.unlink(missing_ok=True)
        flat.unlink(missing_ok=True)
        if model:
            try:
                card_model.finish(model)
            except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
                failed = failed or error
        if sockets:
            sockets.cleanup()
    text = log.read_bytes() if log.exists() else b""
    if args.no_mode and said[-1:] == ["RESTART PASS"] and not card_panel.check_no_mode(text, args.restarts):
        said[-1] = "FAIL unexpected mode activity or incomplete no-mode sequence"
    if args.intel_panel and said[-1:] == ["RESTART PASS"] and not card_panel.check_stops(text, DRAWN):
        said[-1] = "FAIL final panel sequence"
    for line in text.splitlines():
        if b"NT d" in line:
            print("  ", line.decode(errors="replace"))
    if args.monitor and not args.replace:
        verdict = card_panel.monitor_result(text, args.restarts, args.intel_panel)
        # A late line in the final serial log can invalidate the earlier verdict.
        if "FAIL" in verdict and said[-1:] == ["RESTART PASS"]:
            said[-1] = "RESTART FAIL: monitor check failed"
        said.insert(0, verdict)
    for name, sign in STEPS:
        print(f"{name}: {'yes' if sign in text else 'NO'}")
    for sign in ENDS:
        if sign in text:
            print("end:", sign.decode())
    if programs and not args.desktop and card_stop.too_late(text, asked):
        said.append("PROBE FAIL: it passed only after the card was taken away")
    report = programs or args.desktop or args.restarts is not None or args.replace or args.monitor
    if report:
        print(*(said or ["PROBE has said nothing"]), sep="\n")
    if failed:
        print("the VM ended early:", failed)
    print("log:", log)
    bad = re.compile("FAIL|failed while|did not work|NOT STOPPED|no right pictures|not started")
    if args.restarts is not None and said[-1:] != ["RESTART PASS"]:
        sys.exit(1)
    if args.model and failed:
        sys.exit(1)
    if report and (failed or not said or any(map(bad.search, said))):
        sys.exit(1)


if __name__ == "__main__":
    main()
