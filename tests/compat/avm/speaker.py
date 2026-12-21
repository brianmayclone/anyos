#!/usr/bin/env python3
"""Generate a stereo test WAV or inspect AVM's captured mixer output."""
import argparse
from array import array
import math
import sys
import wave

RATE = 48000


def generate(path):
    pcm = array("h")
    for active in (0, 1):
        for i in range(3 * RATE):
            value = round(14000 * math.sin(math.tau * 440 * i / RATE))
            pcm.extend((value, 0) if not active else (0, value))
    if sys.byteorder == "big":
        pcm.byteswap()
    with wave.open(path, "wb") as out:
        out.setparams((2, 2, RATE, 0, "NONE", "NONE"))
        out.writeframes(pcm.tobytes())


def check(path):
    # Read signed samples from the host AC'97 capture, not the source file.
    # Linux speaker-test and the generated file both play left, then right.
    bins = [[], []]
    with wave.open(path, "rb") as wav:
        if (wav.getframerate(), wav.getnchannels(), wav.getsampwidth()) != (RATE, 2, 2):
            raise SystemExit("Expected 48 kHz stereo S16_LE")
        while chunk := wav.readframes(RATE // 10):
            samples = array("h", chunk)
            if sys.byteorder == "big":
                samples.byteswap()
            for channel, turns in enumerate(bins):
                block = samples[channel::2]
                edges = sum(a <= 0 < b for a, b in zip(block, block[1:]))
                turns.append(edges if max(map(abs, block)) >= 200 else 0)
    first = []
    for channel, turns in enumerate(bins):
        peaks = [i for i, n in enumerate(turns) if 43 <= n <= 45]
        print(f"channel {channel + 1} has {len(peaks)} 100 ms blocks near 440 Hz")
        if len(peaks) < 20:
            raise SystemExit("Less than two seconds of stable test signal")
        first.append(peaks[0])
    if first[1] - first[0] < 20:
        raise SystemExit("Expected distinct left and right channels in that order")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("mode", choices=("generate", "check"))
    cli.add_argument("wav")
    args = cli.parse_args()
    (generate if args.mode == "generate" else check)(args.wav)
