"""Talks to the speech service. The key stays in the header file that curl
reads itself: it is never in this program, its output or a command line."""

import json
import os
import subprocess
import tempfile
import time

HOST = "https://api.elevenlabs.io"
HEADER = os.path.expanduser("~/.config/anyos-voice/elevenlabs.header")


class Refused(Exception):
    pass


def call(path, body=None, form=None, method=None):
    """Bytes of the answer. `body` is sent as JSON, `form` as fields. Only
    five requests run at once, so one that comes too early waits."""
    for pause in (2, 4, 8, 16, 0):
        try:
            return once(path, body, form, method)
        except Refused as e:
            if ": 429 " not in str(e) or not pause:
                raise
            time.sleep(pause)


def once(path, body, form, method):
    with tempfile.TemporaryDirectory() as d:
        out = os.path.join(d, "out")
        cmd = ["curl", "-sS", "--proto", "=https", "--max-time", "300", "-o", out, "-w", "%{http_code}", "-H", "@" + HEADER]
        if method:
            cmd += ["-X", method]
        if body is not None:
            with open(os.path.join(d, "in"), "w") as f:
                json.dump(body, f)
            cmd += ["-H", "Content-Type: application/json", "--data-binary", "@" + f.name]
        for key, value in (form or {}).items():
            cmd += ["-F", f"{key}=@{value[1:]}"] if value.startswith("@") else ["--form-string", f"{key}={value}"]
        code = subprocess.run(cmd + [HOST + path], capture_output=True, text=True)
        data = open(out, "rb").read() if os.path.exists(out) else b""
        if code.returncode or not code.stdout.startswith("2"):
            raise Refused(f"{path}: {code.stdout} {code.stderr.strip()} {data[:400].decode('utf-8', 'replace')}")
        return data


def ask(path, body=None, form=None):
    return json.loads(call(path, body, form))


def spent():
    """Credits used in this month, and how many there are."""
    s = ask("/v1/user/subscription")
    return s["character_count"], s["character_limit"]
