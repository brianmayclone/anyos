#!/usr/bin/env python3
"""Check Core Audio via anyOS in a disposable guest with an output-only WAV sink."""
import argparse
import math
from pathlib import Path
import shutil
import struct
import tempfile
import wave

from mxe_frameworks_arm64 import build, guest_test
from mxe_native_arm64 import image


def desktop(guest):
    image.sign_in(guest)
    try:
        out = guest.command("mxe run /probe", 90)
    except RuntimeError:
        if b"BLOCKED Core Audio: no default output" in guest.log.read_bytes():
            raise SystemExit("BLOCKED: anyOS Core Audio has no default output")
        raise
    if b"PASS Core Audio output" not in out:
        raise RuntimeError("Core Audio output callback did not complete")


def verify(path):
    with wave.open(str(path), "rb") as wav:
        if (wav.getframerate(), wav.getnchannels(), wav.getsampwidth()) != (48000, 2, 2):
            raise RuntimeError("expected 48 kHz stereo PCM16")
        samples = [l for l, r in struct.iter_unpack("<hh", wav.readframes(wav.getnframes()))]
    # The 1 kHz signal has a period of 48 frames. Check at least 50 ms
    # of matching signal so unrelated desktop sounds cannot pass the test.
    matches = 0
    for start in range(0, len(samples) - 479, 480):
        block = samples[start:start + 480]
        energy = sum(x*x for x in block)
        a = sum(x*math.sin(i*math.pi/24) for i, x in enumerate(block))
        b = sum(x*math.cos(i*math.pi/24) for i, x in enumerate(block))
        if energy > 480 * 100 and (a*a+b*b) > .4 * 480 * energy:
            matches += 1
            if matches >= 5:
                return
        else:
            matches = 0
    raise RuntimeError("missing 1 kHz tone in the capture")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("tree", type=Path)
    base = Path("build/arm64")
    cli.add_argument("--kernel", type=Path, default=base / "kernel.elf")
    cli.add_argument("--image", type=Path, default=base / "anyos-mxe.img")
    cli.add_argument("--mkimage", type=Path, default=base / "tools/mkimage")
    cli.add_argument("--host", type=Path)
    cli.add_argument("--log", type=Path)
    args = cli.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        program = work / "wav-arm64"
        build(args.tree.resolve() / "root-arm64", work, program, [], source="wav-arm64.m")
        try:
            guest_test(work, program, args, desktop, wav=True)
        finally:
            if args.log and (work / "serial").exists():
                shutil.copyfile(work / "serial", args.log)
            wav = work / "output.wav"
            print(f"WAV bytes: {wav.stat().st_size if wav.exists() else 0}")
        verify(wav)
        print("PASS Core Audio 1 kHz in QEMU WAV")


if __name__ == "__main__":
    main()
