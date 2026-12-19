#!/usr/bin/env python3
"""Exercise the packaged anyOS play command with an offline audio CD-ROM and WAV sink."""
import argparse
import array
import math
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.run import Guest, check

TONES = [(400, 800), (600, 1000), (1200, 500)]
CARDS = {
    "usb": ["-device", "qemu-xhci,id=usb", "-audiodev", "none,id=discard", "-device",
            "usb-audio,bus=usb.0,port=1,id=speaker,audiodev=discard"],
    "ac97": ["-device", "AC97,audiodev=wav0"],
    "hda": ["-device", "intel-hda", "-device", "hda-output,audiodev=wav0"],
    "ich9": ["-device", "ich9-intel-hda", "-device", "hda-duplex,audiodev=wav0"],
}


def make_iso(work):
    folder = work / "files"
    folder.mkdir(exist_ok=True)
    with wave.open(str(folder / "a.wav"), "wb") as w:
        w.setparams((2, 2, 48000, 0, "NONE", ""))
        for pair in TONES:
            samples = array.array("h", (round(12000 * math.sin(math.tau * i * f / 48000))
                                       for i in range(28800) for f in pair))
            if sys.byteorder != "little":
                samples.byteswap()
            w.writeframes(samples.tobytes())
    with wave.open(str(folder / "b.wav"), "wb") as w:
        w.setparams((1, 1, 22050, 0, "NONE", ""))
        w.writeframes(bytes(128 + round(64 * math.sin(math.tau * i * 900 / 22050))
                            for i in range(8820)))
    with (work / "iso.log").open("w") as log:
        subprocess.run(["xorriso", "-as", "mkisofs", "-o", work / "audio.iso", folder],
                       stdout=log, stderr=subprocess.STDOUT, check=True)


def play(args, work, card, *, devices=None):
    image_format = "qcow2" if args.image.suffix == ".qcow2" else "raw"
    log = work / (card + ".log")
    wav = work / (card + ".wav")
    with tempfile.TemporaryDirectory() as tmp, socket.socket(socket.AF_UNIX) as sock:
        monitor = str(Path(tmp) / "monitor")
        cmd = [args.qemu, "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "2048M",
               "-display", "none", "-vga", "std", "-nic", "none", "-no-reboot",
               "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
               "-drive", f"if=none,id=os,format={image_format},snapshot=on,file={args.image}",
               "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=os,bus=ahci0.0",
               "-drive", f"if=none,id=tones,format=raw,media=cdrom,readonly=on,file={work/'audio.iso'}",
               "-device", "ide-cd,drive=tones,bus=ahci0.1",
               "-audiodev", f"wav,id=wav0,path={wav},out.frequency=48000,out.channels=2,out.format=s16",
               *(CARDS[card] if devices is None else devices),
               "-serial", f"file:{log}", "-monitor", f"unix:{monitor},server=on,wait=off"]
        with (work / (card + ".qemu.log")).open("w") as qlog, subprocess.Popen(
                cmd, stdout=qlog, stderr=subprocess.STDOUT) as proc:
            try:
                for _ in range(100):
                    if Path(monitor).exists() or proc.poll() is not None:
                        break
                    time.sleep(.1)
                sock.settimeout(8)
                sock.connect(monitor)
                guest = Guest(proc, sock, log, False)
                guest.login(False)
                if card == "usb":
                    # Pull the first sink while it owns queued DMA. Use a new
                    # sink on the same physical port for the spectral test.
                    guest.enter("play /mnt/cdrom0/a.wav")
                    guest.wait(rb"Playing /mnt/cdrom0/a\.wav", 6)
                    time.sleep(.35)
                    guest.send("device_del speaker")
                    guest.wait(rb"USB: removed device .*46f4:0002", 4)
                    guest.wait(rb"play: (?:Audio output stalled|Audio device disconnected)", 6)
                    guest.enter("play /mnt/cdrom0/b.wav")
                    guest.wait(rb"play: no audio device available", 6)
                    guest.send("device_add usb-audio,bus=usb.0,port=1,id=replug,audiodev=wav0")
                    guest.wait(rb"Audio: registered 'USB Audio \(UAC1\)'", 6)
                for name in ("a", "b"):
                    guest.enter("play /mnt/cdrom0/" + name + ".wav")
                    output = guest.wait(rb"Done\.|play: |PANIC|\[FATAL\]|EXCEPTION:", 7)
                    check(b"Done." in output, f"{card} {name} playback failed")
                    time.sleep(.7)
            finally:
                if proc.poll() is None:
                    try:
                        sock.sendall(b"quit\n")
                        proc.wait(timeout=4)
                    except (OSError, subprocess.TimeoutExpired):
                        proc.terminate()
                        proc.wait(timeout=4)
    return wav


