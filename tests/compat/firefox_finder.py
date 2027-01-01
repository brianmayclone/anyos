# SPDX-License-Identifier: MIT
"""Finder workload for the offline Firefox address test on a stock desktop."""
import json
import re
import time

import firefox_store
import firefox_gimp
from guest_files import metadata, read
from run import check

SOURCE = "/Users/Shared/addressload"
DEST = "/Users/brian/received/payload"
SIZE = 131072
PATHS = tuple(f"{a}/{b:02}/{c:02}.bin" for a in range(4) for b in range(32) for c in range(32))


def fixtures(folder):
    source = folder / "block.bin"
    source.write_bytes(bytes(range(256)) * (SIZE // 256))
    return [(source, f"{SOURCE}/payload/{name}") for name in PATHS]


def verify_overlap(log, start, end):
    check(0 <= start < end <= len(log), "invalid typing interval")
    marker = re.compile(rb"\[exfat-commit\] path=" + re.escape(DEST.encode()) +
                        rb"/([0-9/]+\.bin) size=131072 entry_dirty=true durable=true\r?\n", re.I)
    paths = {m[1].decode().lower() for m in marker.finditer(log, start, end)}
    paths.intersection_update(PATHS)
    check(len(paths) >= 2, "insufficient Finder writes during typing")
    return paths


def paste(guest, mouse, store):
    guest.command("mkdir received", expected_status=0)
    guest.enter("/applications/finder.app/finder " + SOURCE.lower())
    time.sleep(4)
    mouse((328, 221), "left-down", "left-up")
    time.sleep(.5)
    guest.key("ctrl-c")
    time.sleep(.5)
    guest.key("ctrl-l")
    time.sleep(.5)
    guest.key("ctrl-a")
    time.sleep(.5)
    guest.enter(DEST.rsplit("/", 1)[0].lower())
    time.sleep(1)
    mouse((407, 302), "left-down", "left-up")
    guest.screenshot("destination")
    if store:
        guest.wait(firefox_store.UNPACK, 900)
    guest.key("ctrl-v")
    time.sleep(.85)
    guest.screenshot("copy")
    mouse((12 if store else 40, 225), "left-down", "left-up")
    time.sleep(.3)


def exercise(guest, mouse, keyboard, address, result, store=False, gimp=False):
    if gimp:
        firefox_gimp.prepare(guest, mouse)
        tid = firefox_store.launch(guest, mouse, open_terminal=False)
        firefox_gimp.begin(guest, mouse, firefox_store.UNPACK)
    else:
        tid = firefox_store.launch(guest, mouse) if store else None
        paste(guest, mouse, store)
    guest.key("ctrl-l")
    time.sleep(.3)
    guest.key("backspace")
    time.sleep(.2)
    start = guest.log.stat().st_size
    keyboard.text(address)
    end = guest.log.stat().st_size
    guest.log.with_name("finder.json").write_text(json.dumps(
        {"window": [start, end], "events": keyboard.events, "installer": int(tid) if tid else None}))
    time.sleep(2)
    guest.screenshot("address")
    guest.key("ctrl-a")
    time.sleep(.5)
    guest.key("ctrl-c")
    time.sleep(1)
    if gimp:
        guest.wait(firefox_gimp.SAVED, 400)
    else:
        guest.wait(re.compile(re.escape((DEST + "/" + PATHS[-1]).encode()) +
                          rb" size=131072 entry_dirty=true durable=true", re.I), 180)
    if tid and not gimp:
        # Either job can finish first. Finder's final marker may already
        # have advanced the serial cursor past the installer exit.
        finished = firefox_store.exit_pattern(tid)
        if not re.search(finished, guest.log.read_bytes()):
            guest.wait(finished, 900)
        print("LXE targets during typing and unpack", firefox_store.verify(
            guest.log.read_bytes(), start, end, tid), flush=True)
    guest.open_terminal()
    guest.enter("/Applications/Notepad.app/Notepad " + result)
    spawn = rb"spawn: '/Applications/Notepad\.app/Notepad' -> T(\d+) "
    tid = re.search(spawn, guest.wait(spawn, 30))[1]
    guest.wait(rb"first_present tid=" + tid + rb" win=\d+ size=760x540", 30)
    time.sleep(1)
    mouse((500, 320), "left-down", "left-up")
    guest.key("ctrl-v")
    time.sleep(1)
    guest.key("ctrl-s")
    time.sleep(1)
    guest.screenshot("saved")
    guest.open_terminal()
    guest.command("sync", expected_status=0)
    if gimp:
        return (start, end)
    return verify_overlap(guest.log.read_bytes(), start, end)


def verify(disk, folder, paths):
    # Check samples at both ends and within the measured typing interval.
    samples = [f"{DEST}/{p}" for p in (PATHS[0], *sorted(paths)[:2], PATHS[-1])]
    block = (folder / "block.bin").read_bytes()
    data = read(disk, samples)
    entries = metadata(disk, samples)
    for path in samples:
        check(data.get(path) == block and entries[path].uid == 1000, f"invalid Finder target {path}")
    print("Finder commits during typing", len(paths), "sampled files", samples)
