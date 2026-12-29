"""Verify the codec fallback for a PCM WAV outside the native parser's formats."""
import array
import json
import math
from pathlib import Path
import sys
import time
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from common_base import overlay
from linux_gui import boot, parser
from run import check, guest_diagnostics


def make_source(source):
    with wave.open(str(source), 'wb') as w:
        w.setparams((2, 3, 48000, 0, 'NONE', ''))
        cycle = b''.join(round(2000000 * math.sin(math.tau * i / 64)).to_bytes(3, 'little', signed=True) * 2
                         for i in range(64))
        w.writeframes(cycle * 750)


def analyze(capture):
    with wave.open(str(capture), 'rb') as w:
        check((w.getnchannels(), w.getframerate(), w.getsampwidth()) == (2, 48000, 2), 'capture format')
        pcm = array.array('h', w.readframes(w.getnframes()))
    if sys.byteorder != "little":
        pcm.byteswap()
    check(pcm[::2] == pcm[1::2], 'channel mismatch')
    x = pcm[::2]
    verify_tone(x)


def verify_tone(x):
    edges = [i for i, (a, b) in enumerate(zip(x, x[1:])) if a <= 0 < b]
    print('Capture frames', len(x), 'rising crossings', len(edges), 'peak', max(x, default=0))
    check(len(edges) == 750 and max(x) > 500 and all(b - a == 64 for a, b in zip(edges, edges[1:])), 'wrong tone')
    # Counting crossings alone misses a partial final cycle.
    start = edges[0]
    end = start + 48000
    check(len(x) >= end, 'capture ends before the last cycle finishes')
    check(not any(x[:start]) and not any(x[end:]), 'unexpected audio outside the tone')
    # The source repeats one cycle at the sink rate. Compare with the
    # first cycle so silence padding cannot hide a missing final tail.
    check(all(abs(x[i] - x[start + (i - start) % 64]) <= 4 for i in range(start + 64, end)),
          'incomplete or altered tone cycle')


def main():
    cli = parser()
    cli.add_argument("--player", type=Path, help="override /System/bin/play in the test overlay")
    args = cli.parse_args()
    base = args.build.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    disk = args.output / "vm.qcow2"
    source = args.output / "wide.wav"
    args.audio_capture = args.output / "capture.wav"
    make_source(source)
    files = [(source, "/wide.wav")]
    if args.player:
        files.append((args.player, "/System/bin/play"))
    overlay(base, disk, files)
    with boot(args, disk, fresh=True, cpus=4) as guest:
        result = guest.command("play /wide.wav", expected_status=0)
        check(b"Playing /wide.wav" in result and b"Done." in result, "missing result")
        time.sleep(1)
    errors = guest_diagnostics((args.output / "verify.log").read_bytes())
    print("Diagnostics", errors)
    analyze(args.audio_capture)
    check(not errors, str(errors))
    print("PASS PCM24 fallback")


if __name__ == "__main__":
    main()
