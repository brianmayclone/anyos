#!/usr/bin/env python3
"""kept_code.py HOST ROOT WORK LOCKIN PROGRAM...: the translation that mxe-host keeps
in a file, with ARM64 test programs of tests/mxe on this computer. This script
gives out the key, as `mxe` does in anyOS. LOCKIN is tests/mxe/lockin.c."""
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

HOST, ROOT, WORK, LOCKIN, *PROGRAMS = (Path(a).resolve() for a in sys.argv[1:])
FOLDER = "Library/Caches/org.anyos.mxe"


class Keys:
    """answer: a key, b"" for a refusal, None for somebody who never answers"""
    def __init__(self, answer, owner=None):
        self.name, self.answer, self.asked = f"@mxe-{owner or os.getpid()}-code", answer, 0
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
            try:
                one.sendall(self.answer)
            except BrokenPipeError:
                pass  # it does not trust this process
            one.close()

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *_):
        os.write(self.wake, b"x")
        self.thread.join()
        for one in (self.socket, *self.held):
            one.close()


def environment(home, keys, **more):
    return {"HOME": str(home), "CFFIXED_USER_HOME": str(home), "PATH": "/usr/bin:/bin", "MXE_ROOT": str(ROOT),
            "MXE_ARCH": "arm64", "MXE_DEBUG": "1", "MXE_CODE": keys.name, **more}


def start(program, home, answer, asked=True, owner=None, **more):
    with Keys(answer, owner) as keys:
        r = subprocess.run([HOST, program], env=environment(home, keys, **more), capture_output=True, text=True, errors="replace", timeout=120, cwd=home)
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
    # Another program has taken the name of an `mxe` that has ended.
    assert start(program, home, key, owner=os.getppid()) is None and not files(home)
    say("takes no key from another process than the named one")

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


def left_behind(kind):
    """What a process still has that has given up its rights."""
    home = WORK / f"lockin-{kind}"
    shutil.rmtree(home, ignore_errors=True)
    home.mkdir(parents=True)
    key = os.urandom(32)
    for turn in "first", "second":
        with Keys(key) as keys, subprocess.Popen([HOST, LOCKIN, kind], env=environment(home, keys), stdin=subprocess.PIPE,
                                                 stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, cwd=home) as process:
            line = process.stdout.readline().split()
            assert line[0] == b"LOCKED" and line[2] == b"0" and keys.asked, line
            place, found, size = Path("/proc") / line[1].decode(), [], 0
            for area in (place / "maps").read_text().splitlines():
                begin, end = (int(x, 16) for x in area.split()[0].split("-"))
                if "r" not in area.split()[1] or "[v" in area:
                    continue
                with open(place / "mem", "rb", buffering=0) as memory:
                    tail = b""
                    for at in range(begin, end, 1 << 24):
                        try:
                            memory.seek(at)
                            data = tail + memory.read(min(1 << 24, end - at))
                        except OSError:
                            break  # without memory behind it
                        size += len(data)
                        # Half of it would make the rest too easy.
                        found += [f"{area[:60]} part {n}" for n in range(0, 32, 8) if key[n:n + 8] in data]
                        tail = data[-31:]
            opened = {}
            for fd in (place / "fd").iterdir():
                if ".code" in (target := os.readlink(fd)):
                    flags = int(re.search(r"flags:\s+(\d+)", (place / "fdinfo" / fd.name).read_text())[1], 8)
                    opened[target[-21:] + " " + fd.name] = flags & os.O_ACCMODE
            process.stdin.write(b"x")
            process.stdin.close()
            assert process.wait(60) == 0
        if kind == "free":  # or the search would prove nothing
            assert found and any(opened.values()), (found, opened)
            print("PASS a process with its rights has the key and writes", flush=True)
            return
        assert size > 1 << 20 and not found, (kind, turn, found)
        assert len(opened) == (turn == "second") and not any(opened.values()), (kind, turn, opened)
    print("PASS lockin", kind, f"no key in {size >> 20} MB, files open: {opened}", flush=True)


left_behind("free")
left_behind("self")
left_behind("child")
for one in PROGRAMS:
    test(one)
print("kept code ok")
