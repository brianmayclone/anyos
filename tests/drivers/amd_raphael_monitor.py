# SPDX-License-Identifier: MIT
"""A DisplayPort monitor at AMD's built-in graphics, for amd_raphael.py --monitor.

Written after the open driver of Linux (amdgpu, MIT: dce_aux.c, dcn31_resource.c and their
headers). The hot plug line says that something is there, and the channel for short
messages reaches the monitor of the Intel model. The link counts as trained at once.
Whether a real monitor shows a picture is not to be seen here.
"""
from intel_gpu import Monitor

BASE = 0x34C0
PLUG, PLUG_STEP = BASE + 0x1F14, 8
THERE = 1 << 1 | 1 << 4  # sensed, and still so after the wait
CHANNEL, CHANNEL_STEP = BASE + 0x1F50, 0x1C
GO, RIGHTS, INTERRUPT, STATUS, DATA = CHANNEL + 1, CHANNEL + 2, CHANNEL + 3, CHANNEL + 4, CHANNEL + 6
RESET, RESET_DONE = 1 << 4, 1 << 5
ASK, LEAVE, GRANTED = 1 << 16, 1 << 17, 1 << 2
DONE, ACKNOWLEDGED, PLACE = 1, 1 << 1, 1 << 31


class Plugged:
    """The registers of one connector, by its number"""
    def __init__(self, card, number):
        self.card, self.monitor = card, Monitor(False)
        self.shift, self.at, self.sent, self.reply = CHANNEL_STEP * number, 0, bytearray(32), bytearray(32)
        card.v[PLUG + PLUG_STEP * number] = THERE

    def read(self, at):
        """The value of a register of the channel, or None"""
        if at - self.shift != DATA:
            return None
        value = self.reply[self.at] << 8 | self.at << 16 | 1
        self.at = (self.at + 1) % 32
        return value

    def written(self, at, value):
        v, here = self.card.v, at - self.shift
        if here == CHANNEL:
            v[at] = value & ~RESET_DONE | (RESET_DONE if value & RESET else 0)
        elif here == RIGHTS:
            v[at] = value & ~(ASK | LEAVE | 3 << 2) | (GRANTED if value & ASK and not value & LEAVE else 0)
        elif here == INTERRUPT and value & ACKNOWLEDGED:
            v[at] = value & ~(ACKNOWLEDGED | 1)
            v[STATUS + self.shift] = 0
        elif here == DATA:
            if value & PLACE:
                self.at = value >> 16 & 31
            if not value & 1:
                self.sent[self.at] = value >> 8 & 255
                self.at = (self.at + 1) % 32
        elif here == GO and value & 1:
            v[at] = value & ~1
            asked = bytes(self.sent[:value >> 16 & 31])
            told = self.monitor.transfer(asked)
            self.card.note("aux", int.from_bytes(asked[:3], "big"), len(told))
            self.reply[:len(told)] = told
            v[STATUS + self.shift] = DONE | len(told) << 24
