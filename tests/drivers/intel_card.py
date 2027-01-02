# SPDX-License-Identifier: MIT
"""Intel 9260 as a PCI card for QEMU, up to the loading of its firmware.

Registers as the Linux driver iwlwifi describes them: clock and owner, the two
windows to inner registers and memory, the loading channel, MSI-X causes. Once
all parts are loaded, the firmware reports that it runs and confirms commands,
without a radio behind them. See pci_card.py.
"""
import struct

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


class Intel9260(Card):
    def __init__(self, trace=None):
        bars = {0: (1 << 14, 0x4)}
        config = config_space(0x8086, 0x2526, (0x8086, 0x0014), 0x29, bars,
                              power=0xc8, msi=0xd0, express=0x40, msix=(0x80, 16, 0x2000, 0x3000))
        super().__init__(config, bars, trace, vectors=16)
        self.reports = 0
        self.reset()

    def reset(self):
        super().reset()
        self.inner, self.sram, self.loaded, self.parts, self.received, self.done = {}, {}, 0, 0, 0, 0
        self.put(REVISION, 0x321)
        self.put(RADIO, 0x105100)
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
            self.received = self.done = 0
        elif at == SENT and value >> 8 == 0:
            while self.reports and self.done != value:
                self.command(self.done)
                self.done = (self.done + 1) % 256
        elif at == LOAD_START and value >> 31:
            high = self.reg(LOAD_HIGH)
            length = high & 0xfffff
            address = self.reg(LOAD_LOW) | (high >> 28) << 32
            self.dma_read(address, length)
            self.loaded += length
            self.parts += 1
            self.log(f"LOAD {length} bytes to {self.reg(LOAD_TO):06x}")
            self.put(at, value & 0x7fffffff)
            self.cause(FH_CAUSES, 0, FH_INT, 1 << 0, 1 << 27)  # the channel for firmware

    def runs(self):
        """The first report: the version of the firmware and where its tables are."""
        initial = 9 if self.reports == 0 else 0
        self.reports += 1
        main = struct.pack("<2I4BI8I", 0, 46, initial, 0, 0, 0, 0, 0x46f3e4, *(0x800000 + 0x1000 * i for i in range(1, 8)))
        self.report(1, 0, struct.pack("<2H", 0xcafe, 0) + main + struct.pack("<4I", 0, 46, 0x8800c4, 0x80b000))
        self.put(HW_CAUSES, self.reg(HW_CAUSES) | 1)
        self.put(INT, self.reg(INT) | 1)
        self.interrupt(self.memory[0][VECTORS + 0x10] & 0x3f)

    def command(self, index):
        """One entry of the queue: up to 20 pieces of memory, a short or a long header in front."""
        entry = self.dma_read((self.reg(RING) << 8) + 128 * index, 128)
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
        self.report(number, group, bytes(8), sequence)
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
