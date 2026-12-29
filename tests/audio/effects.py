#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check an offline 48 kHz stereo WAV against a sequence of 32 kHz mono effects."""
import argparse
import array
import math
from pathlib import Path
import sys
import wave
import zipfile


def pcm(source, channels, rate):
    with wave.open(source, 'rb') as wav:
        if (wav.getnchannels(), wav.getframerate(), wav.getsampwidth()) != (channels, rate, 2):
            raise ValueError(f"expected {channels} channels at {rate} Hz, signed 16-bit PCM")
        samples = array.array('h', wav.readframes(wav.getnframes()))
        if not samples or len(samples) != channels * wav.getnframes():
            raise ValueError("empty or incomplete PCM")
        if sys.byteorder != 'little':
            samples.byteswap()
        return samples


def score(samples, observed, phase):
    # Source positions are measured in thirds of a frame. Keep the factor
    # of three in the interpolated samples because normalization cancels it.
    cross = energy = recorded = 0
    for pos, value in zip(range(phase, 3 * len(samples), 2), observed, strict=True):
        index, fraction = divmod(pos, 3)
        following = min(index + 1, len(samples) - 1)
        reference = (3 - fraction) * samples[index] + fraction * samples[following]
        cross += reference * value
        energy += reference * reference
        recorded += value * value
    if not energy or not recorded:
        raise ValueError("cannot compare a silent effect")
    return cross / math.sqrt(energy * recorded)


def compare(capture, archive, names, gap):
    if gap < 0:
        raise ValueError("negative gap")
    stereo = pcm(str(capture), 2, 48000)
    left = stereo[::2]
    if left != stereo[1::2]:
        raise ValueError("stereo channels differ")
    start = phase = 0
    with zipfile.ZipFile(archive) as effects:
        for name in names:
            with effects.open(name) as source:
                samples = pcm(source, 1, 32000)
            frames = (3 * len(samples) - phase + 1) // 2
            end = start + frames
            if end + gap > len(left):
                raise ValueError(f"{name} or its gap extends beyond the capture")
            similarity = score(samples, left[start:end], phase)
            print(f"{name} start={start} frames={frames} phase={phase}/3 cosine={similarity:.9f}")
            if similarity < 0.9999:
                raise ValueError(f"{name} does not match at frame {start}")
            if any(left[end:end + gap]):
                raise ValueError(f"expected silence after {name}")
            phase += 2 * frames - 3 * len(samples)
            start = end + gap
    if start != len(left):
        raise ValueError(f"{len(left) - start} unaccounted frames")
    print(f"Matched {start} frames including gaps")


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('capture', type=Path)
    parser.add_argument('archive', type=Path)
    parser.add_argument('names', nargs='+', help="WAV entries in playback order")
    parser.add_argument('--gap', type=int, required=True, help="silent frames after each effect")
    args = parser.parse_args()
    try:
        compare(args.capture, args.archive, args.names, args.gap)
    except (OSError, EOFError, ValueError, KeyError, wave.Error, zipfile.BadZipFile) as error:
        parser.error(str(error))
