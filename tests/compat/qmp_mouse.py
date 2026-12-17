"""Issue absolute pointer events on the 1024x768 compatibility desktop."""
from contextlib import contextmanager
import json
import socket
import time

from run import check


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

            def mouse(*points):
                for point in points:
                    if isinstance(point, str):
                        events = [{"type": "btn", "data": {"button": "left", "down": point == "down"}}]
                    else:
                        events = [{"type": "abs", "data": {"axis": axis,
                                  "value": round((v + .5) * 32767 / size)}}
                                  for axis, v, size in zip("xy", point, (1024, 768))]
                    cmd("input-send-event", events=events)
                    time.sleep(max(delay, guest.delay * 1.25))

            cmd("qmp_capabilities")
            yield mouse
