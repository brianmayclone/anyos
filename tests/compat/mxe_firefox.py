#!/usr/bin/env python3
"""Firefox for macOS opens a page of this computer, takes text, runs WebAssembly
with its faults, saves a file, plays a sound, quits and knows its data after the next start. Takes the options
of mxe_app.py; --app is Firefox.app, which is not part of the repository.
The profile is new and the usual sandbox of Firefox stays on."""
import array
import hashlib
import http.server
import math
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import threading
import urllib.parse
import wave
import zlib

PAGE = """<!DOCTYPE html><meta charset=utf-8><title>MXE page</title>
<style>body{margin:0;font:20px sans-serif}textarea{width:100%;height:90vh;font:30px sans-serif}</style>
<textarea autofocus></textarea><a id=file href=/sample.bin download></a><audio id=sound src=/tone.wav></audio>
<script>
const tell = (what, more = '') => fetch(`/tell/${what}?${encodeURIComponent(more)}`);
const visits = +(localStorage.visits || 0) + 1; localStorage.visits = visits;
const text = document.querySelector('textarea'), done = {};
const once = (word, act) => { if (text.value.includes(word) && !done[word]) { done[word] = 1; tell('typed', text.value); act(); } };
text.oninput = () => { once('load', () => file.click()); once('play', () => sound.play().catch(e => tell('silent', e))); };
sound.onended = () => tell('played', sound.currentTime);
onload = () => { tell('visit', visits); wasm(); };
const wasm = async () => {
  const results = [], add = f => { try { results.push(f()); } catch (e) { results.push(e.constructor.name); } };
  try {
    const {instance: {exports: x}} = await WebAssembly.instantiate(Uint8Array.from('WASM'.match(/../g), h => parseInt(h, 16)));
    add(() => x.add(40, 2)); add(() => x.load(0)); add(() => x.load(70000)); add(() => x.load(-16)); add(() => x.trap());
    add(() => x.div(1, 0)); add(() => x.fib(20));
  } catch (e) { results.push(String(e)); }
  tell(results.join() === '42,0,RuntimeError,RuntimeError,RuntimeError,RuntimeError,6765' ? 'wasm' : 'nowasm', results.join());
};
</script>"""

# Functions load(i32), add(i32, i32), trap(), div(i32, i32) and fib(i32), with 64 KB of memory.
WASM = ("0061736d0100000001140460017f017f60027f7f017f60000060017f017e03060500010201030503010001072105046c6f61"
        "640000036164640001047472617000020364697600030366696200040a3b05070020002802000b0700200020016a0b030000"
        "0b0700200020016d0b1d002000410248047e2000ac05200041016b1004200041026b10047c0b0b")
PAGE = PAGE.replace("WASM", WASM)

START = "mxe run /Applications/Firefox.app/Contents/MacOS/firefox -profile /Users/brian/ff http://10.0.2.100/ &"
# The first click makes the page active, whatever Firefox has opened around it.
STEPS = f"""
type "mkdir /Users/brian/ff"
type "cp /Users/Shared/user.js /Users/brian/ff/user.js"
type "{START}"
until TOLD/visit-1 240
until TOLD/wasm-1 30
wait 3
click 500 500
wait 2
text "anyos load"
until TOLD/typed-1 30
wait 25
shot loaded
# The list of downloads has the focus as long as it is open.
click 500 500
wait 1
text " play"
until TOLD/played-1 60
wait 2
shot played
key ctrl-q
wait 4
shot question
key ret
wait 12
shot quit
type "gzip -k /Users/brian/Downloads/sample.bin"
wait 3
type "tail -c 8 /Users/brian/Downloads/sample.bin.gz > /tmp/end"
wait 1
type "xxd /tmp/end"
expect "SUM" 20
type "{START}"
until TOLD/visit-2 240
wait 3
shot again
"""
SETTINGS = "".join(f'user_pref("{name}", {value});\n' for name, value in {
    "browser.preonboarding.enabled": "false", "datareporting.policy.dataSubmissionEnabled": "false",
    "toolkit.telemetry.enabled": "false", "app.update.enabled": "false", "browser.shell.checkDefaultBrowser": "false"}.items())


