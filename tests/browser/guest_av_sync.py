#!/usr/bin/env python3
"""Measure how well picture and sound of a video in Surf belong together.

A synthetic clip shows a white picture and plays a tone for 100 ms,
starting 300 ms into each second. The test reads one pixel of the guest's screen memory and
watches the sound file grow, both against the clock of the host. Screenshots
would hold up the guest, so there are none while the clip plays."""
import argparse
import array
import json
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import re
import socket
import statistics
import subprocess
import sys
import tempfile
from threading import Thread
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from common_base import ROOT, overlay
from linux_gui import boot, check
from qmp_mouse import pointer

RATE = 48000
SECONDS = 12
PIXEL = (700, 300)
# The pointer stays where it clicked, so not on the pixel.
CLICK = (400, 420)
KEYS = {" ": "spc", ".": "dot", "/": "shift-7", ":": "shift-dot", "y": "z"}
PAGE = b"""<!DOCTYPE html><title>Sync</title><body style="margin:0">
<video style="background:#225564" width="960" height="540"><source src="clip.webm" type="video/webm"></video>
<script>const v = document.querySelector("video");
v.onclick = () => v.play(); v.onended = () => console.log("sync-end"); console.log("sync-ready");</script>"""


def make_clip(target):
    # Start on black so the first flash has a measurable rising edge.
    # Integer indices avoid rounding at the edges of later pulses.
    flash = r"between(mod(n\,30)\,9\,11)"
    tone = rf"between(mod(n\,{RATE})\,{3 * RATE // 10}\,{4 * RATE // 10 - 1})"
    subprocess.run([
        "ffmpeg", "-v", "error",
        "-f", "lavfi", "-i", f"color=black:size=480x270:rate=30,drawbox=color=white:t=fill:enable={flash}",
        "-f", "lavfi", "-i", f"aevalsrc=0.5*sin(2*PI*1000*t)*{tone}:s={RATE}",
        "-t", str(SECONDS), "-c:v", "libvpx-vp9", "-threads", "2", "-speed", "6", "-deadline", "realtime",
        "-c:a", "libopus", target], check=True)


def serve(clip):
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            body = {"/": PAGE, "/clip.webm": clip}.get(self.path)
            self.send_response(200 if body else 404)
            self.send_header("Content-Type", "video/webm" if self.path != "/" else "text/html")
            self.send_header("Content-Length", str(len(body or b"")))
            self.end_headers()
            self.wfile.write(body or b"")

        def log_message(self, *_):
            pass

    server = HTTPServer(("127.0.0.1", 0), Handler)
    Thread(target=server.serve_forever, daemon=True).start()
    return server


class Monitor:
    def __init__(self, path):
        self.sock = socket.socket(socket.AF_UNIX)
        self.sock.settimeout(10)
        self.sock.connect(path)
        self.stream = self.sock.makefile("rb")
        self.stream.readline()
        self.send("qmp_capabilities")

    def send(self, name, **args):
        self.sock.sendall(json.dumps({"execute": name, "arguments": args}).encode() + b"\n")
        while True:
            message = json.loads(self.stream.readline())
            check("error" not in message, str(message))
            if "return" in message:
                return message["return"]

    def command(self, line):
        return self.send("human-monitor-command", **{"command-line": line})


def watch(monitor, capture, guest):
    """Brightness of the pixel in both screen pages, and sizes of the sound."""
    screen = int(re.search(r"VGA controller.*?prefetchable memory at (0x[0-9a-f]+)",
                           monitor.command("info pci"), re.S)[1], 16)
    places = [screen + (PIXEL[1] + page * 768) * 4096 + PIXEL[0] * 4 for page in (0, 1)]
    light, sizes = ([], []), []
    end = time.monotonic() + SECONDS + 6
    while time.monotonic() < end and b"sync-end" not in guest.log.read_bytes()[-4000:]:
        for _ in range(100):
            for page, place in enumerate(places):
                value = int(monitor.command(f"xp /1wx {place:#x}").split(":")[1], 16)
                light[page].append((time.monotonic(), value & 0xFF))
            sizes.append((time.monotonic(), capture.stat().st_size))
            time.sleep(.002)
    return light, sizes


def pictures(light):
    """When a white picture came up. It may be in either page of the screen."""
    rises = sorted(b[0] for page in light for a, b in zip(page, page[1:]) if a[1] < 128 <= b[1])
    return [t for before, t in zip([0] + rises, rises) if t - before > .5]


def tones(capture, sizes):
    """When the guest played the first sample of every tone."""
    data = capture.read_bytes()[44:]
    samples = array.array("h", data[:len(data) // 4 * 4])[::2]
    found, quiet = [], RATE
    for at in range(0, len(samples) - 48 + 1, 48):
        if max(map(abs, samples[at:at + 48])) < 1000:
            quiet += 48
            continue
        if quiet > RATE // 2:
            # Only extrapolate back from a write containing the detected
            # millisecond. An earlier size may predate playback altogether.
            offset = 44 + at * 4
            near = [t - (size - offset) / (RATE * 4) for t, size in sizes
                    if 48 * 4 <= size - offset < RATE * 2]
            if near:
                found.append(min(near))
        quiet = 0
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", choices=["current", "clean", "lxe"], default="current")
    parser.add_argument("--surf", type=Path, help="Override the Surf executable in the overlay")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--limit", type=float, default=80, help="Allowed distance in milliseconds")
    parser.add_argument("--trace", type=Path, help="Keep the measured points as JSON")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        args.output = Path(work).resolve()
        args.audio_capture = args.output / "audio.wav"
        make_clip(args.output / "clip.webm")
        disk = args.output / "guest.qcow2"
        overlay(ROOT / args.base, disk, [(args.surf, "/Applications/Surf.app/Surf")] if args.surf else [])
        server = serve((args.output / "clip.webm").read_bytes())
        qmp = str(args.output / "qmp")
        with boot(args, disk, fresh=True, cpus=4, online=True, qmp=qmp) as guest:
            for c in f"/Applications/Surf.app http://10.0.2.2:{server.server_port}/":
                guest.key(KEYS.get(c, "shift-" + c.lower() if c.isupper() else c))
            guest.key("ret")
            guest.wait(rb"sync-ready", 30)
            time.sleep(1)
            with pointer(guest, qmp) as mouse:
                mouse(CLICK, "left-down", "left-up")
            light, sizes = watch(Monitor(qmp), args.audio_capture, guest)
            time.sleep(.5)
        server.shutdown()
        heard = tones(args.audio_capture, sizes)
    if args.trace:
        args.trace.write_text(json.dumps({"light": light, "heard": heard, "sizes": sizes}))
    seen = pictures(light)
    print(f"{len(seen)} pictures, {len(heard)} tones, {len(sizes)} samples of the screen")
    distances = []
    for picture in seen:
        tone = min(heard, key=lambda t: abs(t - picture), default=None)
        if tone is not None and abs(tone - picture) < .45:
            distances.append((picture - tone) * 1000)
    check(len(distances) >= SECONDS - 3, "too few pictures with a tone")
    print("picture after tone in ms:", " ".join(f"{d:.0f}" for d in distances))
    middle = statistics.median(distances)
    print(f"median {middle:.0f} ms, from {min(distances):.0f} to {max(distances):.0f} ms")
    check(abs(middle) <= args.limit, "picture and sound are apart")


if __name__ == "__main__":
    main()
