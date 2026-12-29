"""The serial line of a test machine reaches the log complete, and a slow disk
does not hold up the machine. Runs on the host, without a machine."""
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from unittest import mock

import serial_log

LINES = [b"[%d] line of the kernel\r\n" % i for i in range(20000)]


def machine(target, lines):
    """Writes as QEMU does, returns the longest time one write took."""
    longest = 0
    with open(target.removeprefix("file:"), "wb", buffering=0) as line:
        for text in lines:
            begin = time.monotonic()
            line.write(text)
            longest = max(longest, time.monotonic() - begin)
    return longest


def check_marker_times():
    log = b"start\r\nend\n"
    blocks = [(6, 9), (7, 12), (11, 20)]
    assert serial_log.elapsed_ns(log, blocks, 7, 11) == 8
    for start, finish in [(0, 7), (7, 6), (7, 12), (8, 11)]:
        try:
            serial_log.elapsed_ns(log, blocks, start, finish)
        except ValueError as error:
            if start == 8:
                assert "same read" in str(error)
        else:
            raise AssertionError("invalid or indistinguishable markers")


check_marker_times()
with tempfile.TemporaryDirectory() as folder:
    log = Path(folder) / "machine.log"
    log.write_bytes(b"left over from the last start")
    with serial_log.serial_log(log) as target:
        machine(target, LINES[:10000])
        # A machine that starts again goes on in the same log.
        machine(target, LINES[10000:])
        for _ in range(100):
            if log.stat().st_size == sum(map(len, LINES)):
                break
            time.sleep(.05)
        assert log.read_bytes() == b"".join(LINES), "the log can be read while the machine runs"
    assert log.read_bytes() == b"".join(LINES), "all lines in their order"

    timings = []
    before = time.monotonic_ns()
    with serial_log.serial_log(log, timings=timings) as target:
        machine(target, LINES[:2000])
    after = time.monotonic_ns()
    assert timings[-1][0] == log.stat().st_size
    assert all(before <= stamp <= after for _, stamp in timings)
    assert all(a < b and t <= u for (a, t), (b, u) in zip(timings, timings[1:]))

    store = serial_log._store

    class SlowDisk:
        def __init__(self, file):
            self.file = file

        def write(self, data):
            time.sleep(1.5)
            self.file.write(data)

        def flush(self):
            self.file.flush()

    with mock.patch.object(serial_log, "_store",
                           lambda blocks, file, errors: store(blocks, SlowDisk(file), errors)):
        with serial_log.serial_log(log) as target:
            longest = machine(target, LINES[:2000])
    assert longest < 1, f"one write of the machine took {longest * 1000:.0f} ms"
    assert log.read_bytes() == b"".join(LINES[:2000]), "nothing is lost on a slow disk"

    # A test that is ended from outside, on a slow disk: the lines are there.
    program = f"""
import sys, time
sys.path.insert(0, {str(Path(__file__).parent)!r})
import serial_log
class Slow:
    def __init__(self, file): self.file, self.flush = file, file.flush
    def write(self, data): time.sleep(.5); self.file.write(data)
store = serial_log._store
serial_log._store = lambda blocks, file, errors: store(blocks, Slow(file), errors)
with serial_log.serial_log({str(log)!r}) as target:
    line = open(target.removeprefix("file:"), "wb", buffering=0)
    for i in range(2000): line.write(b"[%d] line of the kernel\\r\\n" % i)
    print("written", flush=True)
    while True: time.sleep(.1)  # a signal just before one long sleep would be noticed after it
"""
    with subprocess.Popen([sys.executable, "-c", program], stdout=subprocess.PIPE) as process:
        process.stdout.readline()
        process.send_signal(signal.SIGTERM)
        assert process.wait(20) == 128 + signal.SIGTERM
    assert log.read_bytes() == b"".join(LINES[:2000]), "nothing is lost when the test is ended"

# A log that cannot be written is an error, not a short log.
if Path("/dev/full").exists():
    try:
        with serial_log.serial_log("/dev/full") as target:
            machine(target, LINES[:10])
        raise AssertionError("a full disk went unnoticed")
    except OSError:
        pass
print("serial log: PASS")
