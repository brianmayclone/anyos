#!/usr/bin/env python3
"""Check MPEG-1, MPEG-2, H.264 and HEVC playback on an offline anyOS desktop."""
import argparse
import json
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time

from PIL import Image, ImageChops

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.run import Guest, check


# Host encoder, expected video stream, container.
CLIPS = (("mpeg1video", "mpeg1video", "mpg"), ("mpeg2video", "mpeg2video", "mpg"),
         ("libx264", "h264", "mp4"), ("libx265", "hevc", "mp4"))
FAULT = (rb"EXCEPTION:|PANIC|\[FATAL\]|\bTIMEOUT\b|"
         rb"AHCI: command timeout|GPU draw failed|panicked at kernel/src/")
MISSING = b"VIDEO_ERROR reason=unsupported or corrupt video"
STATS = (rb"VIDEO_OK frames=(\d+) dropped=(\d+) elapsed_ms=(\d+) decoded=(\d+) "
         rb"width=(\d+) height=(\d+) fps_milli=(\d+) duration_ms=(\d+) "
         rb"last_pts_ms=(\d+) decode_ms=(\d+) blit_ms=(\d+)")


def encode(args, work, encoder, codec, extension):
    clip = work / f"{codec}.{extension}"
    extra = []
    if encoder == "libx265":
        extra = ["-x265-params", "pools=2:log-level=error:b-adapt=0", "-tag:v", "hvc1"]
    if encoder == "libx264":
        extra = ["-x264-params", "b-adapt=0"]
    source = f"testsrc2=size={args.size}:rate={args.fps}"
    with (work / "encode.log").open("a") as log:
        subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-f", "lavfi", "-i", source,
                        "-frames:v", str(args.frames), "-pix_fmt", "yuv420p", "-bf", "2",
                        "-g", "24", "-threads", "3", "-c:v", encoder, *extra, "-an", clip],
                       stdout=log, stderr=subprocess.STDOUT, check=True)
        probe = subprocess.check_output(
            ["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
             "stream=codec_name,width,height:frame=pict_type", "-of", "json", clip],
            stderr=log)
    info = json.loads(probe)
    stream, = info["streams"]
    frames = info["frames"]
    b_frames = sum(f["pict_type"] == "B" for f in frames)
    check(stream["codec_name"] == codec and
          (stream["width"], stream["height"]) == args.dimensions and
          len(frames) == args.frames and b_frames > 0, f"invalid {codec} fixture")
    print(f"{clip.name} has {len(frames)} frames including {b_frames} B-frames", flush=True)
    return clip


def make_image(args, work, disk):
    clips = [encode(args, work, *spec) for spec in CLIPS]
    build = args.build
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        root = Path(tmp) / "sysroot"
        shutil.copytree(build / "sysroot", root, symlinks=True)
        for directory in ("System", "System/bin", "Libraries", "Libraries/Codecs"):
            check(not (root / directory).is_symlink(), f"unexpected symlink for {directory}")
        provider = root / "Libraries/Codecs/ffmpeg.so"
        if args.without_provider:
            provider.unlink(missing_ok=True)
        else:
            check(provider.is_file(), f"missing {provider.relative_to(root)} in build/sysroot")
        # Give the packaged executable and test files short, layout-independent
        # names for the terminal. The decoder must detect each container.
        player = root / "System/bin/vtest"
        player.unlink(missing_ok=True)
        shutil.copyfile(root / "Applications/Video Player.app/Video Player", player)
        for index, clip in enumerate(clips):
            dest = root / f"v{index}"
            dest.unlink(missing_ok=True)
            shutil.copyfile(clip, dest)
        with (work / "mkimage.log").open("w") as log:
            subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader",
                            build / "bootx64.efi", "--kernel",
                            build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                            "--output", disk, "--image-size", "4096", "--sysroot", root],
                           stdout=log, stderr=subprocess.STDOUT, check=True)


