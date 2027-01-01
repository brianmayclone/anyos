# SPDX-License-Identifier: MIT
"""Parts of AMD's built-in graphics that answer the driver, for amd_raphael.py.

Written after the open driver of Linux (amdgpu, MIT): the translation of addresses
says that it has forgotten old ones, the command processor copies in the memory of
the card, the security processor and the one for the clocks answer commands.

The security processor here accepts everything and checks nothing. It loads no
firmware. So it says how far the driver comes, and nothing about what a real one
would accept.
"""
import struct

# Translation: 18 places each to forget addresses. Request, answer and the distance to the next
FORGET = ((0x287F, 0x2891, 1), (0x1AA01, 0x1AA02, 5))
PLACES = 18
TABLE_LOW, TABLE_HIGH, TABLE_CONTROL = 0x28C7, 0x28C8, 0x285C
START_LOW, START_HIGH = 0x28E7, 0x28E8
# Copy by the command processor: from, to, number of bytes
FROM, TO, COPY = 0xC064, 0xC066, 0xC0E8
# Security processor: command, write pointer, address and size of the ring
COMMAND, WRITTEN, RING, RING_BYTES = 0x16080, 0x16083, 0x16085, 0x16087
READY = 1 << 31
MAKE_RING, DROP_RINGS, DROP_RING = 2, 3, 12
FRAME, RESULT = 64, 864
LOAD_LIST = 0x20  # answers how much memory the firmware needs
START_GRAPHICS = 0x21  # all firmware is there, start with it
# Graphics core: its controller runs, its firmware is loaded, and the request to keep still for a moment
CONTROLLER, LOADED, LOADED_BIT, KEEP_STILL = 0xEC00, 0xEE8D, 1 << 31 | 1, 0xECA0
# Clocks: state of the firmware and the mailbox
RUNNING = 0x3B10024
QUESTION_INTERFACE = 0x19
PLACE_HIGH, PLACE_LOW, GIVE_TABLE, ABILITIES = 0xB, 0xC, 0xD, 0x10
INTERFACE = 5
# The second mailbox, for the picture: message, answer and argument
SHOW_MAIL, SHOW_ANSWERED, SHOW_RESULT = 0x3B1050C, 0x16266, 0x16265
SHOW_VERSION, SHOW_DTB, SHOW_HIGH, SHOW_LOW, SHOW_TABLE, SHOW_DP = 2, 9, 0xE, 0xF, 0x10, 0x13
DP_CLOCK = 600  # MHz
CLOCK_LIST = 4  # number of the table
# Counting, limits and the changing clocks are on, and nothing that saves power
ENABLED = sum(1 << bit for bit in (*range(11), 31, 36, 41, 44, 45, 46))
# Steps, lowest and highest of: picture data, picture, scaling, rest, two of video, voltage
LISTS = ((4, 400, 1200), (4, 400, 1200), (4, 400, 1200), (4, 400, 1200), (4, 400, 1200), (4, 400, 1000), (4, 2800, 3600))
MEMORY_STEPS = 4
BASE, TOP, OFFSET = 0x1A8EC, 0x1A8ED, 0x1A8D7


