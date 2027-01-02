# SPDX-License-Identifier: MIT
"""MT7921 and MT7922 as PCI cards for QEMU: rings and a firmware that answers.

The same dialogue as in answering_card.c. It follows the structures of the
Linux driver, so it does not show that a real card agrees.
"""
import struct
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import air  # noqa: E402
from pci_card import Card, config_space  # noqa: E402

STATUS, MASK, EVENTS, FRAMES = 0xd4200, 0xd4204, 0xd4500, 0xd4520
DOWNLOAD, COMMANDS = 16, 17
VERSION, VERSIONS = 0xf1000, {0x7961: 0x20020100, 0x7922: 0x02060001}
# The maker's drivers see 64 KiB of the inner addresses at 0xe0000: WINDOW selects which.
WINDOW, RADIO, IDENTITY = 0xfe260, 0xe2600, 0xe0200
OWNER, RESETS, STATE = 0xe0010, (0x40140, 0xf0140), 0xe00f0
ADDRESS = bytes((0x02, 0x11, 0x22, 0x33, 0x44, 0x55))


class MediaTek(Card):
    def __init__(self, chip=0x7961, trace=None):
        bars = {0: (1 << 20, 0xc), 2: (1 << 14, 0xc), 4: (1 << 12, 0xc)}
        self.chip = chip
        super().__init__(config_space(0x14c3, chip, (0x14c3, chip), 0, bars), bars, trace)
        self.reset()

    def reset(self):
        super().reset()
        self.started, self.loaded, self.waiting, self.commands, self.raised = False, 0, [], [], False
        self.search, self.later, self.air, self.beat = None, [], air.AccessPoint(self.log), None
        self.put(0x40200, self.chip)  # 0x70010200 through the window for other addresses
        self.put(VERSION, VERSIONS[self.chip])  # the maker's drivers wait for it after waking the radio part
        self.put(OWNER, 4)
        self.put(STATE, 1)  # the code in ROM runs and takes firmware

    def reading(self, bar, at, size):
        if at == IDENTITY:
            self.put(at, self.chip if self.reg(WINDOW) & 0xffff == 0x7001 else 0)

    def written(self, bar, at, size, old):
        if bar:
            return
        if at == STATUS:
            self.put(at, old & ~self.reg(at))
        elif at == OWNER:
            value = self.reg(at)
            self.put(at, 4 if value & 1 else 0 if value & 2 else old)
        elif at == RADIO:
            self.put(RESETS[1], 0 if self.reg(at) & 1 else 1 << 4 | 1)
        elif at in RESETS and self.reg(at) & 1:
            self.put(at, self.reg(at) | 1 << 4)

    def answer(self, ring, data):
        self.waiting.append((ring, data))

    # The maker's Windows drivers only take the report that belongs to their command.
    REPORTS = {0x1c: 0x10, 0x85: 0x21, 0x8a: 0xec, 0xc0: 5, 0xca: 0x44, 0xcd: 0xcd, 0xce: 0xce, 0xed: 0xed}

    def event(self, number, sequence, skip, body, extended=0):
        head = bytearray(skip)
        length = skip + len(body)
        struct.pack_into("<I", head, 0, 7 << 27 | length)
        struct.pack_into("<H", head, 24, length - 24)
        head[28], head[29] = number, sequence
        if number == 0xed:
            head[32] = {0x4f: 0x4d}.get(extended, extended)
        self.answer(EVENTS, bytes(head) + body)

    def hear(self, frame, channel=air.CHANNEL, strength=-50, peer=0x3ff):
        """A frame from the air, with the strength in the third group of its report."""
        everyone = frame[4] & 1
        words = (2 << 27 | 32 + len(frame), 1 << 13 | peer, 1 << 30 | 12 << 8,
                 channel << 8 | (3 if everyone else 1) << 16, 0, 0,
                 1 << 24 | 11, ((strength + 110) * 2) * 0x01010101)
        self.answer(FRAMES, struct.pack("<8I", *words) + frame)

    def abilities(self):
        def part(kind, data):
            return struct.pack("<II", kind, len(data)) + data
        phy = bytes((1, 1, 1, 2, 2, 0, 0, 0, 0, 0, 3, 1))
        parts = [part(7, ADDRESS + bytes(2)), part(8, phy), part(0x18, bytes((self.chip == 0x7922, 0, 0, 0)))]
        return bytes((len(parts), 0, 0, 0)) + b"".join(parts)

    def command(self, p):
        if len(p) < 48 or not p[39]:
            self.log(f"MODEL short command {p[:64].hex()}")
            return
        # The maker's drivers leave out the queue number, which marks the older form in Linux.
        sequence, legacy = p[39], p[35] & 0x80 or p[36]
        number = p[36] if legacy else p[34]
        self.commands.append((bool(legacy), number))
        self.log(f"COMMAND {'' if legacy else 'unified '}{number:02x} sequence {sequence}, {len(p)} bytes: {p[32:96].hex()}")
        if legacy and number == 0x10:  # the lock for the patch
            self.event(4, sequence, 32, bytes((2 if p[64] == 1 else 3,)) + bytes(7))
            return
        if legacy and number == 3 and not self.started:  # a register, asked from the code in ROM
            address = struct.unpack_from("<I", p, 68)[0]
            self.event(2, sequence, 32, struct.pack("<II", address, 0))
            return
        body = bytes(128) if legacy else bytes((number,)) + bytes(127)
        scan = False
        report = self.REPORTS.get(number, 1) if legacy else 1
        if legacy and number == 2:
            self.started = True
            self.put(STATE, self.reg(STATE) | 3)
        elif legacy and number == 0x8a:
            body = self.abilities()
        elif legacy and number == 3 and self.started:
            scan = True
        elif legacy and number == 7 and self.started:  # a key is in place: for which network and which station
            body = p[74:75] + bytes(1) + p[68:74] + bytes(120)
            report = 0x24
        elif legacy and number == 0x13 and self.chip == 0x7922:  # the newer driver has a report for stations too
            report = 0x0c
        self.event(report, sequence, 36, body, p[41])
        if scan:
            # Takes its time: a driver notes only after the command that it searches.
            self.search = [time.monotonic() + .1, 2, p[64:65]]

    def sent(self, data, whole=False):
        """A frame for the air. Its parts lie elsewhere, and the driver wants to know when they are free."""
        words = struct.unpack_from("<8I", data)
        # Frames for the management of the radio follow at once, in the queue of the commands.
        numbers = () if whole else struct.unpack_from("<4H", data, 32)
        frame = data[32:] if whole else b""
        for at in () if whole else range(40, len(data) - 11, 12):
            first, one, two, second = struct.unpack_from("<IHHI", data, at)
            for place, length in (first, one), (second, two):
                if length & 0xfff:
                    frame += self.dma_read(place, length & 0xfff)
            if (one | two) & 0x8000:
                break
        peer, form = words[1] & 0x3ff, words[1] >> 16 & 3
        self.log(f"SENT form {form} peer {peer}, {len(frame)} bytes: {frame[:64].hex()}, report {data[:64].hex()}")
        if words[5] & 0xff:
            self.answer(EVENTS, struct.pack("<8I8x", 40, 0, 1 << 6 | 11, 0, peer << 16, words[5] << 24 & 0xff << 24, 0, 0))
        for number in (n & 0x7fff for n in numbers if n & 0x8000):
            self.answer(EVENTS, struct.pack("<4I", 6 << 27 | 1 << 16 | 16, 3 << 16, 1 << 31 | peer << 14, number << 16 | 1))
        for i, reply in enumerate(self.air.hear(frame, form == 0) if len(frame) > 23 else []):
            self.later.append((time.monotonic() + .02 * (i + 1), reply, peer))
        if form == 2 and frame[0] in (0x00, 0x20):
            self.beat = [time.monotonic() + .1, 0, frame[10:16], peer]
        elif form == 2 and frame[0] in (0xa0, 0xc0):
            self.beat = None

    def step(self):
        status = 0
        while self.later and time.monotonic() > self.later[0][0]:
            _, frame, peer = self.later.pop(0)
            self.hear(frame, peer=peer)
        if self.beat and time.monotonic() > self.beat[0]:
            # The network goes on announcing itself and repeats an unanswered first message.
            _, count, station, peer = self.beat
            self.hear(air.beacon(len(self.commands) + count))
            if count % 10 == 9 and count < 40 and self.air.keys is None:
                self.air.counter += 1
                self.log("AIR message 1 of the login once more")
                self.hear(self.air.packet(station, self.air.message(0x008a)), peer=peer)
            self.beat = [time.monotonic() + .1, count + 1, station, peer] if count < 300 else None
        if self.search and time.monotonic() > self.search[0]:
            _, beacons, number = self.search
            if beacons:
                self.hear(air.beacon(len(self.commands) + beacons))
                self.search = [time.monotonic() + .1, beacons - 1, number]
            else:
                self.event(0x0d, 0, 36, number + bytes(483))  # with the number of this search
                self.search = None
        for queue in range(18):
            ring = 0xd4300 + queue * 16
            base, size, cpu, at = (self.reg(ring + 4 * i) for i in range(4))
            while base and size and at != cpu < size:
                place = base + at * 16
                first, control, second, more = struct.unpack("<IIII", self.dma_read(place, 16))
                length = control >> 16 & 0x3fff
                data = self.dma_read(first, length)
                if queue == DOWNLOAD:
                    self.loaded += length
                elif queue == COMMANDS and len(data) >= 56 and data[6] & 3 == 2:
                    self.sent(data, True)
                elif queue == COMMANDS:
                    self.command(data)
                elif length >= 52:
                    self.sent(data)
                self.dma_write(place + 4, struct.pack("<I", control | 1 << 31))
                at = (at + 1) % size
                self.put(ring + 12, at)
                status |= 1 << {DOWNLOAD: 26, COMMANDS: 27}.get(queue, 4 + min(queue, 7))
        while self.waiting:
            ring, data = self.waiting[0]
            base, size, cpu, at = (self.reg(ring + 4 * i) for i in range(4))
            if not base or not size or at == cpu:
                break
            place = base + at * 16
            target = struct.unpack("<I", self.dma_read(place, 4))[0]
            self.dma_write(target, data)
            self.dma_write(place + 4, struct.pack("<I", 3 << 30 | len(data) << 16))
            self.put(ring + 12, (at + 1) % size)
            self.waiting.pop(0)
            status |= 1 | 1 << 22 if ring == EVENTS else 4
        if status:
            self.put(STATUS, self.reg(STATUS) | status)
        wanted = bool(self.reg(STATUS) & self.reg(MASK))
        if wanted and not self.raised:
            self.interrupt()
        self.raised = wanted
