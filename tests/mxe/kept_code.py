#!/usr/bin/env python3
"""kept_code.py HOST ROOT WORK PROGRAM...: the translation that mxe-host keeps
in a file, with ARM64 test programs of tests/mxe on this computer. This script
gives out the key, as `mxe` does in anyOS."""
import os
import re
import select
import shutil
import socket
import struct
import subprocess
import sys
import threading
from pathlib import Path

HOST, ROOT, WORK, *PROGRAMS = (Path(a).resolve() for a in sys.argv[1:])
FOLDER = "Library/Caches/org.anyos.mxe"


class Keys:
    """answer: a key, b"" for a refusal, None for somebody who never answers"""
    count = 0

    def __init__(self, answer):
        Keys.count += 1
        self.name, self.answer, self.asked = f"@mxe-test-{os.getpid()}-{Keys.count}", answer, 0
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.bind("\0" + self.name[1:])
        self.socket.listen(8)
        self.end, self.wake = os.pipe()
        self.held = []
        self.thread = threading.Thread(target=self.run)

    def run(self):
        while self.end not in (ready := select.select([self.socket, self.end], [], [])[0]):
            one, _ = self.socket.accept()
            self.asked += 1
            if self.answer is None:
                self.held.append(one)
                continue
            one.sendall(self.answer)
            one.close()

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *_):
        os.write(self.wake, b"x")
        self.thread.join()
        for one in (self.socket, *self.held):
            one.close()


def start(program, home, answer, asked=True, **more):
    with Keys(answer) as keys:
        env = {"HOME": str(home), "CFFIXED_USER_HOME": str(home), "PATH": "/usr/bin:/bin", "MXE_ROOT": str(ROOT),
               "MXE_ARCH": "arm64", "MXE_DEBUG": "1", "MXE_CODE": keys.name, **more}
        r = subprocess.run([HOST, program], env=env, capture_output=True, text=True, errors="replace", timeout=120, cwd=home)
    text = r.stdout + r.stderr
    assert r.returncode == 0 and " 0 failures" in text, (program, r.returncode, text[-600:])
    assert bool(keys.asked) == asked, (program, keys.asked)
    count = re.search(r"(\d+) pieces of code reused, (\d+) translated", text)
    return tuple(map(int, count.groups())) if count else None


def files(home):
    return sorted((home / FOLDER).glob("*")) if (home / FOLDER).exists() else []


def test(program):
    home = WORK / program.name
    shutil.rmtree(home, ignore_errors=True)
    folder = home / FOLDER
    folder.mkdir(parents=True, mode=0o700)
    key, other = b"k" * 32, b"o" * 32
    say = lambda what: print("PASS", program.name, what, flush=True)

    # What versions before 0.6 have left, and what only looks like it
    outside = home / "outside"
    outside.write_text("stays")
    (folder / "0123456789abcdef.a64").write_bytes(b"old")
    (folder / "fedcba9876543210.a64").symlink_to(outside)
    (folder / "mine.a64").write_bytes(b"other")
    assert start(program, home, b"") is None
    assert [f.name for f in files(home)] == ["mine.a64"] and outside.read_text() == "stays"
    say("old files are removed, and nothing is kept without a key")
    (folder / "mine.a64").unlink()
    assert start(program, home, None) is None and not files(home)
    say("starts when nobody answers")
    assert start(program, home, key, asked=False, MXE_KEEP="0") is None and not files(home)

    first = start(program, home, key)
    [file] = files(home)
    assert first[1] > 100 and file.suffix == ".code" and file.stat().st_mode & 0o777 == 0o600, first
    second = start(program, home, key)
    assert second[0] > first[1] // 2 and second[1] < first[1] // 4, (first, second)
    say(f"takes over its translation: {first} {second}")

    good = file.read_bytes()
    third = start(program, home, other)
    assert third[1] > first[1] // 2, third
    say(f"uses nothing that has another key: {third}")

    # Traps in the code of every block of the first part, with correct digests
    data = bytearray(good)
    _, count, _, _ = struct.unpack_from("<4Q", data, 32)
    entries, bad = 32 + 32 + 32, 0
    sums, code = entries + count * 32, entries + count * 64
    import hashlib
    for i in range(count):
        _, at, guest, native, fixes, _ = struct.unpack_from("<QQIIII", data, entries + i * 32)
        begin = code + at + (guest + 7 & ~7) + fixes * 16
        end = begin + native + 7 & ~7
        data[begin:begin + 2] = b"\x0f\x0b"
        data[sums + i * 32:sums + i * 32 + 32] = hashlib.blake2b(data[code + at:end], digest_size=32).digest()
        bad += 1
    for what, content in {"forged": bytes(data), "cut off": good[:len(good) * 2 // 3], "empty": b"",
                          "with a hole": good[:len(good) // 2] + bytes(8192) + good[len(good) // 2 + 8192:],
                          "of other content": os.urandom(100_000)}.items():
        file.write_bytes(content)
        start(program, home, key)
        after = start(program, home, key)
        assert after[0] > first[1] // 2, (what, after)
        say(f"a file that is {what} does no harm, and the next start repairs it")

    # Somebody has put something else in its place
    file.unlink()
    file.symlink_to(outside)
    start(program, home, key)
    assert outside.read_text() == "stays" and file.is_symlink()
    file.unlink()
    os.mkfifo(file)
    start(program, home, key)
    file.unlink()
    say("a link or a pipe in place of the file is not used")


for one in PROGRAMS:
    test(one)
print("kept code ok")
