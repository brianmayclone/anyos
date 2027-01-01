# SPDX-License-Identifier: MIT
"""The part for the picture in AMD's built-in graphics, for amd_raphael.py.

Written after the open driver of Linux (amdgpu, MIT: dmub_dcn31.c, dcn31_hwseq.c and
their headers). Switches for power say at once that they are done. The processor for the
picture starts when it is let go and takes every command without doing anything. No
display is attached. So it says how far the driver comes, and nothing about a real card.
"""
BASE = 0x34C0
# Switches of four layers of the picture and of three compressors. The state follows each.
SWITCHES = [BASE + at for at in (0x80, 0x82, 0x84, 0x86, 0x89, 0x8B, 0x8D)]
OFF, IS_OFF, SHALL_BE_OFF = 1 << 8, 2 << 30, 1 << 28
ABILITIES, HAS_PROCESSOR = BASE + 0xCA, 1 << 16
WRITTEN, TAKEN = BASE + 0x1D6, BASE + 0x1D7
STATE, ANSWER = BASE + 0x1E3, BASE + 0x1EA
CONTROL, MESSAGE, RESET = BASE + 0x1F6, BASE + 0x1F8, BASE + 0x200
ENABLED, WAITS = 1 << 16, 1 << 20
STARTED = 3  # firmware of the driver, and its mailbox is ready
STOP, STOPPED = 2, 0xDEADDEAD
# Four readers of pictures: once dark, no question to the memory is open and none comes.
READERS, DARK, QUIET = [BASE + 0x5F3 + 0xDC * i for i in range(4)], 1, 2 | 8
# A clock that is switched on runs: what switches it on, and what says so
CLOCKS = {BASE + 0x1B86: (1, 1 << 8), BASE + 0x1ACF: (2, 4)}
AT_START = {ABILITIES: HAS_PROCESSOR, RESET: 1}


def written(card, at, value):
    """After a register has been written"""
    v = card.v
    if at in SWITCHES:
        v[at + 1] = IS_OFF | SHALL_BE_OFF if value & OFF else 0
    elif at in READERS:
        v[at] = value & ~QUIET | (QUIET if value & DARK else 0)
    elif at in CLOCKS:
        on, runs = CLOCKS[at]
        v[at] = value & ~runs | (runs if value & on else 0)
    elif at in (CONTROL, RESET):
        runs = v.get(CONTROL, 0) & ENABLED and not v.get(RESET, 0) & 1
        if runs and not v.get(STATE, 0):
            v[STATE] = STARTED
            card.note("show", at, STARTED)
    elif at == WRITTEN:
        v[TAKEN] = value
    elif at == MESSAGE and value >> 28:
        v[at] = value & 0x0FFFFFFF  # has been read
        stop = value >> 16 & 0xFFF == STOP
        v[ANSWER] = STOPPED if stop else 0
        if stop:
            v[CONTROL] = v.get(CONTROL, 0) | WAITS
