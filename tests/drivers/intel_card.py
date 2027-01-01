# SPDX-License-Identifier: MIT
"""Intel 9260 as a PCI card for QEMU, up to the loading of its firmware.

Registers as the Linux driver iwlwifi describes them: clock and owner, the two
windows to inner registers and memory, the loading channel, MSI-X causes. The
firmware does not answer yet. See pci_card.py.
"""
from pci_card import Card, config_space

INT, FH_INT, RESET, CONTROL, REVISION, RADIO = 0x008, 0x010, 0x020, 0x024, 0x028, 0x09c
RADIO_ON = 1 << 27  # in CONTROL: the switch on the computer does not hold the radio off
MEM_READ, MEM_WRITE, MEM_WDATA, MEM_RDATA = 0x40c, 0x410, 0x418, 0x41c
INNER_WRITE, INNER_READ, INNER_WDATA, INNER_RDATA = 0x444, 0x448, 0x44c, 0x450
LOAD_LOW, LOAD_HIGH, LOAD_TO, LOAD_START = 0x1948, 0x194c, 0x19c8, 0x1e20
FH_CAUSES, FH_MASK, HW_CAUSES, HW_MASK, VECTORS = 0x2800, 0x2804, 0x2808, 0x280c, 0x2890


class Intel9260(Card):
    def __init__(self, trace=None):
        bars = {0: (1 << 14, 0x4)}
        config = config_space(0x8086, 0x2526, (0x8086, 0x0014), 0x29, bars,
                              power=0xc8, msi=0xd0, express=0x40, msix=(0x80, 16, 0x2000, 0x3000))
        super().__init__(config, bars, trace, vectors=16)
        self.reset()

    def reset(self):
        super().reset()
        self.inner, self.sram, self.loaded, self.parts = {}, {}, 0, 0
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

    def cause(self, causes, number, legacy, bit, summary):
        """An event in both ways of reporting it: MSI-X causes and the old registers."""
        self.put(causes, self.reg(causes) | 1 << (16 + number if causes == FH_CAUSES else number))
        self.put(legacy, self.reg(legacy) | bit)
        self.put(INT, self.reg(INT) | summary)
        at = number if causes == FH_CAUSES else 0x10 + number
        self.interrupt(self.memory[0][VECTORS + at] & 0x3f)
