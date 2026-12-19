#!/usr/bin/env python3
"""Verify native WebM playback in Surf with a synthetic clip and AC97 capture."""
import argparse
import array
from contextlib import contextmanager, nullcontext
from http.server import BaseHTTPRequestHandler, HTTPServer
from threading import Thread
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import wave

from PIL import Image, ImageChops

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from common_base import ROOT, overlay
from linux_gui import boot, check
from qmp_mouse import pointer


def stage(args):
    target = args.output / "media.webm"
    command = ["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=480x270:rate=30",
               "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "6",
               "-c:v", "libvpx-vp9", "-threads", "2", "-speed", "6", "-deadline", "realtime"]
    if args.mse:
        command += ["-an", args.output / "video.webm", "-t", "6", "-vn",
                    "-c:a", "libopus", args.output / "audio.webm"]
    else:
        command += ["-c:a", "libopus", target]
    subprocess.run(command, check=True)
    disk = args.output / "guest.qcow2"
    files = [] if args.embedded else [(target, "/System/media.webm")]
    if args.surf:
        files.append((args.surf, "/Applications/Surf.app/Surf"))
    overlay(ROOT / args.base, disk, files)
    return disk


def check_audio(path, seek):
    with wave.open(str(path), "rb") as wav:
        check(wav.getparams()[:3] == (2, 2, 48000), "expected 48 kHz stereo S16")
        samples = array.array("h", wav.readframes(wav.getnframes()))[::2]
    # Remove silence due to AC97 startup and shutdown only.
    active = [i for i in range(0, len(samples), 480) if max(map(abs, samples[i:i+480])) > 100]
    if seek:
        gaps = [b - a for a, b in zip(active, active[1:]) if b - a > 480]
        # AC97 halts DMA after draining its last descriptor. QEMU's WAV
        # backend omits the stopped interval, so measure it live below.
        check(len(gaps) <= 1, "extra dropout around seek")
        check(390 <= len(active) <= 440, "seek audio duration mismatch")
        tone = array.array("h")
        for i in active:
            tone.extend(samples[i:i+480])
    else:
        check(active and 595 <= len(active) <= 605, "tone duration mismatch")
        check(active[-1] - active[0] == 480 * (len(active) - 1), "audio dropout >= 10 ms")
        tone = samples[active[0]:active[-1] + 480]
    hz = sum(x < 0 <= y for x, y in zip(tone, tone[1:])) * 48000 / len(tone)
    check(abs(hz - 440) < 3, f"unexpected frequency {hz:.2f} Hz")
    print(f"AC97 {hz:.2f} Hz over {len(tone)/48000:.3f} s")