def clock_list():
    """Table of the clocks in MHz, made up and rising: no values of a real card"""
    def steps(first, last, number):
        return [first + (last - first) * i // (number - 1) for i in range(number)]
    words = []
    for count, first, last in LISTS:
        words += steps(first, last, count)
    for clock, voltage in zip(steps(1000, 1800, MEMORY_STEPS), steps(2800, 3600, MEMORY_STEPS)):
        words += [clock, clock, voltage]
    return struct.pack(f"<{len(words)}I8B2I", *words, LISTS[0][0], LISTS[1][0], LISTS[3][0], LISTS[4][0],
                       MEMORY_STEPS, 0, 0, 0, 400, 2200)


class Parts:
    """Needs the registers `v`, the memory `memory` and `ram` of the computer: address, size, bytes"""
    done = ring = ring_size = 0
    table = show_table = 0

    def place(self, address):
        """Bytes and place in them of an address that the card uses"""
        low = self.v.get(BASE, 0) << 24
        if low <= address < low + len(self.memory):
            return self.memory, address - low
        start = (self.v.get(START_HIGH, 0) << 32 | self.v.get(START_LOW, 0)) << 12
        table = self.v.get(TABLE_HIGH, 0) << 32 | self.v.get(TABLE_LOW, 0)
        if not self.v.get(TABLE_CONTROL, 0) & 1 or address < start or not table & 1:
            return None
        at = (table & 0xFFFFFFFFF000) - (self.v.get(OFFSET, 0) << 24) + (address - start >> 12) * 8
        if not 0 <= at <= len(self.memory) - 8:
            return None
        entry = struct.unpack_from("<Q", self.memory, at)[0]
        page = entry & 0xFFFFFFFFF000 | address & 0xFFF
        if not entry & 1:
            return None
        if not entry & 2:
            page -= self.v.get(OFFSET, 0) << 24
            return (self.memory, page) if 0 <= page < len(self.memory) else None
        return next(((m, page - a) for a, size, m in self.ram if a <= page < a + size), None)

    def get(self, address, form):
        found = self.place(address)
        return struct.unpack_from(form, *found) if found else None

    def put(self, address, form, *values):
        found = self.place(address)
        if found:
            struct.pack_into(form, *found, *values)
        return bool(found)

    def pair(self, at):
        return self.v.get(at + 1, 0) << 32 | self.v.get(at, 0)

    def written(self, at, value):
        """After a register has been written"""
        for request, answer, distance in FORGET:
            if 0 <= at - request < PLACES * distance and (at - request) % distance == 0:
                self.v[answer + at - request] = value & 0xFFFF
        if at == KEEP_STILL:
            self.v[at] = value & ~1  # done
        if at == COPY:
            source, target, size = self.place(self.pair(FROM)), self.place(self.pair(TO)), value & 0x3FFFFFF
            if source and target:
                target[0][target[1]:target[1] + size] = source[0][source[1]:source[1] + size]
            else:
                self.note("no", at, value)
        elif at == COMMAND:
            if value >> 16 & 15 in (MAKE_RING, DROP_RINGS, DROP_RING):
                self.done = self.v[WRITTEN] = 0
                # Another ring of the same processor uses the same registers afterwards.
                self.ring, self.ring_size = self.pair(RING), self.v.get(RING_BYTES, 0) // 4
            self.v[at] = value & 0x7FFF0000 | READY
        elif at == WRITTEN:
            self.commands(value)

    def show_asked(self, question, version):
        """The same for the picture. A clock that is set comes back as it is."""
        argument = self.v.get(SHOW_RESULT, 0)
        self.note("show", question, argument)
        if question == SHOW_VERSION:
            self.v[SHOW_RESULT] = version
        elif question in (SHOW_DTB, SHOW_DP):
            self.v[SHOW_RESULT] = DP_CLOCK
        elif question == SHOW_HIGH:
            self.show_table = argument << 32
        elif question == SHOW_LOW:
            self.show_table = self.show_table & ~0xFFFFFFFF | argument
        elif question == SHOW_TABLE:
            data, found = clock_list(), self.place(self.show_table)
            if argument == CLOCK_LIST and found:
                found[0][found[1]:found[1] + len(data)] = data
            else:
                self.note("no", question, argument)
        self.v[SHOW_ANSWERED] = 1

    def asked(self, question, result):
        """A question to the processor for the clocks. The argument is where the answer goes."""
        argument = self.v.get(result, 0)
        self.note("ask", question, argument)
        if question == QUESTION_INTERFACE:
            self.v[result] = INTERFACE
        elif question == PLACE_HIGH:
            self.table = argument << 32
        elif question == PLACE_LOW:
            self.table = self.table & ~0xFFFFFFFF | argument
        elif question == GIVE_TABLE:
            data, found = clock_list(), self.place(self.table)
            if argument == CLOCK_LIST and found:
                found[0][found[1]:found[1] + len(data)] = data
            else:
                self.note("no", question, argument)
        elif question == ABILITIES:
            self.v[result] = ENABLED >> 32 * (argument & 1) & 0xFFFFFFFF

    def commands(self, until):
        ring, size = self.ring, self.ring_size
        while size and self.done != until % size:
            frame = self.get(ring + self.done * 4, "<6I")
            self.done = (self.done + FRAME // 4) % size
            if not frame:
                return self.note("no", WRITTEN, until)
            buffer, fence = frame[1] << 32 | frame[0], frame[4] << 32 | frame[3]
            command = self.get(buffer + 8, "<I")
            self.note("sc", command[0] if command else 0xFFFFFF, frame[5])
            part = self.get(buffer + 36, "<2I") if command == (6,) else None  # firmware: size and kind
            if part:
                self.note("fw", part[1], part[0])
            if command == (START_GRAPHICS,):
                self.v[CONTROLLER], self.v[LOADED] = 1, LOADED_BIT
            # No fault, and for the list of firmware 4 MiB
            self.put(buffer + RESULT, "<5I", 0, 1, 0, 0, 4 << 20 if command == (LOAD_LIST,) else 0)
            self.put(fence, "<I", frame[5])
        return None
