#!/usr/bin/env python3
"""Plays a tone in anyOS on ARM64 and checks what an HDA card gets. The sound
goes into a file, never to the speakers."""
import argparse
import math
from pathlib import Path
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
import wave

repo = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(repo / "tests/compat"), str(repo / "tests/compat/wxe-arm64")]
import image  # noqa: E402

RATE, TONE, SECONDS = 48000, 1000, 2


def tone(path):
    with wave.open(str(path), "wb") as out:
        out.setparams((2, 2, RATE, 0, "NONE", ""))
        out.writeframes(b"".join(struct.pack("<hh", *[int(12000 * math.sin(2 * math.pi * TONE * i / RATE))] * 2)
                                 for i in range(RATE * SECONDS)))


def loud(samples, level=300):
    """The part between the first and the last sample that is not silent."""
    at = [i for i, value in enumerate(samples) if abs(value) > level]
    return samples[at[0]:at[-1] + 1] if at else []


def check(path):
    # QEMU writes the sizes of the header only when it ends in good order.
    data = path.read_bytes()[44:]
    left = [v[0] for v in struct.iter_unpack("<hh", data[:len(data) // 4 * 4])]
    heard = loud(left)
    length = len(heard) / RATE
    if not .95 * SECONDS < length < 1.1 * SECONDS:
        raise RuntimeError(f"heard {length:.2f} s instead of {SECONDS} s")
    crossings = sum(a < 0 <= b for a, b in zip(heard, heard[1:]))
    pitch = crossings / length
    # A gap or a repeated block leaves the sine.
    turn = 2 * math.cos(2 * math.pi * TONE / RATE)
    peak = max(map(abs, heard))
    jumps = sum(abs(c - turn * b + a) > max(40, peak * .02) for a, b, c in zip(heard, heard[1:], heard[2:]))
    print(f"heard {length:.2f} s, {pitch:.0f} Hz, peak {peak}, {jumps} jumps", flush=True)
    if abs(pitch - TONE) > 5 or jumps > 4:
        raise RuntimeError("the tone is damaged")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kernel", type=Path, default=repo / "build/arm64/kernel.elf")
    parser.add_argument("--image", type=Path, default=repo / "build/arm64/anyos.img")
    parser.add_argument("--mkimage", type=Path, default=repo / "build/arm64/tools/mkimage")
    parser.add_argument("--card", default="intel-hda", choices=("intel-hda", "ich9-intel-hda"))
    parser.add_argument("--cpu", default="cortex-a72")
    parser.add_argument("--log", type=Path, help="keeps the serial log here")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory() as name:
        work = Path(name)
        (work / "add/media").mkdir(parents=True)
        tone(work / "add/media/tone.wav")
        shutil.copyfile(options.image, work / "test.img")
        size = (work / "test.img").stat().st_size // 2**20
        subprocess.run([options.mkimage.resolve(), "--arm64", "--image-size", str(size), "--sysroot", "add",
                        "--output", "test.img"], cwd=work, check=True, stdout=subprocess.DEVNULL)
        args = ["qemu-system-aarch64", "-M", "virt,gic-version=3", "-cpu", options.cpu, "-m", "1G", "-smp", "4",
                "-kernel", options.kernel.resolve(), "-device", "virtio-gpu-device",
                "-device", "virtio-keyboard-device", "-device", "virtio-mouse-device",
                "-drive", "if=none,id=d0,file=test.img,format=raw,snapshot=on", "-device", "virtio-blk-device,drive=d0",
                "-audiodev", f"wav,id=sound,path=sound.wav,out.frequency={RATE}",
                "-device", options.card, "-device", "hda-output,audiodev=sound",
                "-display", "none", "-nic", "none", "-monitor", "unix:mon,server=on,wait=off",
                "-serial", "file:serial", "-no-reboot"]
        with subprocess.Popen(args, cwd=work) as proc, socket.socket(socket.AF_UNIX) as monitor:
            try:
                monitor.settimeout(10)
                for _ in range(100):
                    if (work / "mon").exists() or proc.poll() is not None:
                        break
                    time.sleep(.1)
                monitor.connect(str(work / "mon"))
                guest = image.Guest(proc, monitor, work / "serial", True)
                image.sign_in(guest)
                guest.enter("play /media/tone.wav")
                time.sleep(SECONDS + 6)
            finally:
                proc.terminate()
                proc.wait(timeout=10)
                if options.log:
                    shutil.copyfile(work / "serial", options.log)
        check(work / "sound.wav")
    print(f"PASS a tone through {options.card}")


if __name__ == "__main__":
    main()
