# SPDX-License-Identifier: MIT
"""Check all stream starts and stops on a single QEMU intel-hda controller."""
import re


def verify(lines, *, deny=False):
    events = []
    for line in lines:
        match = re.search(r"st #(\d+): (start|stop)\b", line)
        if match:
            events.append((int(match[1]), match[2]))
    output = [(4, "start"), (4, "stop")]
    expected = output * 3 if deny else output + [(0, "start")] + output + [(0, "stop")] + output
    if events != expected:
        raise ValueError(f"unexpected HDA DMA sequence {events}")


def verify_output(data):
    """Check both channels and every frame, allowing silence between bursts."""
    from itertools import groupby
    from struct import iter_unpack

    signs = []
    for left, right in iter_unpack("<hh", data):
        if left != right:
            raise ValueError("different HDA output channels")
        signs.append((left > 0) - (left < 0))
    sounds = [list(group) for active, group in groupby(signs, bool) if active]
    if [len(sound) for sound in sounds] != [9600] * 3:
        raise ValueError(f"unexpected HDA burst lengths {[len(sound) for sound in sounds]}")
    for sound, period in zip(sounds, (96, 64, 48)):
        if any(sign != (1 if i % period < period // 2 else -1)
               for i, sign in enumerate(sound)):
            raise ValueError("unexpected HDA waveform")


def verify_capture(lines, data, *, deny=False):
    """Report DMA and sink failures independently, including split streams."""
    from playback import hda_cursors

    errors = []
    try:
        totals, overruns = hda_cursors(lines)
    except RuntimeError as exc:
        errors.append(str(exc))
    else:
        print("HDA output LPIB bytes", totals, "codec overruns", overruns)
        # LPIB includes silent drain. The lower bound cannot prove delivery.
        if len(totals) != 3 or any(n < 9600 * 4 for n in totals):
            errors.append("missing or short output DMA run")
        if overruns:
            errors.append("codec overrun")
    for test, arg, options in ((verify, lines, {"deny": deny}), (verify_output, data, {})):
        try:
            test(arg, **options)
        except ValueError as exc:
            errors.append(str(exc))
    if errors:
        raise ValueError(", ".join(errors))
