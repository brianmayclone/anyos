#!/usr/bin/env python3
"""Install stock Debian Audacity, play a two-tone WAV and verify a cut/export."""
from array import array
import math
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import wave

from linux_gui import boot, parser, stage
from qmp_mouse import pointer
from run import check
from selfhost.extract import extract

RATE = 48000


def prepare(root, opt):
    subprocess.run(["cc", "-static", "-O2", Path(__file__).with_name("linux_sysv.c"),
                    "-o", opt / "ipc-test"], check=True)
    with wave.open(str(opt / "tone.wav"), "wb") as target:
        target.setparams((1, 2, RATE, 0, "NONE", "NONE"))
        samples = array("h", (int(18000 * math.sin(2 * math.pi * (220 if i < 2*RATE else 440)
                                                    * i / RATE)
                                  * (.65 + .26 * math.sin(4 * math.pi * i / RATE)))
                              for i in range(4*RATE)))
        if sys.byteorder != "little":
            samples.byteswap()
        target.writeframes(samples.tobytes())


def read_pcm(path, channels):
    with wave.open(str(path), "rb") as wav:
        check((wav.getframerate(), wav.getnchannels(), wav.getsampwidth()) == (RATE, channels, 2),
              f"unexpected PCM format in {path}")
        data = array("h", wav.readframes(wav.getnframes()))
    if sys.byteorder != "little":
        data.byteswap()
    return data[::channels]


def frequency(pcm, expected):
    check(len(pcm) >= RATE // 2 and max(pcm) > 500, "missing audio samples")
    crossings = sum(a <= 0 < b for a, b in zip(pcm, pcm[1:]))
    hz = crossings * RATE / len(pcm)
    print(f"{len(pcm)} frames at {hz:.1f} Hz", flush=True)
    check(abs(hz - expected) < 3, f"expected {expected} Hz")


def check_files(disk, output):
    edited = output / "edited.wav"
    extract(disk, "/System/var/lxe/rootfs/home/lxe-0/edited.wav", edited)
    audio = read_pcm(edited, 1)
    check(abs(len(audio) - 2*RATE) < RATE // 30, "unexpected duration after cut")
    frequency(audio[RATE//4:RATE+RATE//2], 440)
    playback = read_pcm(output / "playback.wav", 2)
    start = next((i for i, value in enumerate(playback) if abs(value) > 500), None)
    check(start is not None, "silent AC97 recording")
    for offset, hz in [(0, 220), (2*RATE, 440)]:
        pos = start + offset + RATE//2
        frequency(playback[pos:pos+RATE], hz)


def install(guest):
    ipc = guest.command("lxe run /opt/ipc-test")
    check(b"linux-ipc: PASS" in ipc, "System V IPC or loopback failure")
    result = guest.command("lxe apt install -y audacity", 1500)
    check(b"installed /Applications/Audacity.app" in result, "Finder entry missing")
    result = guest.command("lxe apps")
    check(b"installed /Applications/Audacity" not in result, "duplicate launcher")
    guest.command("sync")


def wait_for_waveform(guest):
    # The welcome dialog can close before the importer has drawn the track.
    # Check the sample fill inside the track area before sending playback.
    path = guest.log.with_suffix(".ppm")
    try:
        for _ in range(90):
            guest.send(f'screendump "{path}"')
            frame = path.read_bytes().split(b"\n", 3)[-1]
            if frame[180*1024*3:330*1024*3].count(bytes((100, 100, 220))) > 10000:
                guest.screenshot("waveform")
                return
            time.sleep(.25)
        guest.screenshot("import-failed")
        raise TimeoutError("no audio waveform after import")
    finally:
        path.unlink(missing_ok=True)


def exercise(guest, qmp):
    guest.enter("lxe gui audacity /opt/tone.wav")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=506x434", 180)
    time.sleep(4)
    with pointer(guest, qmp) as click:
        click((718, 605), "down", "up")
        wait_for_waveform(guest)
        guest.key("spc")
        time.sleep(7)
        # 1024x768: place the cursor at the two second mark, then cut
        # everything to its left. A one-pixel difference is about 5 ms.
        click((563, 258), "down", "up")
        guest.key("shift-home")
        time.sleep(.6)
        guest.key("ctrl-k")
        time.sleep(1)
        guest.screenshot("cut")
        guest.key("ctrl-shift-e")
        time.sleep(4)
        guest.screenshot("export")
        guest.enter("edited")
        time.sleep(3)
        click((667, 611), "down", "up")
        guest.wait(rb"edited.wav size=[1-9]\d+ entry_dirty=true durable=true", 60)
        time.sleep(1)
        guest.key("ctrl-q")
        time.sleep(1)
        click((427, 433), "down", "up")
    result = guest.wait(guest.done, 60)
    check(b"[ERROR]" not in result, "editor failed to exit")
    if re.search(rb"Signal:\s+139", guest.log.read_bytes()):
        print("Warning: plug-in helper fault reported, check the guest log", flush=True)
    # Wait for the shell to regain keyboard focus after the GUI process exits.
    time.sleep(1)
    guest.command("sync")


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    check(not args.image, "This test writes to a new, disposable disk")
    args.audio_capture = args.output / "playback.wav"
    disk = stage(args, prepare)
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        with boot(args, disk, install=True, qmp=qmp) as guest:
            install(guest)
            exercise(guest, qmp)
    check_files(disk, args.output)
    print("Audacity playback and export PASS")


if __name__ == "__main__":
    main()
