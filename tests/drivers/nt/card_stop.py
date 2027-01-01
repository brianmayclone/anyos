# SPDX-License-Identifier: MIT
"""Lets the driver of a real card stop it, before the VM ends.

A VM that ends in the middle of that takes the card away from a driver that works with
it. So nothing here ends early: only the exit of this very live_start counts, not that
of the program before it, and a driver that has not stopped gets its time.

A program that hangs may keep the keyboard, and then no command arrives. So `guard`
starts something in the guest beforehand that stops the card when the time is over. That
saves the card, but it is no stop that a user could ask for, so it does not count as one.
"""
import re
import time

COMMAND = "live_start stop /System/gfx/order-live"
STOPPED = b"NT display: stopped with "
CUT_OFF = b"NT display: the driver did not stop its card, it is cut off"
# After the end of the run, so that the usual stop comes first. With the 40 s of the
# kernel it is still within PATIENCE.
LATER = 20
# The kernel cuts a driver off after 40 s, and under load later.
PATIENCE = 90
# The window of a program that has just ended has the keyboard for a moment longer, and
# then the first letters are lost. So the command is typed up to three times.
TRIES, AGAIN = 3, 15
# Brings the first window to the front, whatever has the keyboard. It is the terminal.
TERMINAL = "ctrl-f1"

# STATUS_DEVICE_REMOVED, what programs hear once the card has left them
GONE = b" 0xc00002b6"


def too_late(text, asked=None):
    """Whether a program passed only because its card was taken away. Until then it may
    have waited for ever. `asked`: how long the log was when the stop was asked for"""
    for passed in re.finditer(rb"PROBE PASS([^\r\n]*)", text):
        before = text[:passed.start()]
        gone = any(sign in before for sign in (GONE, STOPPED, CUT_OFF))
        if gone or b"after a loss" in passed[1] or (asked is not None and passed.start() >= asked):
            return True
    return False


def guard(guest, seconds):
    """Before the first program. `seconds`: how long the programs may run"""
    before = guest.log.stat().st_size
    guest.enter(f"live_start after {int(seconds) + LATER} stop /System/gfx/order-live &")
    end = time.monotonic() + 15
    while b"spawn: '/System/bin/live_start' -> " not in guest.log.read_bytes()[before:]:
        if time.monotonic() > end or guest.process.poll() is not None:
            raise RuntimeError("nothing would stop the card if a program hangs")
        time.sleep(.2)


def stop(guest, turn, *, patience=PATIENCE, clock=time.monotonic, sleep=time.sleep):
    """For the `turn`th time. Returns whether the driver did it, and that in words."""
    begin = clock()
    before = guest.log.stat().st_size
    wrong = own = ended = None
    tries = typed = since = 0

    def enter():
        nonlocal wrong, tries, typed, since
        sleep(1)
        tries, typed, since = tries + 1, guest.log.stat().st_size, clock()
        try:
            guest.key(TERMINAL)
            if tries > 1:
                # A program in the foreground keeps the shell from reading.
                guest.key("ctrl-c")
            sleep(.5)
            guest.enter(COMMAND)
        except Exception as error:
            wrong = f"not typed: {error}"

    enter()
    while clock() - begin < patience and guest.process.poll() is None:
        text = guest.log.read_bytes()
        new = text[before:]
        own = re.search(rb"spawn: '/System/bin/live_start' -> T(\d+) ", new)
        lost = b"sys_spawn: FAILED" in text[typed:] or clock() - since > AGAIN
        if not own and lost and tries < TRIES and b"stopped: true" not in new:
            enter()
            continue
        ended = ended or own and re.search(rb"lxe exit: tid=%s parent=\d+ code=(\d+) " % own[1], new)
        # The guard was faster, or nothing that was typed has arrived.
        ended = ended or re.search(rb"stopped: true()", new)
        # Also if it was the kernel that gave up, its threads have to be gone first.
        if ended and (text.count(STOPPED) + text.count(CUT_OFF) >= turn):
            break
        sleep(.2)
    took = clock() - begin
    text = guest.log.read_bytes()
    clean = bool(ended) and ended[1] in (b"0", b"") and text.count(STOPPED + b"0x0") == turn and CUT_OFF not in text
    if clean and not own:
        return False, f"NOT STOPPED by the command, which never ran, but by the guard after {took:.1f} s"
    if clean:
        return True, f"stopped by its driver in {took:.1f} s"
    try:
        guest.screenshot("not-stopped")
    except Exception as error:
        wrong = wrong or f"no picture: {error}"
    how = [f"the command gave {ended[1].decode() or 0}" if ended else "the command did not end",
           "cut off" if CUT_OFF in text else "no word from the driver" if text.count(STOPPED) < turn else "with an error"]
    return False, f"NOT STOPPED by its driver in {took:.1f} s: " + ", ".join(how + [wrong] * bool(wrong))
