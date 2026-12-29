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
    if args.indexed_mp4:
        command = command[:command.index("-c:v")] + [
            "-c:v", "libx264", "-threads", "2", "-preset", "ultrafast", "-g", "30",
            "-bf", "0", "-movflags", "+empty_moov+default_base_moof+frag_keyframe+global_sidx+skip_trailer",
            "-an", args.output / "video.mp4", "-t", "6", "-vn", "-cluster_time_limit", "700",
            "-c:a", "libopus", args.output / "audio.webm"]
    elif args.mse:
        clusters = ["-cluster_time_limit", "700"] if args.progressive else []
        command += ["-an", *clusters, args.output / "video.webm", "-t", "6", "-vn", *clusters,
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


def check_buffer_holds(log, indexed_mp4):
    tracks = {b"/audio.webm", b"/video.mp4" if indexed_mp4 else b"/video.webm"}
    holds = re.findall(rb"clip-held (\S+) (\S+) (\S+)", log)
    check(len(holds) == 2 and {track for _, _, track in holds} == tracks,
          "expected one buffering check per track")
    for start, end, track in holds:
        check(re.fullmatch(rb"\d+(?:\.\d+)?", start) and 2 < float(start) < 4 and start == end,
              f"invalid buffering clock for {track.decode('ascii')}: {start!r} to {end!r}")


def check_pause_audio(samples):
    # Allow for capture buffering by collecting 400 ms for a 300 ms minimum.
    frames, partial = divmod(len(samples), 2)
    check(not partial, "incomplete AC97 stereo frame during pause")
    check(frames >= 14_400, f"short AC97 pause capture: {frames} frames, need 14400 at 48 kHz")
    peak = max(map(abs, samples))
    print(f"Pause check: {frames} AC97 stereo frames, peak {peak}")
    check(peak <= 100, "non-silent output during pause")


def check_audio(path, seek, stall, volume, silent_autoplay, loop=False):
    with wave.open(str(path), "rb") as wav:
        check(wav.getparams()[:3] == (2, 2, 48000), "expected 48 kHz stereo S16")
        samples = array.array("h", wav.readframes(wav.getnframes()))
    if silent_autoplay:
        frames, partial = divmod(len(samples), 2)
        check(not partial and frames >= 5.9 * 48000, "missing muted PCM packets")
        peak = max(map(abs, samples))
        print(f"Muted AC97 capture: {frames} stereo frames, peak {peak}")
        check(peak <= 100, "script unmuted autoplay without a click")
        return
    samples = samples[::2]
    # Remove silence due to AC97 startup and shutdown only.
    active = [i for i in range(0, len(samples), 480) if max(map(abs, samples[i:i+480])) > 100]
    if volume:
        # Measure well inside each plateau so the JS update interval and
        # prequeued device buffer do not affect the amplitude comparison.
        check(len(samples) >= 5.9 * 48000, "missing muted PCM packets")
        def peak(second):
            end = (second - 6) * 48000
            return max(map(abs, samples[end + 24000:end + 36000]))
        levels = [peak(i) for i in range(6)]
        print("AC97 peaks", levels)
        check(levels[0] < 10 and levels[3] < 10, "muted video was audible")
        check(levels[1] > 100 and .46 < levels[2] / levels[1] < .54, "wrong half-volume level")
        check(all(.9 < a / levels[1] < 1.1 for a in levels[4:]), "failed to restore volume")
        tone = samples[-72000:-24000]
    elif seek or stall or loop:
        gaps = [b - a for a, b in zip(active, active[1:]) if b - a > 480]
        # AC97 halts DMA after draining its last descriptor. QEMU's WAV
        # backend omits the stopped interval, so measure it live below.
        check(len(gaps) <= 1, f"extra dropout around intentional pause, gap samples {gaps[:8]}")
        if loop:
            check(1195 <= len(active) <= 1205, "loop audio duration mismatch")
        elif seek:
            check(390 <= len(active) <= 440, "seek audio duration mismatch")
        else:
            check(595 <= len(active) <= 605, "tone duration mismatch after buffering")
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
def serve_clip(clip, javascript, mse, late_end, seek, progressive, stall, volume, silent_autoplay, page_fullscreen, blob, loop=False, indexed_mp4=False,
               retry_play=False):
    tracks = {}
    if mse:
        for name in ["audio", "video"]:
            container = "mp4" if indexed_mp4 and name == "video" else "webm"
            target = clip.with_name(name + "." + container)
            tracks["/" + target.name] = (name + "/" + container, target.read_bytes())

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
                    console.log("clip-empty", v.readyState === v.HAVE_NOTHING,
                                v.networkState === HTMLMediaElement.NETWORK_EMPTY, Number.isNaN(v.duration));
                    let starts = 0;
                    const readiness = [];
                    for (const stage of ["loadedmetadata","loadeddata","canplay"]) {
                        v.addEventListener(stage, () => readiness.push(stage));
                    }
                    v.addEventListener("playing", () => {
                        starts++;
                        console.log("clip-loaded", readiness.join(","), v.readyState >= v.HAVE_CURRENT_DATA);
                        console.log("clip-source", v.currentSrc.startsWith("blob:") ?
                            v.currentSrc === v.src : v.currentSrc === location.origin + "/media.webm");
                    });
                    v.addEventListener("click", () => {
                        console.log("clip-click", v.paused, v.currentTime, starts);
                        v.play().then(() => console.log("clip-start", v.paused));
                    });
                    v.addEventListener("timeupdate", () => {
                        console.log("clip-time", v.currentTime, v.duration);
                        if (Number.isFinite(v.duration) && v.currentTime > v.duration)
                            console.log("clip-past-end", v.currentTime, v.duration);
                    });
                    v.addEventListener("ended", () => {
                        const q = v.getVideoPlaybackQuality();
                        console.log("clip-frames", v.videoWidth, v.videoHeight,
                                    q.totalVideoFrames, q.droppedVideoFrames);
                        console.log("clip-end", v.paused, v.currentTime, v.duration,
                                    Number.isFinite(v.duration) && v.currentTime <= v.duration);
                    });
                    console.log("clip-ready", v.canPlayType("video/webm"));
                    </script>"""
                if loop:
                    body = body.replace(b"<video ", b"<video loop ") + b"""<script>
                    v.addEventListener("seeking", () => console.log("clip-loop", v.seeking, v.ended, v.paused));
                    v.addEventListener("seeked", () => {
                        v.loop = false;
                        console.log("clip-restart", v.seeking, v.paused, v.hasAttribute("loop"));
                    });
                    </script>"""
                if mse:
                    body = body.replace(b'<source src="media.webm" type="video/webm">', b'')
                    body = body.replace(b'v.play()', b'v.src = URL.createObjectURL(ms); v.play()')
                    body += b"""<script>
                    const failing = document.createElement("video");
                    const bad = new MediaSource();
                    bad.onsourceopen = () => {
                        bad.addSourceBuffer('video/webm; codecs="vp9"');
                        bad.endOfStream("network");
                    };
                    failing.onerror = () => console.log("clip-error", failing.error.code,
                        failing.networkState, failing.readyState, failing.paused);
                    failing.src = URL.createObjectURL(bad);
                    const ms = new MediaSource();
                    const all = ms.sourceBuffers, active = ms.activeSourceBuffers;
                    let added = 0, activated = 0;
                    all.addEventListener("addsourcebuffer", () => added++);
                    active.addEventListener("addsourcebuffer", () => activated++);
                    v.addEventListener("ended", () => {
                        console.log("clip-buffers", all === ms.sourceBuffers,
                            active === ms.activeSourceBuffers, all.length, active.length, added, activated);
                    });
                    v.addEventListener("ended", () => {
                        const previous = v.currentSrc;
                        const events = [];
                        for (const name of ["abort", "emptied", "timeupdate"]) {
                            v.addEventListener(name, () => {
                                events.push(name);
                                if (name === "timeupdate") {
                                    console.log("clip-reset", events.join(","), v.networkState, ms.readyState,
                                        all.length, active.length, v.currentSrc === previous);
                                }
                            });
                        }
                        v.removeAttribute("src");
                        v.load();
                        console.log("clip-unload", v.readyState, v.networkState, v.paused, v.currentTime,
                            v.videoWidth, v.videoHeight, Number.isNaN(v.duration), v.error === null);
                    });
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
                    if indexed_mp4:
                        body = body.replace(b'video/webm; codecs="vp9"', b'video/mp4; codecs="avc1.42C01E"')
                        body = body.replace(b"/video.webm", b"/video.mp4")
                        # Exercise the byte offset on every subsequent MP4 chunk.
                        body = body.replace(b"b.appendBuffer(part);", b"""
                            b.appendBuffer(url === "/video.mp4" ?
                                new DataView(part.buffer, part.byteOffset, part.byteLength) : part);
                        """)
                    if blob:
                        body = body.replace(b"r => r.arrayBuffer()", b"""r => r.blob().then(file => {
                            if (!(file instanceof Blob) || !file.size) throw Error("missing binary Blob");
                            const half = Math.floor(file.size / 2);
                            return new Blob([file.slice(0, half), file.slice(half)]).arrayBuffer();
                        })""")
                    if progressive:
                        body = body.replace(b"r => r.arrayBuffer()", b"""r => {
                            const reader = r.body.getReader();
                            const chunks = [];
                            let size = 0;
                            function collect(chunk) {
                                if (!chunk.done) {
                                    chunks.push(chunk.value);
                                    size += chunk.value.length;
                                    return reader.read().then(collect);
                                }
                                console.log("clip-reader", url, r.bodyUsed, chunk.done);
                                if (chunks.length === 1 && chunks[0].byteOffset === 0 &&
                                    chunks[0].buffer.byteLength === size) return chunks[0].buffer;
                                const joined = new Uint8Array(size);
                                let pos = 0;
                                for (const part of chunks) {
                                    joined.set(part, pos);
                                    pos += part.length;
                                }
                                return joined.buffer;
                            }
                            return reader.read().then(collect);
                        }""")
                        release = b"releaseTail();" if not stall else b"""
                                setTimeout(() => {
                                    const held = v.currentTime;
                                    setTimeout(() => {
                                        console.log("clip-held", held, v.currentTime, url);
                                        releaseTail();
                                    }, 300);
                                }, 3700);
                        """
                        body = body.replace(b"let offset = 0;", b"""
                            let offset = 0;
                            let limit = Math.floor(data.length * 0.8);
                            let pending = true;
                            function releaseTail() {
                                console.log("clip-prefix", url, offset, data.length);
                                limit = data.length;
                                if (!b.updating) next();
                            }
                            v.addEventListener("timeupdate", () => {
                                if (!pending || v.currentTime <= 0) return;
                                pending = false;
                                console.log("clip-range", b.buffered.end(0),
                                            v.buffered.end(0), v.seekable.end(0));
                                """ + release + b"""
                            });
                        """).replace(b"const part = data.subarray(offset, offset + 32768);", b"""
                            if (offset >= limit) return;
                            const part = data.subarray(offset, Math.min(limit, offset + 32768));
                        """)
                    if late_end:
                        body = body.replace(b"if (++completed === 2) ms.endOfStream();", b"""
                            if (++completed === 2) {
                                v.addEventListener("timeupdate", () => {
                                    if (v.currentTime > 0 && ms.readyState === "open") {
                                        console.log("clip-before-end", v.currentTime, v.buffered.end(0));
                                        ms.endOfStream();
                                    }
                                });
                            }""")
                if volume:
                    body += b"""<script>
                    v.muted = true;
                    v.addEventListener("timeupdate", () => {
                        v.muted = v.currentTime < 1 || (v.currentTime >= 3 && v.currentTime < 4);
                        v.volume = v.currentTime >= 2 && v.currentTime < 4 ? 0.5 : 1;
                    });
                    </script>"""
                if page_fullscreen:
                    body = body.replace(b'v.addEventListener("click", () => {', b"""
                        v.requestFullscreen().catch(e => console.log("clip-denied", e.name));
                        v.addEventListener("fullscreenchange", () =>
                            console.log("clip-full", document.fullscreenElement === v));
                        v.addEventListener("click", () => {
                            if (!v.paused) {
                                v.requestFullscreen().then(() => console.log("clip-entered"));
                                return;
                            }
                    """)
                if retry_play:
                    body += b"""<script>
                    v.addEventListener("error", () => console.log("clip-media-error"));
                    v.play().then(() => console.log("clip-unexpected-start"), e =>
                        console.log("clip-blocked", e.name, v.paused, v.error === null, v.currentTime));
                    </script>"""
                if silent_autoplay:
                    body += b"""<script>
                    v.muted = true;
                    v.play().then(() => {
                        console.log("clip-start", v.paused);
                        v.muted = false;
                    });
                    </script>"""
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
                        setTimeout(() => console.log("clip-still-end", v.paused, v.currentTime), 600);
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


def check_fullscreen(args):
    full, restored, resized = [
        Image.open(args.output / f"verify-{name}.png").convert("RGB")
        for name in ("fullscreen", "windowed", "resized")]
    # The 16:9 test pattern fills the width of the 4:3 screen.
    for y in (40, 720):
        check(max(full.crop((0, y, 1024, y + 1)).convert("L").getextrema()) < 12,
              "expected black fullscreen letterboxing")
    for x in (24, 1000):
        check(max(full.getpixel((x, 250))) > 180, "video did not reach screen edge")
    check(restored.getpixel((888, 250))[1] > 170, "video missing after Escape")
    check(ImageChops.difference(restored, resized).crop((878, 66, 951, 104)).getbbox(),
          "resize after fullscreen did not move the browser border")


def check_motion(args):
    shots = ("fullscreen", "fullscreen-later") if args.fullscreen else (0, 1)
    a, b = [Image.open(args.output / f"verify-{n}.png").convert("RGB") for n in shots]
    diff = ImageChops.difference(a, b).convert("L").histogram()
    check(sum(diff[30:]) > 2000, "no visible motion")


def check_quality(args, match, pause_samples=None):
    """Report independent failures together once the guest capture is complete."""
    failures = []

    def require(ok, message):
        if not ok:
            failures.append(message)

    shown, dropped, duration, frames, gap = map(int, match.groups())
    require(5900 <= duration <= 6100, "playback duration mismatch")
    if args.seek:
        require(117 <= shown <= 132 and 187200 <= frames <= 211200, "seek did not skip 2 seconds")
        require(dropped <= 2 and gap <= 100, "stutter outside seek")
    else:
        require(shown + dropped == (360 if args.loop else 180) and dropped <= 2, "video frame loss")
        if args.stall:
            # The page withholds the data for at least 300 ms.
            require(300 <= gap <= 2200, "expected one buffering pause")
        else:
            require(gap <= 100, "video stutter")
        require(frames == (576000 if args.loop else 288000), "audio frame count mismatch")

    for name, verify in [
        ("fullscreen", check_fullscreen if args.fullscreen else None),
        ("motion", check_motion),
        ("AC97 pause", (lambda _: check_pause_audio(pause_samples)) if args.seek else None),
        ("AC97", lambda opts: check_audio(opts.audio_capture, opts.seek, opts.stall,
                                          opts.volume, opts.silent_autoplay, opts.loop)),
    ]:
        if verify is None:
            continue
        try:
            verify(args)
        except (RuntimeError, OSError, EOFError, wave.Error) as error:
            failures.append(f"{name}: {error}")
        else:
            print(f"{name} passed")
    check(not failures, "; ".join(failures))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", choices=["current", "clean", "lxe"], default="current")
    parser.add_argument("--surf", type=Path, help="Override the Surf executable in the overlay")
    parser.add_argument("--javascript", action="store_true", help="Drive the embedded video from JS")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--embedded", action="store_true",
                        help="Click a video in a page served over QEMU user networking")
    parser.add_argument("--fullscreen", action="store_true", help="Exercise F11 and Escape during playback")
    parser.add_argument("--blob", action="store_true", help="Append tracks after a binary Blob round-trip")
    parser.add_argument("--mse", action="store_true", help="Append separate VP9 and Opus buffers")
    parser.add_argument("--progressive", action="store_true",
                        help="Withhold the last 20 percent of each track until playback advances")
    parser.add_argument("--stall", action="store_true",
                        help="Delay both tails until the playback clock runs out of buffered data")
    parser.add_argument("--late-end", action="store_true",
                        help="Keep MediaSource open until the first advancing timeupdate")
    parser.add_argument("--seek", action="store_true", help="Pause at 1s, seek to 3s and resume")
    parser.add_argument("--volume", action="store_true", help="Verify live mute and gain on AC97")
    parser.add_argument("--silent-autoplay", action="store_true",
                        help="Ensure a script cannot unmute a playing clip without a user click")
    parser.add_argument("--page-fullscreen", action="store_true",
                        help="Enter an already playing video through a trusted DOM click")
    parser.add_argument("--loop", action="store_true", help="Repeat once, disable loop in seeked and verify both passes")
    parser.add_argument("--indexed-mp4", action="store_true",
                        help="Play indexed fragmented H.264 with a WebM Opus track before appending the final bytes")
    parser.add_argument("--retry-play", action="store_true",
                        help="Check that a denied audible play can be retried on click")
    args = parser.parse_args()
    args.progressive |= args.indexed_mp4
    if args.loop:
        if any((args.volume, args.seek, args.silent_autoplay, args.progressive, args.stall, args.blob,
                args.mse, args.late_end, args.fullscreen, args.page_fullscreen)):
            parser.error("--loop requires the ordinary embedded clip")
        args.javascript = True
    if args.blob and (args.progressive or args.stall):
        parser.error("--blob reads complete responses")
    args.mse |= args.blob
    args.fullscreen |= args.page_fullscreen
    if args.silent_autoplay and any((args.volume, args.fullscreen, args.seek, args.stall,
                                     args.mse, args.late_end, args.progressive)):
        parser.error("--silent-autoplay is a separate embedded-player check")
    if args.volume and (args.seek or args.stall):
        parser.error("--volume requires an uninterrupted playback clock")
    if args.stall and args.seek:
        parser.error("--stall and --seek measure separate interruptions")
    args.progressive |= args.stall
    args.mse |= args.late_end or args.seek or args.progressive
    if args.retry_play and (args.mse or args.silent_autoplay or args.fullscreen or args.volume or args.loop):
        parser.error("--retry-play requires the ordinary embedded clip")
    args.javascript |= args.retry_play or args.mse or args.fullscreen or args.volume or args.silent_autoplay
    args.embedded |= args.javascript
    with tempfile.TemporaryDirectory() as work:
        args.output = Path(work).resolve()
        args.audio_capture = args.output / "audio.wav"
        disk = stage(args)
        qmp = str(args.output / "qmp") if args.embedded else None
        origin = (serve_clip(args.output / "media.webm", args.javascript, args.mse, args.late_end,
                             args.seek, args.progressive, args.stall, args.volume, args.silent_autoplay,
                             args.page_fullscreen, args.blob, args.loop, args.indexed_mp4, args.retry_play)
                  if args.embedded else nullcontext("file:///System/media.webm"))
        with origin as url, boot(args, disk, fresh=True, cpus=2, online=args.embedded, qmp=qmp) as guest:
            keys = {" ": "spc", ".": "dot", "/": "shift-7", ":": "shift-dot", "y": "z"}
            for c in "/Applications/Surf.app " + url:
                guest.key(keys.get(c, "shift-" + c.lower() if c.isupper() else c))
            guest.key("ret")
            if args.embedded:
                guest.wait(rb"clip-ready maybe" if args.javascript else rb"mark_interactive_no_blocking_scripts", 30)
                if args.retry_play:
                    guest.wait(rb"clip-blocked NotAllowedError true true 0\s", 10)
                    check(b"clip-loaded " not in guest.log.read_bytes(), "playing before click")
                guest.screenshot("ready")
                if not args.silent_autoplay:
                    with pointer(guest, qmp) as mouse:
                        mouse((400, 400), "left-down", "left-up")
            if args.fullscreen:
                guest.wait(rb"clip-start false", 15)
                if args.page_fullscreen:
                    check(b"clip-denied TypeError" in guest.log.read_bytes(), "untrusted fullscreen request")
                    time.sleep(.25)
                    with pointer(guest, qmp) as mouse:
                        mouse((340, 365), "left-down", "left-up")
                else:
                    guest.key("f11")
                guest.wait(rb"fullscreen=true", 5)
                time.sleep(.35)
                guest.screenshot("fullscreen")
                time.sleep(.45)
                guest.screenshot("fullscreen-later")
                guest.key("esc")
                guest.wait(rb"fullscreen=false", 5)
                if args.page_fullscreen:
                    guest.wait(rb"clip-full false", 5)
                    log = guest.log.read_bytes()
                    check(b"clip-full true" in log and b"clip-entered" in log, "missing fullscreen reply")
                time.sleep(.3)
                guest.screenshot("windowed")
                with pointer(guest, qmp) as mouse:
                    mouse((960, 692), "left-down", (910, 662), (828, 610), "left-up")
                time.sleep(.3)
                guest.screenshot("resized")
            pause_samples = None
            if args.seek:
                guest.wait(rb"clip-still true 3(?:\.0+)?\s", 15)
                offset = args.audio_capture.stat().st_size
                guest.wait(rb"clip-still-end true 3(?:\.0+)?\s", 5)
                with args.audio_capture.open("rb") as capture:
                    capture.seek(offset)
                    pause_samples = array.array("h", capture.read())
            if not args.fullscreen:
                for n in range(2):
                    time.sleep(1.2)
                    guest.screenshot(str(n))
            pattern = (rb"\[surf-media\] ended presented=(\d+) dropped=(\d+) ms=(\d+) "
                       rb"pcm_frames=(\d+) max_gap_ms=(\d+)\s")
            match = re.search(pattern, guest.wait(pattern, 30))
            if args.javascript:
                guest.wait(rb"clip-end true [^\r\n]+ (?:true|false)\s", 5)
                if args.mse:
                    guest.wait(rb"clip-reset abort,emptied,timeupdate 0 closed 0 0 true", 5)
                log = guest.log.read_bytes()
                if args.loop:
                    check(log.count(b"clip-loop true false false") == 1
                          and log.count(b"clip-restart false false false") == 1, "incorrect loop events")
                shown, dropped = map(int, match.groups()[:2])
                check(f"clip-frames 480 270 {shown + dropped} {dropped}".encode() in log,
                      "decoder dimensions or frame counters disagree with the native clock")
                if args.retry_play:
                    check(log.count(b"clip-click ") == 1 and re.search(rb"clip-click true 0 0\s", log)
                          and log.count(b"clip-loaded ") == 1
                          and log.index(b"clip-click ") < log.index(b"clip-loaded "),
                          "expected the video to remain paused at zero until the click")
                    check(log.count(b"clip-blocked ") == 1 and log.count(b"clip-start false") == 1
                          and b"clip-unexpected-start" not in log and b"clip-media-error" not in log,
                          "expected one autoplay rejection and one successful retry without media errors")
                check(b"clip-source true" in log, "incorrect selected media URL")
                check(b"clip-empty true true true" in log, "invalid initial media state")
                check(b"clip-loaded loadedmetadata,loadeddata,canplay true" in log,
                      "decoder metadata or readiness event missing before playing")
                # Muxed WebM may include a few milliseconds of encoder delay.
                end = re.search(rb"clip-end true ([0-9.]+) ([0-9.]+) (true|false)\s", log)
                check(end and 5.9 <= float(end[1]) <= 6.1, "incorrect final currentTime")
                check(end[3] == b"true" and 5.9 <= float(end[2]) <= 6.1,
                      "ended exceeded the finite clip duration or lost duration metadata")
                print(end[0].decode().strip())
                durations = re.findall(rb"clip-time [0-9.]+ ([0-9.]+)\s", log[:end.start()])
                check(any(5.9 <= float(d) <= 6.1 for d in durations), "missing finite clip duration")
                check(b"clip-past-end " not in log, "timeupdate exceeded finite duration")
                check(b"clip-start false" in log and b"clip-time " in log, "missing playback events")
                check(log.index(b"clip-loaded ") < log.index(b"clip-start false"),
                      "play promise settled before the playing event")
                if args.mse:
                    check(b"clip-unload 0 3 true 0 0 0 true true" in log, "stale metadata after load")
                    check(b"clip-error 4 3 0 true" in log, "missing media initialization error")
                    check(b"clip-buffers true true 2 2 2 2" in log,
                          "missing live source buffers or track activation events")
                if args.seek:
                    check(re.search(rb"clip-paused true 1(?:\.\d+)?\s", log)
                          and re.search(rb"clip-seeked true 3(?:\.0+)?\s", log)
                          and b"clip-resumed false" in log, "pause/seek/resume failed")
                if args.progressive:
                    ranges = re.findall(rb"clip-range ([0-9.]+) ([0-9.]+) ([0-9.]+)", log)
                    check(len(ranges) == 2 and all(0 < float(end) <= float(track) < 6
                                                  and end == seek for track, end, seek in ranges),
                          "missing or inconsistent media time ranges")
                    for track in (b"audio.webm", b"video.mp4" if args.indexed_mp4 else b"video.webm"):
                        check(b"clip-reader /" + track + b" true true" in log,
                              "missing readable byte stream or end marker")
                        prefix = re.search(rb"clip-prefix /?" + re.escape(track) + rb" (\d+) (\d+)", log)
                        check(prefix and 0 < int(prefix[1]) < int(prefix[2]), "missing progressive playback")
                if args.stall:
                    check_buffer_holds(log, args.indexed_mp4)
                if args.late_end:
                    check(re.search(rb"clip-before-end [0-9.]+ 6(?:\.0+)?\s", log),
                          "missing full buffered range before endOfStream")
            time.sleep(.5)
        print(match[0].decode().strip())
        check_quality(args, match, pause_samples)


if __name__ == "__main__":
    main()
