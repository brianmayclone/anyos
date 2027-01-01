# SPDX-License-Identifier: MIT
"""Run the register model with a live log independent of guest progress."""
import os
from pathlib import Path
import subprocess
import time

TIMEOUT = 10


def _kill(model):
    model.kill()
    model.wait()


def start(command, log_path):
    path = Path(log_path)
    deadline = time.monotonic() + TIMEOUT
    with path.open("xb") as log:
        model = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT,
                                 env=dict(os.environ, PYTHONUNBUFFERED="1"))
    try:
        # A separate file description keeps reads independent of the child's
        # write offset. Never wait for a newline from a stalled process.
        with path.open("rb") as reader:
            while True:
                reader.seek(0)
                first = reader.readline(128)
                if model.poll() is not None:
                    raise RuntimeError(f"model exited during startup ({model.returncode}), see {path}")
                if first == b"ready\n":
                    return model
                if first.endswith(b"\n") or len(first) == 128:
                    raise RuntimeError(f"unexpected model greeting, see {path}")
                if time.monotonic() >= deadline:
                    raise subprocess.TimeoutExpired(command, TIMEOUT)
                time.sleep(.02)
    except BaseException:
        _kill(model)
        raise


def finish(model):
    try:
        status = model.wait(timeout=TIMEOUT)
    except subprocess.TimeoutExpired:
        _kill(model)
        raise
    if status:
        raise subprocess.CalledProcessError(status, model.args)
