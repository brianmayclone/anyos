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


def verify_input_only(lines, *, runs=1, guest_log=None, pause=False, brief=False, numbered_pause=False, overtake=False):
    skipped = verify_input_runs(lines, runs=runs, guest_log=guest_log, duplex=False,
                                pause=pause or numbered_pause or overtake, brief=brief, overtake=overtake)
    if numbered_pause or overtake:
        from hda_sequence import verify_gap
        verify_gap(guest_log, skipped, exact=overtake)
    elif pause and not skipped:
        raise ValueError("unchanged cursor requires a numbered source")
    return skipped


def verify_input_runs(lines, *, runs, guest_log, duplex, pause=False, brief=False, overtake=False):
    """Check input independently of OUT4, which duplex tests validate separately."""
    from playback import hda_cursors

    events = [line[line.index("st #"):].strip() for line in lines
              if re.search(r"st #\d+: (start|stop)\b", line)]
    if duplex:
        events = [event for event in events if not event.startswith("st #4: ")]
    if runs < 1 or events != ["st #0: start 2 (ring buf 65536 bytes)", "st #0: stop 2"] * runs:
        raise ValueError("unexpected input DMA sequence")
    # A stray RUN write can be visible even when QEMU never starts a stream.
    stops = 0
    for line in lines:
        if "st #0: stop " in line:
            stops += 1
        ctl = re.search(r"(?:read|write) +((?:IN|OUT)\d+) CTL +: 0x([0-9a-fA-F]+)", line)
        if ctl and duplex and ctl[1] == "OUT4":
            continue
        if ctl and int(ctl[2], 16) & 2 and (ctl[1] != "IN0" or stops == runs):
            raise ValueError("unexpected stream RUN during capture")
    copied = []
    pause_seen = False
    primed = False
    skipped = 0
    brief_checked = False
    if brief:
        short = re.findall(rb"^HDA brief frames=(\d+) elapsed=(\d+) bytes=(\d+)\r?$", guest_log or b"", re.M)
        if pause or runs != 1 or len(short) != 1 or not 100 <= int(short[0][1]) < 300:
            raise ValueError("missing or invalid short pause")
    if pause:
        marks = re.findall(rb"^HDA pause frames=(\d+) elapsed=(\d+) empty\r?$", guest_log or b"", re.M)
        if runs != 1 or len(marks) != 1:
            raise ValueError("missing or invalid input pause")
        elapsed = int(marks[0][1])
        if (overtake and not 230 <= elapsed <= 300) or (not overtake and elapsed <= 300):
            raise ValueError("missing or invalid input pause")

    def advance(ring, produced, reads):
        # One cursor read per guest read. A full lap between samples or a
        # time-based discard cannot be reconstructed from LPIB alone.
        if reads == 0:
            copied.append(0)
        nonlocal skipped, brief_checked, pause_seen, primed
        tail = copied[-1] + skipped
        available = produced - tail
        if pause and not pause_seen and copied[-1] >= 12000 * 4:
            if overtake and not primed:
                primed = True
            else:
                valid = available > ring if overtake else 0 <= available <= ring - 4096
                if copied[-1] != int(marks[0][0]) * 4 or not valid:
                    raise ValueError("unexpected pause boundary or backlog")
                pause_seen = True
                skipped = available
                print("HDA paused read", reads + 1, "observed skipped bytes", skipped)
                return
        if not 0 <= available <= ring - 4096:
            raise ValueError(f"input backlog {available} outside safe range at read {reads + 1}")
        if copied[-1] >= 60000 * 4:
            raise ValueError(f"input replay reached {tail} bytes before read {reads + 1}")
        count = min(available, 4096, ring - tail % ring)
        if brief and not brief_checked and copied[-1] >= 12000 * 4:
            if copied[-1] != int(short[0][0]) * 4 or count == 0 or count != int(short[0][2]):
                raise ValueError("unexpected short pause read")
            brief_checked = True
            print("HDA resumed read", reads + 1, "available", available, "copied", count)
        copied[-1] += count

    try:
        totals, overruns = hda_cursors(lines, capture=True,
                                      on_progress=advance if guest_log is not None else None)
    except RuntimeError as exc:
        raise ValueError(str(exc)) from exc
    if len(totals) != runs or any(n < 60000 * 4 for n in totals) or overruns:
        raise ValueError(f"input DMA bytes {totals}, overruns {overruns}")
    if guest_log is not None:
        # The supervisor also quotes its child's report after the wait status.
        frames = re.findall(rb"^HDA synthetic frames=(\d+) edges=\d+\r?$", guest_log, re.M)
        if (pause and not pause_seen) or (brief and not brief_checked):
            raise ValueError("missing paused read")
        if copied != [int(n) * 4 for n in frames] or any(n < 240000 for n in copied):
            raise ValueError(f"capture reads disagree: {copied} bytes, {frames} frames")
        print("HDA copied bytes", copied, "pending at last read", [a-b-skipped for a,b in zip(totals, copied)])
    print("HDA input LPIB bytes", *totals, "duplex" if duplex else "no output DMA")
    return skipped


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


def verify_capture(lines, data, *, deny=False, guest_log=None):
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
    if not deny and guest_log is not None:
        try:
            verify_input_runs(lines, runs=1, guest_log=guest_log, duplex=True)
        except ValueError as exc:
            errors.append(str(exc))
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


def verify_termination(log):
    """Match both native probe spawns, blocking wait status and supervisor exit."""
    probes = list(re.finditer(rb"spawn: '/System/bin/hdaprobe' -> T(\d+) ", log))
    if len(probes) != 2 or probes[0][1] == probes[1][1]:
        raise ValueError("expected distinct supervisor and recording child")
    parent, child = (m[1] for m in probes)
    markers = (rb"HDA child " + child + rb" status 4294967294\b",
               rb"PASS HDA child terminated",
               rb"lxe exit: tid=" + parent + rb" parent=\d+ code=0\b")
    offset = probes[1].end()
    for pattern in markers:
        matches = list(re.finditer(pattern, log))
        if len(matches) != 1 or matches[0].start() < offset:
            raise ValueError("missing, repeated or out-of-order recording process result")
        offset = matches[0].end()