def motion(guest, codec, window, dimensions, seconds):
    # The window is centred on the 1024x768 desktop. Compare only the
    # interior of the fitted picture, excluding the label, bar and border.
    width, height = window
    sw, sh = dimensions
    scale = min(width / sw, (height - 32) / sh)
    dx, dy = int(sw * scale * .40), int(sh * scale * .40)
    area = (512 - dx, 396 - dy, 512 + dx, 396 + dy)

    def capture(label):
        time.sleep(min(.45, seconds / 5))
        path = guest.log.with_name(f"{codec}-{label}.png")
        guest.send(f'screendump "{path}" -f png')
        with Image.open(path) as screen:
            check(screen.size == (1024, 768), f"unexpected VGA mode {screen.size}")
            picture = screen.crop(area).convert("RGB")
        # testsrc2 contains saturated colour bars. Reject black frames,
        # terminal windows and the desktop even if the screen changed.
        r, g, b = picture.split()
        saturated = ImageChops.lighter(ImageChops.difference(r, g), ImageChops.difference(g, b))
        check(sum(saturated.histogram()[100:]) > dx * dy, f"missing colour bars in {path}")
        return picture

    first, second = capture("first"), capture("second")
    diff = ImageChops.difference(first, second).convert("L")
    changed = sum(diff.histogram()[16:])
    check(changed > max(30, diff.width * diff.height // 1000), f"static {codec} picture")
    return changed


def play(guest, args, index, codec):
    guest.enter(f"vtest --bench /v{index}")
    start = time.monotonic()
    spawn = rb"spawn: '/System/bin/vtest' -> T(\d+) "
    match = re.search(spawn, guest.wait(spawn + b"|" + FAULT, 15))
    check(match, f"{codec} did not launch")
    presented = rb"first_present tid=" + match[1] + rb" win=\d+ size=(\d+)x(\d+)"
    done = guest.done.replace(rb"tid=\d+", b"tid=" + match[1], 1)
    if args.without_provider:
        output = guest.wait(done + b"|" + FAULT, 15)
        check(re.search(done, output) and output.count(MISSING) == output.count(b"VIDEO_ERROR") == 1
              and b"VIDEO_OK" not in output and not re.search(presented, output),
              f"{codec} did not reject missing provider cleanly")
        return {"codec": codec, "expected_error": MISSING.decode()}

    seconds = args.frames / args.fps
    first = guest.wait(presented + b"|VIDEO_ERROR|" + FAULT, 15)
    window = re.search(presented, first)
    check(window, f"{codec} did not present a window")
    changed = motion(guest, codec, tuple(map(int, window.groups())), args.dimensions, seconds)
    output = first + guest.wait(done + b"|" + FAULT, seconds + 15)
    wall_ms = round(1000 * (time.monotonic() - start))
    stats = re.search(STATS, output)
    check(stats and re.search(done, output) and b"VIDEO_ERROR" not in output,
          f"incomplete playback of {codec}")
    shown, dropped, elapsed, decoded, w, h, rate, duration, pts, decode, blit = map(int, stats.groups())
    print(codec, stats[0].decode(), f"wall_ms={wall_ms} changed_pixels={changed}", flush=True)
    check((w, h) == args.dimensions and rate == 1000 * args.fps, f"incorrect {codec} dimensions/rate")
    check(decoded == args.frames == shown + dropped, f"lost or duplicated {codec} frames")
    check(dropped <= args.max_dropped, f"{codec} dropped {dropped} frames")
    period = 1000 / args.fps
    expected = seconds * 1000
    check(abs(pts - (expected - period)) <= period and abs(duration - expected) <= 2 * period,
          f"incorrect {codec} timestamps")
    check(abs(elapsed - expected) <= max(150, expected * .08)
          and expected * .75 <= wall_ms <= expected * 1.25 + 1500,
          f"incorrect {codec} playback speed")
    return {"codec": codec, "frames": shown, "dropped": dropped, "decoded": decoded,
            "elapsed_ms": elapsed, "wall_ms": wall_ms, "duration_ms": duration,
            "last_pts_ms": pts, "decode_ms": decode, "blit_ms": blit, "changed_pixels": changed}


def run(args, work, disk, report):
    log = work / "guest.log"
    with tempfile.TemporaryDirectory() as tmp:
        monitor = Path(tmp) / "monitor"
        cmd = [args.qemu, "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "2048M",
               "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
               "-drive", f"if=none,id=disk,file={disk},format=raw,snapshot=on",
               "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=disk,bus=ahci0.0",
               "-display", "none", "-vga", "std", "-no-reboot", "-nic", "none",
               "-serial", f"file:{log}", "-monitor", f"unix:{monitor},server=on,wait=off"]
        with subprocess.Popen(cmd) as proc, socket.socket(socket.AF_UNIX) as sock:
            try:
                sock.settimeout(10)
                for _ in range(100):
                    if monitor.exists() or proc.poll() is not None:
                        break
                    time.sleep(.1)
                sock.connect(str(monitor))
                guest = Guest(proc, sock, log, False)
                guest.login(False)
                for index, (_, codec, _) in enumerate(CLIPS):
                    report["results"].append(play(guest, args, index, codec))
                    print(f"PASS {codec}", flush=True)
                    time.sleep(.5)
                serial = log.read_bytes()
                loaded = b"dload ELF64 ET_DYN: 'ffmpeg.so'" in serial
                check(loaded == (not args.without_provider), "unexpected decoder load state")
                check(not re.search(FAULT, serial), "unexpected guest diagnostics")
            finally:
                if proc.poll() is None:
                    try:
                        sock.sendall(b"quit\n")
                        proc.wait(5)
                    except (OSError, subprocess.TimeoutExpired):
                        proc.terminate()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=Path(__file__).resolve().parents[2] / "build")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--size", default="640x360", help="source resolution WIDTHxHEIGHT")
    parser.add_argument("--frames", type=int, default=90)
    parser.add_argument("--fps", type=int, default=30, choices=(24, 25, 30, 50, 60))
    parser.add_argument("--max-dropped", type=int, default=2, help="per clip")
    parser.add_argument("--without-provider", action="store_true",
                        help="remove ffmpeg.so from the test copy and expect VIDEO_ERROR")
    args = parser.parse_args()
    size = re.fullmatch(r"(\d+)x(\d+)", args.size)
    if not size or any(int(n) < 2 or int(n) % 2 for n in size.groups()):
        parser.error("--size requires positive even dimensions, e.g. 640x360")
    args.dimensions = tuple(map(int, size.groups()))
    if args.frames < args.fps or args.max_dropped < 0:
        parser.error("need at least one second of frames and nonnegative --max-dropped")
    args.build = args.build.resolve()
    work = Path(tempfile.mkdtemp(prefix="video-", dir=args.build))
    print(work, flush=True)
    disk = work / "video.img"
    report = {"size": args.size, "frames": args.frames, "fps": args.fps,
              "max_dropped": args.max_dropped, "without_provider": args.without_provider,
              "results": [], "passed": False}
    try:
        make_image(args, work, disk)
        run(args, work, disk, report)
        report["passed"] = True
    except Exception as exc:
        report["error"] = str(exc)
        raise
    finally:
        disk.unlink(missing_ok=True)
        (work / "report.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
