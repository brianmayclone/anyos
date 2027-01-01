#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Reads the lines `NT heads:` of a test kernel (drivers/nt/wddm/headstate.rs): whether a picture
goes out, and what differs between two logs, such as one with a picture that somebody saw and
one that stayed black.

    python3 tests/drivers/nt/headstate.py seen.log [black.log]
    python3 tests/drivers/nt/headstate.py --self-test
"""
import re
import sys

NAMES = {0x000: "PROCAMP", 0x004: "CONTROL_OUTPUT_RESOURCE", 0x008: "CONTROL", 0x04c: "VIEWPORT_SIZE_IN",
         0x058: "VIEWPORT_SIZE_OUT", 0x064: "RASTER_SIZE", 0x078: "OVERSCAN_COLOR", 0x080: "HDMI_CTRL",
         0x158: "ADDRESS_HI_OLUT", 0x15c: "ADDRESS_LO_OLUT", 0x240: "OCSC0CONTROL", 0x280: "OLUT_CONTROL",
         0x284: "OLUT_FP_NORM_SCALE", 0x29c: "OCSC1CONTROL"}
PLANES = {0x224: "SIZE", 0x228: "STORAGE", 0x22c: "PARAMS", 0x230: "PITCH", 0x290: "POINT_IN", 0x298: "SIZE_IN",
          0x2a4: "SIZE_OUT", 0x2ec: "COMPOSITION_CONTROL", 0x2f0: "CONSTANT_ALPHA", 0x2f4: "FACTOR_SELECT",
          0x308: "PRESENT_CONTROL", 0x440: "ILUT_CONTROL"}


def name(at):
    if at >= 0x690000:
        window, place = divmod(at - 0x690000, 0x1000)
        return f"window {window} {PLANES.get(place, hex(place))}"
    at -= 0x688000
    if at >= 0x2000:
        head, place = divmod(at - 0x2000, 0x800)
        return f"head {head} {NAMES.get(place, hex(place))}"
    return f"window {(at - 0x1000) // 0x80} owner" if at >= 0x1000 else f"output {(at - 0x300) // 0x20} CONTROL"


def read(text):
    """States by number, and the settings at the end of each number that has some"""
    states, settings = {}, {}
    for number, what in re.findall(r"NT heads: (\d+) (.*)", text):
        if what.startswith("refused"):
            print("REFUSED:", what)
        elif what.startswith("set"):
            settings.setdefault(int(number), {}).update(
                (int(a, 16), int(b, 16)) for a, b in re.findall(r"([0-9a-f]+)=([0-9a-f]+)", what))
        else:
            states[int(number)] = [tuple(int(x, 16) for x in h) for h in re.findall(
                r"head \d+ ([0-9a-f]+) ([0-9a-f]+) ([0-9a-f]+) ([0-9a-f]+)", what)]
    return states, settings


def tell(states):
    for number, heads in sorted(states.items()):
        awake = [f"head {i}: {'asleep snoozes awake ?'.split()[h[0] >> 8 & 3]}, "
                 f"{'lines go out' if h[1] != h[2] else 'NO lines'}, picture {h[2] >> 16}"
                 for i, h in enumerate(heads) if h[0] >> 8 & 3]
        yield f"{number}: " + ("; ".join(awake) or "every head sleeps")


def differ(one, two):
    for at in sorted(one.keys() | two.keys()):
        if one.get(at, 0) != two.get(at, 0):
            yield f"{name(at)}: {one.get(at, 0):x} | {two.get(at, 0):x}"


def main():
    if sys.argv[1:] == ["--self-test"]:
        a = "NT heads: 0 core 000b0000, head 0 00000200 00010005 00010009 1, head 1 00000000 0 0 0\nNT heads: 0 set 688300=101 68a064=46501 690224=3"
        states, settings = read(a)
        assert list(tell(states)) == ["0: head 0: awake, lines go out, picture 1"]
        _, other = read(a.replace("688300=101 ", ""))
        assert list(differ(settings[0], other[0])) == ["output 0 CONTROL: 101 | 0"]
        assert name(0x68a064) == "head 0 RASTER_SIZE" and name(0x691224) == "window 1 SIZE"
        return print("headstate: ok")
    logs = [read(open(f, errors="replace").read()) for f in sys.argv[1:]]
    for file, (states, settings) in zip(sys.argv[1:], logs):
        print(f"== {file}", *tell(states), sep="\n")
        for number, all_ in settings.items():
            print(f"settings at {number}:", *(f"{name(at)}={value:x}" for at, value in all_.items()), sep="\n  ")
    # A head that sleeps at the end has other settings than one with a picture.
    last = [[n for n in settings if any(h[0] >> 8 & 3 == 2 for h in states.get(n, []))] for states, settings in logs]
    if len(logs) == 2 and all(last):
        print("== different", *differ(*(s[max(n)] for (_, s), n in zip(logs, last))), sep="\n")


if __name__ == "__main__":
    main()
