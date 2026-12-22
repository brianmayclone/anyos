"""Own a foreground test VM for the lifetime of its launcher."""
from contextlib import contextmanager
import os
from pathlib import Path
import signal
import subprocess
import sys


def _exec_linux(parent, command):
    import ctypes

    # Run after Python's exec, never in preexec_fn. The launcher can have
    # active preview threads holding locks at fork time.
    prctl = ctypes.CDLL(None, use_errno=True).prctl
    prctl.argtypes = [ctypes.c_int] + [ctypes.c_ulong] * 4
    PR_SET_PDEATHSIG = 1
    if prctl(PR_SET_PDEATHSIG, signal.SIGKILL, 0, 0, 0):
        err = ctypes.get_errno()
        raise OSError(err, os.strerror(err))
    # Death before prctl does not deliver a signal. Refuse to start orphaned.
    if os.getppid() != parent:
        raise SystemExit("VM launcher exited before exec")
    # Undo the signal dispositions installed by this Python interpreter.
    for name in ("SIGPIPE", "SIGXFZ", "SIGXFSZ"):
        if hasattr(signal, name):
            signal.signal(getattr(signal, name), signal.SIG_DFL)
    os.execvp(command[0], command)


@contextmanager
def vm_process(command, *, timeout=10):
    """Keep the original PID for the monitor, preview and retention code."""
    if sys.platform == "linux":
        command = [sys.executable, "-I", "-S", str(Path(__file__).resolve()),
                   str(os.getpid()), *command]
    # Popen.__exit__ waits without a deadline, including after TimeoutExpired.
    proc = subprocess.Popen(command)
    try:
        yield proc
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=timeout)


if __name__ == "__main__":
    _exec_linux(int(sys.argv[1]), sys.argv[2:])
