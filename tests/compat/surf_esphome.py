#!/usr/bin/env python3
"""Render an ESPHome V2 page against a synthetic device, never real hardware.

The default uses the public ESPHome V2 bundle; --script can pin a local
copy of that bundle. --events-only independently tests streaming and actions.
Screenshots are checked with Tesseract, which must be installed on the host.
"""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import select
import socket
from pathlib import Path
import subprocess
import sys
from threading import Event, Thread
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "browser"))
from guest_navigation import boot, capture, check, enter, pointer
from common_base import ROOT, overlay


PAGE = ('<!DOCTYPE html><html><head><meta charset=UTF-8><link rel=icon href=data:>'
        '</head><body><esp-app></esp-app><script src="{}"></script></body></html>')
STREAM_PAGE = '''<!DOCTYPE html><html><body><h1 id="title">Waiting</h1>
<table border="1"><tr><th>Name</th><th>State</th><th>Actions</th></tr>
<tr><td>Trigger</td><td></td><td><button id="trigger">Press</button></td></tr>
<tr><td>Feedback</td><td id="feedback">Waiting</td></tr></table>
<script>
document.getElementById('trigger').addEventListener('click', () => {
  console.log('FIXTURE_CLICK');
  fetch('/button/Trigger/press', {method:'POST'});
});
const source = new EventSource('/events');
source.addEventListener('ping', e => document.getElementById('title').textContent = JSON.parse(e.data).title);
source.addEventListener('state', e => {
  const state = JSON.parse(e.data);
  if (state.domain === 'text_sensor') document.getElementById('feedback').textContent = state.state;
});
</script></body></html>'''


def state(domain, name, **extra):
    return {"name_id": f"{domain}/{name}", "id": f"{domain}-{name.lower()}",
            "domain": domain, "name": name, "entity_category": 0, **extra}


class Fixture(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def body(self, data, mime):
        self.send_response(200)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path == "/":
            script = "/www.js" if self.server.script else "https://oi.esphome.io/v2/www.js"
            html = STREAM_PAGE if self.server.events_only else PAGE.format(script)
            self.body(html.encode(), "text/html")
        elif self.path == "/done":
            self.body(b"<h1>Complete</h1>", "text/html")
        elif self.path == "/www.js" and self.server.script:
            self.body(self.server.script, "text/javascript")
        elif self.path == "/events":
            self.send_response(200)
            self.send_header("Access-Control-Allow-Origin", "*")
            self.send_header("Cache-Control", "no-cache")
            self.send_header("Connection", "keep-alive")
            self.send_header("Content-Type", "text/event-stream")
            self.end_headers()
            try:
                self.event("ping", {"title": "Fixture Device", "comment": "", "ota": False,
                                    "log": True, "lang": "en", "uptime": 100})
                self.event("state", state("button", "Trigger"))
                self.event("state", state("text_sensor", "Feedback", value="Starting", state="Starting"))
                time.sleep(2)
                self.event("state", state("text_sensor", "Feedback", value="Ready", state="Ready"))
                sent_pressed = False
                while not self.server.finished.wait(.25):
                    # A graceful TCP half-close can leave writes working for
                    # some time; observe read-side EOF as well as write errors.
                    readable, _, _ = select.select([self.connection], [], [], 0)
                    if readable and not self.connection.recv(1, socket.MSG_PEEK):
                        self.server.disconnected.set()
                        self.close_connection = True
                        return
                    if self.server.pressed.is_set() and not sent_pressed:
                        self.event("state", state("text_sensor", "Feedback", value="Pressed", state="Pressed"))
                        sent_pressed = True
                    else:
                        self.wfile.write(b": fixture heartbeat\n\n")
                        self.wfile.flush()
            except (BrokenPipeError, ConnectionResetError):
                self.server.disconnected.set()
        else:
            self.send_error(404)

    def event(self, kind, data):
        prefix = "retry: 30000\nid: 100000\n" if kind == "ping" else ""
        packet = f"{prefix}event: {kind}\ndata: {json.dumps(data)}\n\n".encode()
        # Separate writes deliberately divide an event in the middle of JSON.
        middle = len(packet) // 2
        self.wfile.write(packet[:middle])
        self.wfile.flush()
        time.sleep(.03)
        self.wfile.write(packet[middle:])
        self.wfile.flush()

    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        self.server.posts.append(self.path)
        if self.path == "/button/Trigger/press":
            self.body(b"", "text/plain")
            self.server.pressed.set()
        else:
            self.send_error(404)


def words(path):
    output = subprocess.check_output(["tesseract", str(path), "stdout", "--psm", "11", "tsv"],
                                     stderr=subprocess.DEVNULL, text=True)
    result = {}
    for row in output.splitlines()[1:]:
        fields = row.split("\t")
        if len(fields) == 12 and fields[11]:
            result[fields[11].lower()] = tuple(map(int, fields[6:10]))
    return result


def await_words(guest, output, required, stem, timeout=45):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        capture(guest, stem)
        recognized = words(output / f"{stem}.png")
        if all(word in recognized for word in required):
            return recognized
        time.sleep(1)
    raise RuntimeError(f"Missing {required} in {output / (stem + '.png')}: {recognized}")


def exercise(args, server):
    base = ROOT / "current"
    files = [(args.surf, "/Applications/Surf.app/Surf")] if args.surf else []
    disk = args.output / "guest.qcow2"
    overlay(base, disk, files)
    qmp = str(args.output / "qmp")
    with boot(args, disk, fresh=True, online=True, standard_user=True, cpus=2, qmp=qmp) as guest, \
            pointer(guest, qmp) as mouse:
        guest.open_terminal()
        enter(guest, f"/Applications/Surf.app http://10.0.2.2:{server.server_port}/")
        found = await_words(guest, args.output, ("fixture", "device", "trigger", "ready", "actions"), "ready")
        check(not server.posts, "unexpected action before click")
        print("PASS title, entity and delayed SSE state shown", flush=True)
        left, _, width, _ = found["actions"]
        _, top, _, height = found["trigger"]
        if args.events_only and "press" in found:
            left, _, width, _ = found["press"]
        mouse((left + min(width // 2, 16), top + height // 2), "left-down", "left-up")
        pressed = server.pressed.wait(10)
        if pressed:
            await_words(guest, args.output, ("pressed",), "pressed")
            check(len(server.posts) == 1, f"unexpected actions: {server.posts}")
            print("PASS fixture receives one action and the streamed response renders", flush=True)
        mouse((410, 73), "left-down", "left-up")
        guest.key("ctrl-a")
        enter(guest, f"http://10.0.2.2:{server.server_port}/done")
        await_words(guest, args.output, ("complete",), "done")
        check(server.disconnected.wait(10), "old document SSE connection remains open after navigation")
        print("PASS navigation closes the old document stream", flush=True)
        check(pressed, f"fixture POST not received: {server.posts}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--surf", type=Path)
    parser.add_argument("--script", type=Path)
    parser.add_argument("--events-only", action="store_true")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
        server.script = args.script.read_bytes() if args.script else None
        server.events_only = args.events_only
        server.posts = []
        server.pressed = Event()
        server.finished = Event()
        server.disconnected = Event()
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            exercise(args, server)
        finally:
            server.pressed.set()
            server.finished.set()
            server.shutdown()
