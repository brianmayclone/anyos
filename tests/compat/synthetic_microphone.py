"""A microphone for a test machine that hears a tone from a file. No device of the
host is used. Also the answer to the question that anyOS asks before a recording."""
import array
import math
import os
from pathlib import Path
import subprocess
import sys
import time

from PIL import Image
from run import check

ALLOW = (0x15, 0x6d, 0xe1)


def microphone(folder):
    """Options for QEMU. 1 kHz, on the right side upside down, so that a program
    can tell the sides apart. What the guest plays is in FOLDER/played.raw."""
    subprocess.run([sys.executable, Path(__file__).parents[1] / "audio/synthetic.py", folder], check=True)
    one = [round(10000 * math.sin(math.tau * i / 48)) for i in range(48)]
    (folder / "tone.raw").write_bytes(array.array("h", [v for s in one for v in (s, -s)]).tobytes() * 60000)
    with open(folder / "alsa.conf", "a") as config:
        config.write(f'pcm.played {{ type file slave.pcm "silent" file "{folder}/played.raw" format "raw" }}\n')
    os.environ["ALSA_CONFIG_PATH"] = str(folder / "alsa.conf")
    return ["-audiodev", "alsa,id=heard,in.dev=synth,out.dev=played,in.frequency=48000,in.channels=2,in.format=s16,"
            "out.frequency=48000,out.channels=2,out.format=s16",
            "-device", "intel-hda", "-device", "hda-duplex,audiodev=heard,mixer=on"]


def answer(guest, mouse, folder, name, allow=True):
    """Click on a button of the question, once it is on the screen."""
    for _ in range(40):
        time.sleep(.5)
        guest.screenshot(name)
        picture = Image.open(folder / f"verify-{name}.png").convert("RGB")
        (w, h), pixels = picture.size, picture.load()
        blue = [(x, y) for y in range(h // 2) for x in range(w * 2 // 3, w) if pixels[x, y] == ALLOW]
        if len(blue) > 1000:
            left, top = min(x for x, _ in blue), min(y for _, y in blue)
            time.sleep(.7)  # The button does not react at once, against accidents.
            mouse((left + (60 if allow else -60), top + 15), "left-down", "left-up")
            return
    check(False, f"no question for {name}")
