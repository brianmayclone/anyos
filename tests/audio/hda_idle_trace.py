# SPDX-License-Identifier: MIT
"""Check all stream starts and stops on a single QEMU intel-hda controller."""
import re


def stream_events(lines):
    events = []
    for line in lines:
        match = re.search(r"st #(\d+): (start|stop)\b", line)
        if match:
            events.append((int(match[1]), match[2]))
    return events


def verify_input_only(lines, *, runs=1):
    """Require sufficient cursor progress separately for each input DMA run."""
    from playback import hda_cursors

    events = [line[line.index("st #"):].strip() for line in lines
              if re.search(r"st #\d+: (start|stop)\b", line)]
    if runs < 1 or events != ["st #0: start 2 (ring buf 65536 bytes)", "st #0: stop 2"] * runs:
        raise ValueError("unexpected capture-only DMA sequence")
    try:
        totals, overruns = hda_cursors(lines, capture=True)
    except RuntimeError as exc:
        raise ValueError(str(exc)) from exc
    if len(totals) != runs or any(n < 60000 * 4 for n in totals) or overruns:
        raise ValueError(f"input DMA bytes {totals}, overruns {overruns}")
    print("HDA input LPIB bytes", *totals, "no output DMA")


def verify(lines, *, deny=False):
    events = stream_events(lines)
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


def verify_input_release(tail, output_bytes):
    """QEMU duplex codec 1af4:0022 uses ADC 4 and input pin 5."""
    if output_bytes:
        raise ValueError("unexpected playback bytes during capture")
    # Disconnect the converter and disable the input pin before any gain reads.
    if tail[:2] != [0x00470600, 0x00570700] or any(v != 0x004b2000 for v in tail[2:]):
        raise ValueError("unexpected codec commands after input stop")


def verify_denial(lines, output_bytes):
    """No stream may run before or after rejecting the isolated request."""
    if output_bytes or stream_events(lines):
        raise ValueError("unexpected audio activity during denial")
    controls = re.compile(r"(read|write) +(IN|OUT)(\d+) CTL +: 0x([0-9a-fA-F]+)")
    initialized = False
    for line in lines:
        match = controls.search(line)
        if match:
            if int(match[4], 16) & 2:
                raise ValueError("HDA stream RUN bit during denial")
            if match.groups()[:3] == ("read", "OUT", "4"):
                initialized = True
        if "hda_audio_overrun" in line:
            raise ValueError("unexpected overrun during denial")
    if not initialized:
        raise ValueError("missing HDA stream control trace")