def tone(path):
    with wave.open(str(path), "wb") as target:
        target.setnchannels(2)
        target.setsampwidth(2)
        target.setframerate(48000)
        target.writeframes(b"".join(struct.pack("<hh", v, v) for v in (int(9000 * math.sin(math.tau * 440 * i / 48000)) for i in range(4 * 48000))))


def heard(path):
    data = path.read_bytes()[44:]
    pcm = array.array("h", data[:len(data) & ~3])[::2]
    start = next((i for i, v in enumerate(pcm) if abs(v) > 500), None)
    if start is None:
        raise SystemExit("no sound")
    # Firefox itself adds a few milliseconds of silence until its decoder is up to
    # speed, mostly in the first quarter of a second. Nothing of the sound is lost.
    begin = pcm[start:start + 24000]
    silent = sum(a == b == c == 0 for a, b, c in zip(begin, begin[1:], begin[2:]))
    print(f"sound: {silent / 48:.0f} ms of silence in the first half second", flush=True)
    part = pcm[start + 24000:start + 24000 + 96000]
    crossings = sum(a < 0 <= b for a, b in zip(part, part[1:]))
    jump = max(abs(a - b) for a, b in zip(part, part[1:]))
    if len(part) < 96000 or abs(crossings / 2 - 440) > 2 or jump > max(part) * .07:
        raise SystemExit(f"wrong sound: {len(part)} frames, {crossings / 2} Hz, largest step {jump} of {max(part)}")
    print("PASS two seconds of 440 Hz without a gap", flush=True)


told = []


class Page(http.server.SimpleHTTPRequestHandler):
    told = None  # A file for each thing the page has told, for the steps.

    def do_GET(self):
        if self.path.startswith("/tell/"):
            told.append(urllib.parse.unquote(self.path[6:]))
            print("page:", told[-1], flush=True)
            word = told[-1].split("?")[0]
            (self.told / f"{word}-{sum(t.startswith(word) for t in told)}").touch()
            self.send_response(204)
            self.end_headers()
        elif self.path == "/":
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(PAGE.encode())))
            self.end_headers()
            self.wfile.write(PAGE.encode())
        else:
            super().do_GET()

    def log_message(self, *_):
        pass


with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    files, sound = folder / "files", Path(os.environ.get("SOUND", folder / "sound.wav"))
    files.mkdir()
    Page.told = folder / "told"
    Page.told.mkdir()
    data = b"".join(hashlib.sha256(b"%d" % i).digest() for i in range(1 << 18))
    (files / "sample.bin").write_bytes(data)
    tone(files / "tone.wav")
    (folder / "user.js").write_text(SETTINGS)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), lambda *a: Page(*a, directory=files))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    (folder / "steps").write_text(STEPS.replace("SUM", " ?".join(f"{b:02x}" for b in struct.pack("<II", zlib.crc32(data), len(data)))).replace("TOLD", str(Page.told)))
    here = Path(__file__).resolve().parent
    relay = f"{sys.executable} {here / 'ftp_files.py'} {server.server_port}"
    status = subprocess.run([sys.executable, here / "mxe_app.py", *sys.argv[1:], "--audio-capture", sound,
                             "--netdev", f"user,id=n0,restrict=on,ipv6=off,guestfwd=tcp:10.0.2.100:80-cmd:{relay}",
                             "--file", f"{folder / 'user.js'}=/Users/Shared/user.js", "--run", "ls /Users/Shared", folder / "steps"],
                            env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/Firefox"}).returncode
    for wanted in ("visit?1", "typed?anyos load", "typed?anyos load play", "played?", "visit?2"):
        if not any(t.startswith(wanted) for t in told):
            raise SystemExit(f"the page never told: {wanted}")
    if not status:
        heard(sound)
        print("PASS text, file, sound, second start", flush=True)
    raise SystemExit(status)
