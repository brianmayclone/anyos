#!/usr/bin/env python3
"""Exercise the 1024x768 English desktop as UID 1000 in a disposable LXE snapshot.

Use an overlay from common_base.py with the LXE flavor. Requires network
access for the Store and the stock passwordless test administrator.
"""
import json
import re
import tempfile
import time
from pathlib import Path

from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def exercise(guest, mouse, rounds):
    samples = []

    def click(x, y):
        mouse((x, y), "left-down", "left-up")
        time.sleep(.5)

    def focus(slot):
        guest.key(f"ctrl-f{slot}")
        time.sleep(.4)

    def since(offset):
        with guest.log.open("rb") as stream:
            stream.seek(offset)
            return stream.read()

    def await_log(offset, pattern, timeout=15):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            data = since(offset)
            check(not re.search(rb"KERNEL PANIC|panicked at kernel/src/|END PANIC", data), "kernel panic")
            match = re.search(pattern, data)
            if match:
                return match
            time.sleep(.2)
        guest.screenshot("timeout")
        raise TimeoutError(pattern)

    def launch(name):
        start = guest.log.stat().st_size
        guest.key("alt-r")
        await_log(start, rb"first_present tid=.*size=580x64")
        time.sleep(.4)
        guest.enter(name.lower())
        relative = "Management/" + name if name == "Activity Monitor" else name
        app = re.escape(relative.encode() + b".app'")
        prompt = rb"PERM_NEEDED for '/Applications/" + app
        spawn = rb"spawn: '/Applications/" + app + rb" -> T(\d+) "
        if await_log(start, prompt + b"|" + spawn).group(0).startswith(b"PERM"):
            time.sleep(1)
            guest.key("ret")
        tid = await_log(start, spawn)[1]
        owner = tid
        if name == "Screen Magnifier":
            owner = await_log(start, rb"spawn: '/System/bin/lxegui' -> T(\d+) ")[1]
        await_log(start, rb"first_present tid=" + owner + rb" win=")
        time.sleep(.5)
        return tid

    def sample(label):
        focus(1)
        start = guest.log.stat().st_size
        guest.enter("sysinfo")
        await_log(start, rb"PID +: \d+")
        data = since(start)
        values = [re.search(pattern, data) for pattern in (
            rb"Physical +: \d+ KiB total, (\d+) KiB used",
            rb"Heap +: (\d+) KiB used",
            rb"Threads \((\d+)\)",
        )]
        # Busy Xlib clients can interleave diagnostics with serial output.
        if not all(values):
            raise ValueError(f"incomplete sysinfo sample {label}")
        physical, heap, threads = (int(match[1]) for match in values)
        if label.startswith("recovered-"):
            for name in (b"App Store", b"Activity Monitor", b"Terminal"):
                check(name in data, f"{label}: {name!r} no longer running")
            for name in (b"lxegui", b"xzoom", b"Screen Magnifier", b"Calculator", b"Notepad"):
                check(name not in data, f"{label}: {name!r} still running")
        item = dict(label=label, physical_kib=physical, heap_kib=heap, threads=threads)
        samples.append(item)
        guest.log.with_name("samples.json").write_text(json.dumps(samples, indent=2))
        print(item, flush=True)
        return item

    launch("Terminal")
    sample("desktop")
    launch("App Store")
    time.sleep(3)
    click(85, 87)
    for k in ("x", "y", "o", "o", "m"):
        guest.key(k)
    time.sleep(1)
    click(552, 189)
    start = guest.log.stat().st_size
    click(329, 470)
    installer = await_log(start, rb"spawn: '/System/bin/lxe' -> T(\d+) ")[1]
    time.sleep(1)
    click(620, 505)
    launch("Activity Monitor")
    await_log(start, rb"lxe exit: tid=" + installer + rb" parent=\d+ code=0 ", 600)
    await_log(start, rb"lxe: installed /Applications/Screen Magnifier.app")
    time.sleep(2)
    guest.screenshot("monitor")
    for n in range(rounds):
        start = guest.log.stat().st_size
        tids = [launch(name) for name in ("Screen Magnifier", "Calculator", "Notepad")]
        focus(5)
        guest.key("4")
        guest.key("2")
        focus(4)
        guest.key("plus")
        focus(3)
        click(94, 239)
        guest.screenshot(f"active-{n}")
        for attempt in range(3):
            try:
                sample(f"active-{n}")
                break
            except ValueError:
                if attempt == 2:
                    raise
        for slot, key, tid in zip((6, 5, 4), ("alt-f4", "alt-f4", "q"), reversed(tids)):
            focus(slot)
            guest.key(key)
            await_log(start, rb"lxe exit: tid=" + tid + rb" parent=\d+ code=0 ")
        focus(3)
        click(88, 158)
        # Native fire-and-forget children have a five second waitpid grace period.
        time.sleep(7)
        idle = sample(f"recovered-{n}")
        if n == 0:
            baseline = idle
        else:
            check(idle["heap_kib"] < baseline["heap_kib"] + 2048, "at least one kernel stack retained")
            check(idle["threads"] <= baseline["threads"] + 1, "unexpected surviving workers")
    focus(3)
    guest.screenshot("recovered")
    check(not re.search(rb"SPIN TIMEOUT|KERNEL PANIC|EXCEPTION:|skipped deferred|queue full",
                        guest.log.read_bytes()), "unexpected kernel diagnostics")


if __name__ == "__main__":
    cli = parser()
    cli.add_argument("--rounds", type=int, default=5)
    args = cli.parse_args()
    if not args.image or args.rounds < 2:
        cli.error("provide --image and at least two rounds")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        with boot(args, args.image, online=True, fresh=True, standard_user=True, qmp=qmp) as guest:
            with pointer(guest, qmp) as mouse:
                exercise(guest, mouse, args.rounds)
