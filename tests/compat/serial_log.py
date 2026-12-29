"""The serial line of a test machine, written to a file without holding it up.

With "-serial file:LOG" the virtual processor itself writes to the file. When
other programs keep the disk of the host busy, one such write can take hundreds
of milliseconds. The guest stands still for that long, often with the lock of
its serial output or of the scheduler held, and looks as if it had hung.

Here QEMU writes into a pipe. One thread empties it into memory, another one
writes the file, so only that thread waits for the disk.
"""
import contextlib
import fcntl
import os
import queue
import select
import signal
import subprocess
import tempfile
import threading
import time
from pathlib import Path

PIPE_BYTES = 1 << 20
# A test sets this to read as slowly as a busy PC. It returns how much to read.
pace = None


def elapsed_ns(log: bytes, timings: list[tuple[int, int]], start_end: int, finish_end: int) -> int:
    """Map two exclusive marker ends in the original byte log to host elapsed time.

    Use match.end() including the line delimiter for complete lines. Two
    markers received in the same read cannot resolve a duration.
    """
    if not 0 < start_end < finish_end <= len(log):
        raise ValueError("invalid serial marker offsets")
    end = last = 0
    begin = finish = None
    for position, stamp in timings:
        if position <= end or stamp < last:
            raise ValueError("invalid serial timing order")
        if end < start_end <= position:
            begin = stamp
        if end < finish_end <= position:
            if end < start_end:
                raise ValueError("serial markers in same read")
            finish = stamp
        end, last = position, stamp
    if end != len(log) or begin is None or finish is None or finish <= begin:
        raise ValueError("missing or indistinguishable serial timestamps")
    return finish - begin


def _receive(pipe, blocks, stop, timings):
    position = 0
    while True:
        ended = stop.is_set()
        if select.select([pipe], [], [], 0 if ended else .1)[0]:
            data = os.read(pipe, pace() if pace else PIPE_BYTES)
            if timings is not None:
                position += len(data)
                timings.append((position, time.monotonic_ns()))
            blocks.put(data)
        elif ended:
            blocks.put(None)
            return


def _store(blocks, file, errors):
    more = True
    while more:
        waiting = [blocks.get()]
        while not blocks.empty():
            waiting.append(blocks.get())
        if waiting[-1] is None:
            more = waiting.pop()
        if errors:
            continue  # keep emptying the pipe, the error is raised at the end
        try:
            file.write(b"".join(waiting))
            file.flush()
        except OSError as error:
            errors.append(error)


def _terminated(number, _frame):
    raise SystemExit(128 + number)


@contextlib.contextmanager
def _complete_on_sigterm():
    """A test that is ended from outside still stores the last lines."""
    if threading.current_thread() is not threading.main_thread() or \
            signal.getsignal(signal.SIGTERM) != signal.SIG_DFL:
        yield
        return
    signal.signal(signal.SIGTERM, _terminated)
    try:
        yield
    finally:
        signal.signal(signal.SIGTERM, signal.SIG_DFL)


@contextlib.contextmanager
def serial_log(log, *, timings=None):
    """Yields the value for "-serial". Leave it only after QEMU has ended.

    An optional empty list receives (byte end offset, host monotonic ns)
    per pipe read. Consume it after the receiver and writer have joined.
    """
    with _complete_on_sigterm(), tempfile.TemporaryDirectory(prefix="anyos-serial-") as folder, \
            open(log, "wb") as file:
        path = Path(folder) / "line"
        os.mkfifo(path, 0o600)
        # Open for both directions: QEMU may come and go, without an end of file.
        pipe = os.open(path, os.O_RDWR | os.O_NONBLOCK)
        blocks, stop, errors = queue.SimpleQueue(), threading.Event(), []
        threads = [threading.Thread(target=_receive, args=(pipe, blocks, stop, timings), daemon=True),
                   threading.Thread(target=_store, args=(blocks, file, errors), daemon=True)]
        try:
            with contextlib.suppress(OSError):  # above the limit of the host
                fcntl.fcntl(pipe, fcntl.F_SETPIPE_SZ, PIPE_BYTES)
            for thread in threads:
                thread.start()
            yield f"file:{path}"
        finally:
            stop.set()
            for thread in threads:
                if thread.ident:
                    thread.join()
            os.close(pipe)
        if errors:
            raise errors[0]


def stage_log_control(root, work, name, detailed):
    """Build the native serial control for one authorized guest test."""
    here = Path(__file__).resolve().parent
    repo = here.parents[1]
    subprocess.run(["clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie", "-mno-red-zone",
                    "-I", repo / "include", f"-DDETAILED={detailed}", "-c", here / "native-log.c",
                    "-o", work / "native.o"], check=True)
    subprocess.run(["ld.lld", "-T", repo / "libs/stdlib/link.ld", "--oformat=binary",
                    work / "native.o", "-o", root / f"System/bin/{name}"], check=True)
