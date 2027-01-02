# SPDX-License-Identifier: MIT
"""Intel 9260 as a PCI card for QEMU, up to the loading of its firmware.

Registers as the Linux driver iwlwifi describes them: clock and owner, the two
windows to inner registers and memory, the loading channel, MSI-X causes. Once
all parts are loaded, the firmware reports that it runs and confirms commands.
It hears and joins the network of air.py. See pci_card.py.
"""
import struct
import time
import zlib

import air
from pci_card import Card, config_space

INT, FH_INT, RESET, CONTROL, REVISION, RADIO = 0x008, 0x010, 0x020, 0x024, 0x028, 0x09c
RADIO_ON = 1 << 27  # in CONTROL: the switch on the computer does not hold the radio off
MEM_READ, MEM_WRITE, MEM_WDATA, MEM_RDATA = 0x40c, 0x410, 0x418, 0x41c
INNER_WRITE, INNER_READ, INNER_WDATA, INNER_RDATA = 0x444, 0x448, 0x44c, 0x450
LOAD_LOW, LOAD_HIGH, LOAD_TO, LOAD_START, LOAD_STATE = 0x1948, 0x194c, 0x19c8, 0x1e20, 0x1af0
RING, SENT = 0x19d0, 0x460  # where the commands are, and up to which one
# Receive queue 0 among the inner registers: free buffers, used buffers, count of used ones
FREE, USED, COUNT = 0x8000, 0x8100, 0x8200
FH_CAUSES, FH_MASK, HW_CAUSES, HW_MASK, QUEUES, VECTORS = 0x2800, 0x2804, 0x2808, 0x280c, 0x2880, 0x2890


# The card's own memory as iwlwifi reads it: version, channels, address, radio and abilities.
SECTIONS = {
    1: struct.pack("<H", 0x0a1d) + bytes(62),
    3: struct.pack("<H", 0x0f09) * 51 + bytes(26),
    11: bytes(2) + bytes.fromhex("000213000100") + bytes(8),
    12: struct.pack("<4I", 0x33105100, 0, 0x0f, 1),
}
# What the firmware says about the 51 channels of the world: usable, also for sending, up to 80 MHz
CHANNELS = struct.pack("<I", 51) + struct.pack("<I", 0x0309) * 14 + struct.pack("<I", 0x0709) * 37


def ring(queue):
    """The register with the place of a queue"""
    return RING + 4 * queue if queue < 16 else 0x1bf0 + 4 * (queue - 16) if queue < 20 else 0x1b20 + 4 * (queue - 20)


