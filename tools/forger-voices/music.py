#!/usr/bin/env python3
"""Quiet music for Forger, made with the music interface of ElevenLabs.

    music.py make [piece ...]   creates what is missing in build/stimmen/music/raw
    music.py pack               evens the level, closes the loops, writes the package
"""
import array
import hashlib
import json
import math
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import service

ROOT = Path(__file__).resolve().parents[2]
RAW = ROOT / "build/stimmen/music/raw"
PACK = RAW.parent
LENGTH = 125_000
RATE = 48_000
# Seconds of the end that melt into the beginning, and that are left out before.
MELT, TAIL = 6, 4
LOUD = -20.0

# One key and one tempo, so that one piece can glide into another.
COMMON = ("Instrumental background music for a calm building game about an old mountain railway. "
          "Key of D, slow steady 72 BPM in 4/4, sparse and warm, felt piano and soft strings as the shared voice of the whole set. "
          "No drums, no vocals, no sudden accents, no big climax, no final ending: even in level from the first to the last bar, "
          "it goes on quietly so that it can repeat. ")
PIECES = {
    "menu": "D major. Welcoming and a little nostalgic: a simple memorable felt piano theme, warm cello, a distant soft horn.",
    "day": "D major. A green valley in morning light: fingerpicked acoustic guitar, felt piano, light airy strings, a soft wooden flute now and then.",
    "night": "D major leaning to B minor. A starry night: very sparse felt piano, long soft pads, a few glassy celesta notes, much silence between the phrases.",
    "rain": "B minor. A rainy, stormy afternoon seen from inside: muted piano in gentle repeating figures, low cello, soft clarinet. Music only, no sounds of rain or thunder.",
    "cave": "D minor. Deep below the ground: low warm drones, slow bowed double bass, rare echoing piano notes and marimba, mysterious but not frightening.",
    "snow": "D major, open fifths. Snow and cold air: high soft strings, celesta and harp, slow and clear, lonely but peaceful.",
    "volcano": "D minor. Quiet danger near a volcano: low pulsing strings, dark soft brass, restrained tension, slow and never loud.",
    "village": "D major. A village and a slow train ride: accordion and acoustic guitar with felt piano, a gently rolling pattern, homely and hopeful.",
}


def make(name):
    out = RAW / f"{name}.mp3"
    if not out.exists():
        out.write_bytes(service.call("/v1/music?output_format=mp3_48000_128", body={
            "prompt": COMMON + PIECES[name], "music_length_ms": LENGTH, "model_id": "music_v2_5", "force_instrumental": True}))
    return name


def loudness(path):
    """Loudness in LUFS and highest peak in dB."""
    out = subprocess.run(["ffmpeg", "-hide_banner", "-i", path, "-af", "ebur128=peak=true", "-f", "null", "-"], capture_output=True, text=True).stderr
    out = out[out.rindex("Summary:"):]
    return float(re.search(r"I:\s+(\S+)", out)[1]), float(re.search(r"Peak:\s+(\S+)", out)[1])


def loop(samples):
    """The end melts into the beginning, so that the piece can repeat."""
    melt = MELT * RATE
    frames = len(samples) // 2 - TAIL * RATE
    out = samples[melt * 2:frames * 2]
    at = len(out) - melt * 2
    for i in range(melt):
        up = math.sin(i / melt * math.pi / 2)
        down = math.cos(i / melt * math.pi / 2)
        for c in (0, 1):
            n = i * 2 + c
            out[at + n] = out[at + n] * down + samples[n] * up
    return out


def finish(name):
    raw, out = RAW / f"{name}.mp3", PACK / f"{name}.ogg"
    level, peak = loudness(raw)
    gain = min(LOUD - level, -2.0 - peak)
    data = subprocess.run(["ffmpeg", "-v", "error", "-i", raw, "-af", f"volume={gain}dB", "-ac", "2", "-ar", str(RATE), "-f", "f32le", "-"], capture_output=True, check=True).stdout
    samples = loop(array.array("f", data))
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "f32le", "-ac", "2", "-ar", str(RATE), "-i", "-", "-map_metadata", "-1", "-c:a", "libvorbis", "-q:a", "4", out], input=samples.tobytes(), check=True)
    level, peak = loudness(out)
    return {"file": out.name, "seconds": len(samples) / 2 / RATE, "lufs": level, "peak": peak,
            "sha256": hashlib.sha256(out.read_bytes()).hexdigest()}


def pack():
    with ThreadPoolExecutor(4) as pool:
        pieces = list(pool.map(finish, PIECES))
    (PACK / "music.json").write_text(json.dumps(pieces, indent=1) + "\n")
    (PACK / "SHA256SUMS").write_text("".join(f"{p['sha256']}  {p['file']}\n" for p in sorted(pieces, key=lambda p: p["file"])))
    (PACK / "LICENSE.txt").write_text((Path(__file__).parent / "LICENSE-music.txt").read_text())
    for p in pieces:
        print(p["file"], p["seconds"], p["lufs"], p["peak"])


def main():
    if sys.argv[1:] == ["pack"]:
        return pack()
    RAW.mkdir(parents=True, exist_ok=True)
    before = json.loads(service.call("/v1/user/subscription"))["character_count"]
    with ThreadPoolExecutor(2) as pool:
        for name in pool.map(make, sys.argv[2:] or PIECES):
            print(name, flush=True)
    print("credits", json.loads(service.call("/v1/user/subscription"))["character_count"] - before)


if __name__ == "__main__":
    main()
