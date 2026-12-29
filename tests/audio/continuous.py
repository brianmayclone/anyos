"""Native AC97 control for the 24-second VLC playback test (#2631)."""
import array
import json
from pathlib import Path
import re
import subprocess
import sys
import time
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from common_base import overlay
from linux_gui import boot, parser
from run import check, guest_diagnostics


def check_sweep(pcm, rate):
    """For f(t) = 400 + 50 t, each rising crossing advances 400 t + 25 t² by one."""
    samples = array.array("h", pcm)
    if sys.byteorder != "little":
        samples.byteswap()
    check(samples[::2] == samples[1::2], "stereo channels differ")
    x = samples[::2]
    first = None
    worst = 0
    count = 0
    for i, (a, b) in enumerate(zip(x, x[1:])):
        if a <= 0 < b:
            crossing = i - a / (b - a)
            if first is None:
                first = crossing
            t = (crossing - first) / rate
            worst = max(worst, abs(400 * t + 25 * t * t - count))
            count += 1
    print(f"Sweep: {count} rising crossings, maximum phase error {worst:.6f} cycles")
    check(count == 24000 and worst < 0.01, "missing or displaced sweep samples")


def analyze(path, sweep):
    with wave.open(str(path), "rb") as wav:
        rate = wav.getframerate()
        duration = wav.getnframes() / rate
        pcm = wav.readframes(wav.getnframes())
        check(rate == 48000 and wav.getsampwidth() == wav.getnchannels() == 2, "expected 48 kHz stereo s16")
    log = path.with_suffix(".silence.log")
    with log.open("w") as stream:
        subprocess.run(["ffmpeg", "-nostdin", "-xerror", "-i", path, "-af",
                        "silencedetect=n=-60dB:d=0.03", "-f", "null", "-"],
                       stderr=stream, check=True)
    data = log.read_text()
    starts = re.findall(r"silence_start: ([0-9.]+)", data)
    ends = re.findall(r"silence_end: ([0-9.]+)", data)
    check(len(starts) == len(ends), "incomplete silence report")
    left, right = 0, duration
    gaps = []
    for start, end in zip(map(float, starts), map(float, ends)):
        if start <= 1 / rate:
            left = end
        elif duration - end <= 1 / rate:
            right = start
        else:
            gaps.append(end - start)
    print(f"Capture {duration:.6f} s, active span {right-left:.6f} s, "
          f"{len(gaps)} internal gaps, total {sum(gaps):.6f} s, longest {max(gaps, default=0):.6f} s")
    if sweep:
        check_sweep(pcm, rate)
    check(not gaps and abs(right - left - 24) <= 0.03, "interrupted or incomplete tone")


def main():
    cli = parser()
    cli.add_argument("--sweep", action="store_true", help="use a 400 to 1600 Hz sweep and check phase")
    args = cli.parse_args()
    base = args.build.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    source = out / "tone.wav"
    disk = out / "vm.qcow2"
    args.audio_capture = out / "capture.wav"
    check(not disk.exists() and not args.audio_capture.exists(), "use a fresh directory")
    signal = ("aevalsrc=0.125*sin(2*PI*(400*t+25*t*t)):s=44100:d=24" if args.sweep else
              "sine=frequency=440:sample_rate=44100:duration=24")
    subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-n", "-f", "lavfi", "-i",
                    signal, "-ac", "2", source], check=True)
    overlay(base, disk, [(source, "/tone.wav")])
    with boot(args, disk, fresh=True, cpus=4) as guest:
        result = guest.command("play /tone.wav", 90)
        check(b"Playing /tone.wav" in result and b"Done." in result, "play did not finish")
        time.sleep(1)
    errors = guest_diagnostics((out / "verify.log").read_bytes())
    print("Guest diagnostics", errors)
    analyze(args.audio_capture, args.sweep)
    check(not errors, str(errors))
    print("PASS native AC97")


if __name__ == "__main__":
    main()