def analyze(wav, *, lxe=False, wxe=False):
    """Classify both channels by spectral energy in 10 ms windows."""
    with wave.open(str(wav), "rb") as w:
        check((w.getframerate(), w.getsampwidth(), w.getnchannels()) == (48000, 2, 2),
              f"{wav} has unexpected format")
        pcm = array.array("h", w.readframes(w.getnframes()))
    if sys.byteorder != "little":
        pcm.byteswap()

    n = 480
    expected = [(400, 800), (600, 600)] if lxe else TONES + [(900, 900)]
    durations = (2000, 2000) if lxe else (600, 600, 600, 400)
    if wxe:
        expected, durations = [(400, 800)], (2000,)
    freqs = {f for pair in expected for f in pair}
    tables = {f: [[trig(math.tau * i * f / 48000) for i in range(n)]
                  for trig in (math.cos, math.sin)] for f in freqs}

    def tone(block):
        energy = sum(x * x for x in block)
        if energy < n * 100**2:
            return 0
        for f, axes in tables.items():
            power = sum(sum(x * y for x, y in zip(block, axis))**2 for axis in axes)
            if 2 * power > .94 * energy * n:
                return f
        return -1

    blocks = [tuple(tone(pcm[i + ch:i + 2 * n:2]) for ch in range(2))
              for i in range(0, len(pcm) - 2 * n + 1, 2 * n)]
    times = [10 * blocks.count(pair) for pair in expected]
    print(f"{wav.name}: {dict(zip(expected, times))} ms, "
          f"peak {max(map(abs, pcm), default=0)}/32768", flush=True)
    for pair, duration, target in zip(expected, times, durations):
        check(abs(duration - target) <= 20, f"{pair}: {duration} ms instead of {target} ms")
    known = [pair for pair in blocks if pair in expected]
    check(known == sorted(known, key=expected.index), "unexpected tone order or repeated samples")
    spans = [(0, 0), (1, 1)] if lxe else [(0, 2)]
    if wxe:
        spans = [(0, 0)]
    for first, last in spans:
        start = blocks.index(expected[first])
        stop = len(blocks) - blocks[::-1].index(expected[last])
        target = sum(durations[first:last + 1])
        check(abs(10 * (stop - start) - target) <= 20, "playback speed or gap")
    check(sum(pair != (0, 0) and pair not in expected for pair in blocks) <= 8,
          "unexpected sound or channel distortion")
    check(max(map(abs, pcm), default=0) < 32767, "clipped PCM")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--image", type=Path, default=Path("build/anyos-uefi.img"))
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--output", type=Path)
    parser.add_argument("--card", choices=CARDS)
    parser.add_argument("--lxe-result", type=Path,
                        help="analyze an offline LXE stereo and mono WAV sink from lxe_alsa.c")
    parser.add_argument("--wxe-result", type=Path,
                        help="analyze a Win64 waveOut WAV sink from winmm.c")
    args = parser.parse_args()
    if args.wxe_result:
        analyze(args.wxe_result, wxe=True)
        return
    if args.lxe_result:
        analyze(args.lxe_result, lxe=True)
        return
    args.image = args.image.resolve(strict=True)
    work = (args.output or Path(tempfile.mkdtemp(prefix="audio-", dir="build"))).resolve()
    work.mkdir(parents=True, exist_ok=True)
    print(work, flush=True)
    make_iso(work)
    for card in ([args.card] if args.card else CARDS):
        analyze(play(args, work, card))
        print(f"PASS {card}", flush=True)


if __name__ == "__main__":
    main()