@contextmanager
def serve_clip(clip, javascript, mse, late_end, seek):
    tracks = {}
    if mse:
        for name in ["audio", "video"]:
            target = clip.with_name(name + ".webm")
            tracks["/" + target.name] = (name + "/webm", target.read_bytes())

    # Only the generated clip and its HTML wrapper are served.
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path == "/":
                body = (b'<!DOCTYPE html><title>Embedded video</title><h2>Click to play</h2>'
                        b'<video style="background:#225564" width="864" height="486" controls>'
                        b'<source src="media.webm" type="video/webm"></video>')
                if javascript:
                    body = body.replace(b" controls>", b">") + b"""<script>
                    const v = document.querySelector("video");
                    v.addEventListener("click", () => {
                        v.play().then(() => console.log("clip-start", v.paused));
                    });
                    v.addEventListener("timeupdate", () => console.log("clip-time", v.currentTime));
                    v.addEventListener("ended", () => console.log("clip-end", v.paused, v.currentTime));
                    console.log("clip-ready", v.canPlayType("video/webm"));
                    </script>"""
                if mse:
                    body = body.replace(b'<source src="media.webm" type="video/webm">', b'')
                    body = body.replace(b'v.play()', b'v.src = URL.createObjectURL(ms); v.play()')
                    body += b"""<script>
                    const ms = new MediaSource();
                    let completed = 0;
                    function load(type, url) {
                        const b = ms.addSourceBuffer(type);
                        fetch(url).then(r => r.arrayBuffer()).then(buf => {
                            const data = new Uint8Array(buf);
                            let offset = 0;
                            function next() {
                                if (offset >= data.length) {
                                    if (++completed === 2) ms.endOfStream();
                                    return;
                                }
                                const part = data.subarray(offset, offset + 32768);
                                offset += part.length;
                                b.appendBuffer(part);
                            }
                            b.addEventListener('updateend', next);
                            next();
                        });
                    }
                    ms.addEventListener("sourceopen", () => {
                        URL.revokeObjectURL(v.src);
                        load('video/webm; codecs="vp9"', '/video.webm');
                        load('audio/webm; codecs="opus"', '/audio.webm');
                    });
                    </script>"""
                    if late_end:
                        body = body.replace(b"if (++completed === 2) ms.endOfStream();", b"""
                            if (++completed === 2) {
                                v.addEventListener("timeupdate", () => {
                                    if (v.currentTime > 0 && ms.readyState === "open") {
                                        console.log("clip-before-end", v.currentTime);
                                        ms.endOfStream();
                                    }
                                });
                            }""")
                if seek:
                    body += b"""<script>
                    let requested = false;
                    v.addEventListener("timeupdate", () => {
                        if (!requested && v.currentTime >= 1) {
                            requested = true;
                            v.pause();
                        }
                    });
                    v.addEventListener("pause", () => {
                        console.log("clip-paused", v.paused, v.currentTime);
                        v.currentTime = 3;
                    });
                    v.addEventListener("seeked", () => {
                        console.log("clip-seeked", v.paused, v.currentTime);
                        setTimeout(() => console.log("clip-still", v.paused, v.currentTime), 200);
                        setTimeout(() => console.log("clip-still-end", v.paused, v.currentTime), 500);
                        setTimeout(() => v.play().then(() => console.log("clip-resumed", v.paused)), 800);
                    });
                    </script>"""
                mime = "text/html"
            elif self.path in tracks:
                mime, body = tracks[self.path]
            elif not mse and self.path == "/media.webm":
                body = clip.read_bytes()
                mime = "video/webm"
            else:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Type", mime)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    with HTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            yield f"http://10.0.2.2:{server.server_port}/"
        finally:
            server.shutdown()
            thread.join()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", choices=["current", "clean", "lxe"], default="current")
    parser.add_argument("--surf", type=Path, help="Override the Surf executable in the overlay")
    parser.add_argument("--javascript", action="store_true", help="Drive the embedded video from JS")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--embedded", action="store_true",
                        help="Click a video in a page served over QEMU user networking")
    parser.add_argument("--mse", action="store_true", help="Append separate VP9 and Opus buffers")
    parser.add_argument("--late-end", action="store_true",
                        help="Keep MediaSource open until the first advancing timeupdate")
    parser.add_argument("--seek", action="store_true", help="Pause at 1s, seek to 3s and resume")
    args = parser.parse_args()
    args.mse |= args.late_end or args.seek
    args.javascript |= args.mse
    args.embedded |= args.javascript
    with tempfile.TemporaryDirectory() as work:
        args.output = Path(work).resolve()
        args.audio_capture = args.output / "audio.wav"
        disk = stage(args)
        qmp = str(args.output / "qmp") if args.embedded else None
        origin = (serve_clip(args.output / "media.webm", args.javascript, args.mse, args.late_end, args.seek) if args.embedded
                  else nullcontext("file:///System/media.webm"))
        with origin as url, boot(args, disk, fresh=True, cpus=2, online=args.embedded, qmp=qmp) as guest:
            keys = {" ": "spc", ".": "dot", "/": "shift-7", ":": "shift-dot", "y": "z"}
            for c in "/Applications/Surf.app " + url:
                guest.key(keys.get(c, "shift-" + c.lower() if c.isupper() else c))
            guest.key("ret")
            if args.embedded:
                guest.wait(rb"clip-ready maybe" if args.javascript else rb"mark_interactive_no_blocking_scripts", 30)
                guest.screenshot("ready")
                with pointer(guest, qmp) as mouse:
                    mouse((400, 400), "left-down", "left-up")
            if args.seek:
                guest.wait(rb"clip-still true 3", 15)
                offset = args.audio_capture.stat().st_size
                guest.wait(rb"clip-still-end true 3", 5)
                with args.audio_capture.open("rb") as capture:
                    capture.seek(offset)
                    samples = array.array("h", capture.read())
                check(max(map(abs, samples), default=0) <= 100, "non-silent output during pause")
                print("Verified paused timeline and AC97 output over a 300 ms interval")
            for n in range(2):
                time.sleep(1.2)
                guest.screenshot(str(n))
            pattern = (rb"\[surf-media\] ended presented=(\d+) dropped=(\d+) ms=(\d+) "
                       rb"pcm_frames=(\d+) max_gap_ms=(\d+)\s")
            match = re.search(pattern, guest.wait(pattern, 30))
            if args.javascript:
                guest.wait(rb"clip-end true 6", 5)
                log = guest.log.read_bytes()
                check(b"clip-start false" in log and b"clip-time " in log, "missing playback events")
                if args.seek:
                    check(b"clip-paused true 1" in log and b"clip-seeked true 3" in log
                          and b"clip-resumed false" in log, "pause/seek/resume failed")
                if args.late_end:
                    check(b"clip-before-end " in log, "playback did not advance before endOfStream")
            time.sleep(.5)
        print(match[0].decode().strip())
        shown, dropped, duration, frames, gap = map(int, match.groups())
        check(5900 <= duration <= 6100, "playback duration mismatch")
        if args.seek:
            check(117 <= shown <= 132 and 187200 <= frames <= 211200, "seek did not skip 2 seconds")
            check(dropped <= 2 and gap <= 100, "stutter outside seek")
        else:
            check(shown + dropped == 180 and dropped <= 2 and gap <= 100, "video stutter")
            check(frames == 288000, "audio frame count mismatch")
        a, b = [Image.open(args.output / f"verify-{n}.png").convert("RGB") for n in range(2)]
        diff = ImageChops.difference(a, b).convert("L").histogram()
        check(sum(diff[30:]) > 2000, "no visible motion")
        check_audio(args.audio_capture, args.seek)


if __name__ == "__main__":
    main()