class Intel9260(Card):
    def __init__(self, trace=None):
        bars = {0: (1 << 14, 0x4)}
        config = config_space(0x8086, 0x2526, (0x8086, 0x0014), 0x29, bars,
                              power=0xc8, msi=0xd0, express=0x40, msix=(0x80, 16, 0x2000, 0x3000))
        super().__init__(config, bars, trace, vectors=16)
        self.reports, self.air = 0, air.AccessPoint(self.log)
        self.image, self.setup = 0, None  # sums of the firmware being loaded and of the one that sets the card up
        self.reset()

    def reset(self):
        super().reset()
        self.inner, self.sram, self.loaded, self.parts, self.received, self.done = {}, {}, 0, 0, 0, {}
        self.later = []  # (time, what to do)
        self.visit = 0
        self.stations = {}  # address: number, connection
        self.mac = 4  # for whom a frame is: four stands for none of the connections
        self.put(REVISION, 0x321)
        self.put(RADIO, 0x105100)
        for at in (0x380, 0x388):  # the card's own address 02:13:00:01:00:01, in both places
            self.put(at, 0x02130001)
            self.put(at + 4, 0x0001)
        self.put(CONTROL, RADIO_ON)
        self.put(FH_MASK, 0xffffffff)
        self.put(HW_MASK, 0xffffffff)

    def reading(self, bar, at, size):
        if at == INNER_RDATA:
            place = self.reg(INNER_READ) & 0xffffff
            self.put(at, self.inner.get(place, 0))
            self.log(f"inner read {place:06x} {self.reg(at):08x}")
        elif at == MEM_RDATA:
            place = self.reg(MEM_READ)
            self.put(at, self.sram.get(place, 0))
            self.log(f"memory read {place:06x}")
            self.put(MEM_READ, place + 4)

    def written(self, bar, at, size, old):
        value = self.reg(at & ~3)
        if at == CONTROL:
            self.put(at, RADIO_ON | (value | 1 if value & 0xc else value & ~1))
        elif at == RESET and value & 0x200:
            self.put(at, value | 0x100)
        elif at in (INT, FH_INT, FH_CAUSES, HW_CAUSES):
            self.put(at, old & ~value)
        elif at == INNER_WDATA:
            place = self.reg(INNER_WRITE) & 0xffffff
            self.inner[place] = value
            self.log(f"inner write {place:06x} {value:08x}")
        elif at == MEM_WDATA:
            place = self.reg(MEM_WRITE)
            self.sram[place] = value
            self.put(MEM_WRITE, place + 4)
        elif at == LOAD_STATE and value == 0xffffffff:
            self.runs()
        elif at == RESET and value & 0x80:  # between two firmwares, all queues start anew
            self.received, self.done, self.later = 0, {}, []
        elif at == SENT:
            queue, end = value >> 8 & 0x1f, value & 0xff
            while self.reports and self.done.get(queue, 0) != end:
                index = self.done.get(queue, 0)
                self.done[queue] = (index + 1) % 256
                self.command(index, queue)
        elif at == LOAD_START and value >> 31:
            high = self.reg(LOAD_HIGH)
            length = high & 0xfffff
            address = self.reg(LOAD_LOW) | (high >> 28) << 32
            self.image = zlib.crc32(self.dma_read(address, length), self.image)
            self.loaded += length
            self.parts += 1
            self.log(f"LOAD {length} bytes to {self.reg(LOAD_TO):06x}")
            self.put(at, value & 0x7fffffff)
            self.cause(FH_CAUSES, 0, FH_INT, 1 << 0, 1 << 27)  # the channel for firmware

    def runs(self):
        """The first report: the version of the firmware and where its tables are."""
        # The first firmware only sets the card up. It says so each time the driver loads it.
        self.setup = self.setup or self.image
        initial = 9 if self.image == self.setup else 0
        self.log(f"FIRMWARE {self.image:08x} runs, {'set up' if initial else 'operation'}")
        self.image = 0
        self.reports += 1
        main = struct.pack("<2I4BI8I", 0, 46, initial, not initial, 0, 0, 0, 0x46f3e4, *(0x800000 + 0x1000 * i for i in range(1, 8)))
        self.report(1, 0, struct.pack("<2H", 0xcafe, 0) + main + struct.pack("<4I", 0, 46, 0x8800c4, 0x80b000))
        self.put(HW_CAUSES, self.reg(HW_CAUSES) | 1)
        self.put(INT, self.reg(INT) | 1)
        self.interrupt(self.memory[0][VECTORS + 0x10] & 0x3f)

    def step(self):
        while self.later and time.monotonic() > self.later[0][0]:
            self.later.pop(0)[1]()

    def after(self, seconds, work):
        self.later.append((time.monotonic() + seconds, work))
        self.later.sort(key=lambda entry: entry[0])

    def hear(self, frame, strength=50):
        """A frame from the air: length, place of the payload, sum and decryption are right, rate, strength, channel."""
        head = bytearray(48)
        station, mac = self.stations.get(frame[10:16], (None, self.mac))
        struct.pack_into("<HBBHBB", head, 0, len(frame), 0, 12, 0, 0, mac)
        # The station that sent it, if the driver named it. It belongs to no block of frames.
        struct.pack_into("<II", head, 12, 0x1f000003 if station is None else station << 24 | 7, 0x7f000000)
        now = int(time.monotonic() * 1e6) & 0xffffffff
        struct.pack_into("<IBBBBIQ", head, 28, 0x400d, strength, strength, air.CHANNEL, 1 << mac, now, now)
        self.report(0xc1, 0, bytes(head) + frame)

    def sent(self, body, sequence):
        """A frame for the air behind its 56 bytes of settings"""
        length, offload = struct.unpack_from("<HH", body)
        frame = body[56:]
        if offload & 1 << 13 and len(frame) > 26:  # two bytes that only align the payload
            frame = frame[:26] + frame[28:]
        frame = frame[:length]
        self.log(f"SENT queue {sequence >> 8 & 0x1f} peer {body[16]} key {body[17]:02x}, {len(frame)} bytes: {frame[:64].hex()}")
        queued, control = struct.unpack_from("<H", frame, 22)[0], struct.unpack_from("<H", frame)[0]
        self.report(0x1c, 0, struct.pack("<4BIH10xHBBIHHBBHHHI", 1, 0, 0, 0, 0x400d, 100, 0, 0, 0, 0, queued, len(frame),
                                         0, body[16] << 4, control, 1, sequence, (sequence & 0xff) + 1), sequence)
        for i, reply in enumerate(self.air.hear(frame) if len(frame) > 23 else []):
            self.after(.02 * (i + 1), lambda reply=reply: self.hear(reply))

        if frame[0] in (0x00, 0x20, 0xa0, 0xc0):  # the station joins or leaves
            self.visit += 1
            if frame[0] < 0xa0:
                self.after(.1, lambda visit=self.visit: self.beat(visit, frame[10:16]))

    def beat(self, visit, station, count=0):
        """While a station is there, the network announces itself and repeats an unanswered first message."""
        if visit != self.visit or count > 300:
            return
        self.hear(air.beacon(self.received))
        if count % 10 == 1 and count < 40 and self.air.keys is None:
            self.air.counter += 1
            self.log("AIR message 1 of the login once more")
            self.hear(self.air.packet(station, self.air.message(0x008a)))
        self.after(.1, lambda: self.beat(visit, station, count + 1))

    def search(self, body):
        for i in range(2):
            self.after(.1 + .1 * i, lambda i=i: self.hear(air.beacon(self.received + i)))
        self.after(.4, lambda: self.report(0x0f, 0, body[4:8] + bytes((0, 1, 1, 1)) + bytes(8)))

    def command(self, index, queue=0):
        """One entry of the queue: up to 20 pieces of memory, a short or a long header in front."""
        entry = self.dma_read((self.reg(ring(queue)) << 8) + 128 * index, 128)
        data = b""
        for i in range(min(entry[3] & 0x1f, 20)):
            low, high = struct.unpack_from("<IH", entry, 4 + 6 * i)
            data += self.dma_read(low | (high & 15) << 32, high >> 4)
        number, group, sequence = struct.unpack_from("<BBH", data)
        body = data[8 if group else 4:]
        self.log(f"COMMAND {group:02x}:{number:02x} sequence {sequence:04x}, {len(body)} bytes: {body[:48].hex()}")
        if group < 2 and number == 0x88 and len(body) >= 8:  # read one section of the card's own memory
            _, _, kind, offset, length = struct.unpack_from("<BBHHH", body)
            data = SECTIONS.get(kind, b"")[offset:offset + length]
            self.report(number, group, struct.pack("<4H", offset, len(data), kind, not data) + data, sequence)
            return
        if number == 0x1c and not group and len(body) > 56:
            self.sent(body, sequence)
            return
        answer = bytes(8)
        if group < 2 and number == 0x18 and len(body) >= 17 and any(body[8:14]):
            self.stations[body[8:14]] = body[16], body[4] & 15
        if group < 2 and number == 0xc8:  # the rules of the country
            answer = struct.pack("<I2sBBHH", 0, b"ZZ", 0, 0x10, 0, 0) + CHANNELS
        elif group < 2 and number in (0x17, 0x18):  # a station or a key is there
            answer = struct.pack("<I", 1)
        elif group < 2 and number == 0x1d and len(body) >= 4:  # a send queue is set up: whose it is and its number
            answer = body[:4]
        elif group < 2 and number == 0x29 and len(body) >= 12:
            answer = struct.pack("<3I", 0, struct.unpack_from("<I", body, 8)[0], 1) + body[:4]
        elif group < 2 and number == 0x19 and body:
            self.stations = {a: s for a, s in self.stations.items() if s[0] != body[0]}
        elif group < 2 and number == 0x28 and len(body) >= 8:  # a connection begins or ends
            self.mac = 4 if struct.unpack_from("<I", body, 4)[0] == 3 else body[0] & 15
        self.report(number, group, answer, sequence)
        if group < 2 and number == 0x0d:
            self.search(body)
        if group == 5 and number == 2 and len(body) >= 12:  # a mark for the receive queues, which releases waiting frames
            self.report(0xff, 5, body[8:])
        if group < 2 and number == 0x29 and len(body) >= 36:  # time on the channel of the network
            if struct.unpack_from("<I", body, 4)[0] == 1:
                for i, what in enumerate((1, 2)):  # it starts, and ends half a second later
                    self.after(.002 + .5 * i, lambda what=what: self.report(
                        0x2a, 0, struct.pack("<6I", 0, 0, 1, *struct.unpack_from("<I", body), what, 1)))
        if group < 2 and number == 0x6a:  # the radio is set up: its calibration is complete
            self.report(4, 0, bytes(4), 0x8000)

    def report(self, number, group, body, sequence=0x8000):
        """A message of the firmware into the next free buffer of receive queue 0."""
        def table(place):
            return self.inner.get(place, 0) | self.inner.get(place + 4, 0) << 32
        at = self.received % 512
        entry = struct.unpack("<Q", self.dma_read(table(FREE) + 8 * at, 8))[0]
        message = struct.pack("<IBBH", 4 + len(body), number, group, sequence) + body
        message += bytes(-len(message) % 64) + struct.pack("<I", 0x55550000)  # no further one in this buffer
        self.dma_write(entry & ~0xfff, message)
        self.dma_write(table(USED) + 4 * at, struct.pack("<I", entry & 0xfff))
        self.received += 1
        self.dma_write(table(COUNT), struct.pack("<H", self.received & 0xfff))
        self.log(f"REPORT {group:02x}:{number:02x}, {len(body)} bytes to {entry:#x}")
        self.put(FH_CAUSES, self.reg(FH_CAUSES) | 1)
        self.interrupt(self.memory[0][QUEUES] & 0x3f)

    def cause(self, causes, number, legacy, bit, summary):
        """An event in both ways of reporting it: MSI-X causes and the old registers."""
        self.put(causes, self.reg(causes) | 1 << (16 + number if causes == FH_CAUSES else number))
        self.put(legacy, self.reg(legacy) | bit)
        self.put(INT, self.reg(INT) | summary)
        at = number if causes == FH_CAUSES else 0x10 + number
        self.interrupt(self.memory[0][VECTORS + at] & 0x3f)
