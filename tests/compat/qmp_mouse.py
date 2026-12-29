"""Issue absolute pointer events on the 1024x768 compatibility desktop."""
from contextlib import contextmanager
import json
import os
import socket
import time

from run import check

SCREEN = tuple(map(int, os.environ.get("GUEST_SCREEN", "1024x768").split("x")))


@contextmanager
def pointer(guest, qmp_path, delay=.13):
    with socket.socket(socket.AF_UNIX) as sock:
        sock.settimeout(10)
        sock.connect(qmp_path)
        with sock.makefile("rb") as stream:
            check("QMP" in json.loads(stream.readline()), "missing QMP greeting")

            def cmd(name, **args):
                sock.sendall(json.dumps({"execute": name, "arguments": args}).encode() + b"\n")
                while True:
                    message = json.loads(stream.readline())
                    check("error" not in message, str(message))
                    if "return" in message:
                        return

            def mouse(*points, together=False):
                """Optionally submit all points in a single QMP input report."""
                batch = []
                for point in points:
                    if point in ("wheel-up", "wheel-down"):
                        events = [{"type": "btn", "data": {"button": point, "down": held}}
                                  for held in (True, False)]
                    elif isinstance(point, str):
                        button, _, action = point.rpartition("-")
                        check(action in ("down", "up"), "invalid pointer action")
                        events = [{"type": "btn", "data": {"button": button or "left",
                                                          "down": action == "down"}}]
                    else:
                        events = [{"type": "abs", "data": {"axis": axis,
                                  "value": round((v + .5) * 32767 / size)}}
                                  for axis, v, size in zip("xy", point, SCREEN)]
                    if together:
                        batch.extend(events)
                        continue
                    cmd("input-send-event", events=events)
                    time.sleep(max(delay, guest.delay * 1.25))

                if batch:
                    cmd("input-send-event", events=batch)
                    time.sleep(max(delay, guest.delay * 1.25))

            cmd("qmp_capabilities")
            yield mouse
