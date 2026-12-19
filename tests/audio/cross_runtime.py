#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check that LXE mono and WXE stereo play concurrently through one digital sink."""
import array
import math
import sys
import wave

with wave.open(sys.argv[1]) as wav:
    if (wav.getframerate(), wav.getnchannels(), wav.getsampwidth()) != (48000, 2, 2):
        sys.exit("expected 48 kHz stereo PCM16")
    samples = array.array("h", wav.readframes(wav.getnframes()))
if sys.byteorder != "little":
    samples.byteswap()
if max(map(abs, samples), default=0) >= 32767:
    sys.exit("clipping detected")

# In a 10 ms block each tone completes an integer number of cycles.
n = 480
axes = {f: [[trig(math.tau * k * f / 48000) for k in range(n)]
            for trig in (math.cos, math.sin)] for f in (400, 600, 800)}


def amplitude(block, f):
    return 2 * math.hypot(*(sum(x*y for x, y in zip(block, axis)) for axis in axes[f])) / n


linux = windows = overlap = 0
for i in range(0, len(samples) - 2*n + 1, 2*n):
    left, right = (samples[i+c:i+2*n:2] for c in (0, 1))
    mono = min(amplitude(left, 600), amplitude(right, 600)) > 1500
    stereo = min(amplitude(left, 400), amplitude(right, 800)) > 1500
    if max(amplitude(left, 800), amplitude(right, 400)) > 1500:
        sys.exit("unexpected cross-channel audio")
    linux += 10 * mono
    windows += 10 * stereo
    overlap += 10 * (mono and stereo)

print(f"LXE {linux} ms, WXE {windows} ms, overlap {overlap} ms")
if abs(linux - 2000) > 20 or abs(windows - 2000) > 20 or overlap < 1000:
    sys.exit("expected two seconds per source with at least one second in common")
