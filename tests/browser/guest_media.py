#!/usr/bin/env python3
"""Verify native WebM playback in Surf with a synthetic clip and AC97 capture."""
import argparse
import array
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
import wave

from PIL import Image, ImageChops

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from linux_gui import boot, check


def stage(build, dest):
    root = dest / "sysroot"
    shutil.copytree(build / "sysroot", root, symlinks=True)
    check(not (root / "System").is_symlink(), "unexpected System link")
    target = root / "System/media.webm"
    target.unlink(missing_ok=True)
    subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=480x270:rate=30",
                    "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "6",
                    "-c:v", "libvpx-vp9", "-threads", "2", "-speed", "6", "-deadline", "realtime",
                    "-c:a", "libopus", target], check=True)
    disk = dest / "guest.img"
    subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader",
                    build / "bootx64.efi", "--kernel",
                    build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                    "--output", disk, "--image-size", "4096", "--sysroot", root],
                   check=True, stdout=subprocess.DEVNULL)
    return disk


def check_audio(path):
    with wave.open(str(path), "rb") as wav:
        check(wav.getparams()[:3] == (2, 2, 48000), "expected 48 kHz stereo S16")
        samples = array.array("h", wav.readframes(wav.getnframes()))[::2]
    # Remove silence due to AC97 startup and shutdown only.
    active = [i for i in range(0, len(samples), 480) if max(map(abs, samples[i:i+480])) > 100]
    check(active and 595 <= len(active) <= 605, "tone duration mismatch")
    check(active[-1] - active[0] == 480 * (len(active) - 1), "audio dropout >= 10 ms")
    tone = samples[active[0]:active[-1] + 480]
    hz = sum(x < 0 <= y for x, y in zip(tone, tone[1:])) * 48000 / len(tone)
    check(abs(hz - 440) < 3, f"unexpected frequency {hz:.2f} Hz")
    print(f"AC97 {hz:.2f} Hz over {len(tone)/48000:.3f} s")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        args.output = Path(work).resolve()
        args.audio_capture = args.output / "audio.wav"
        disk = stage(args.build, args.output)
        with boot(args, disk, fresh=True, cpus=2) as guest:
            keys = {" ": "spc", ".": "dot", "/": "shift-7", ":": "shift-dot", "y": "z"}
            for c in "/Applications/Surf.app file:///System/media.webm":
                guest.key(keys.get(c, "shift-" + c.lower() if c.isupper() else c))
            guest.key("ret")
            for n in range(2):
                time.sleep(1.2)
                guest.screenshot(str(n))
            pattern = (rb"\[surf-media\] ended presented=(\d+) dropped=(\d+) ms=(\d+) "
                       rb"pcm_frames=(\d+) max_gap_ms=(\d+)\s")
            match = re.search(pattern, guest.wait(pattern, 30))
            time.sleep(.5)
        print(match[0].decode().strip())
        shown, dropped, duration, frames, gap = map(int, match.groups())
        check(shown + dropped == 180 and dropped <= 2 and gap <= 100, "video stutter")
        check(5900 <= duration <= 6100 and frames == 288000, "playback duration mismatch")
        a, b = [Image.open(args.output / f"verify-{n}.png").convert("RGB") for n in range(2)]
        diff = ImageChops.difference(a, b).convert("L").histogram()
        check(sum(diff[30:]) > 2000, "no visible motion")
        check_audio(args.audio_capture)


if __name__ == "__main__":
    main()
