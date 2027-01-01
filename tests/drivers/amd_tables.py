"""What the driver of AMD reads before it knows a card: the list of its parts, the
video BIOS and the firmware of the display. Made up for the model in amd_gpu.py,
nothing here comes from a real card."""
import re
import struct
from pathlib import Path

# hardware ID, version, name of the register bases
PARTS = {"GC": (11, (10, 3, 0)), "HDP": (41, (5, 0, 3)), "MMHUB": (34, (2, 1, 0)), "ATHUB": (35, (2, 1, 0)),
         "NBIO": (108, (3, 3, 0)), "OSSSYS": (40, (5, 0, 3)), "MP0": (255, (11, 0, 7)), "MP1": (1, (11, 0, 7)),
         "SDMA0": (42, (5, 2, 0)), "SDMA1": (43, (5, 2, 0)), "DCN": (271, (3, 0, 0)), "UMC": (150, (8, 7, 0)),
         "THM": (3, (11, 0, 5)), "SMUIO": (4, (11, 0, 6)), "CLK": (6, (11, 0, 5)), "DF": (46, (3, 7, 0)),
         "VCN": (12, (3, 0, 0))}
HEADERS = {"DCN": "dcn/dcn_3_0_0", "GC": "gc/gc_10_3_0", "MMHUB": "mmhub/mmhub_2_0_0",
           "OSSSYS": "oss/osssys_5_0_0", "NBIO": "nbio/nbio_2_3"}


class Names:
    """Registers by name, from the headers of the driver in the build folder"""
    def __init__(self, include):
        include, self.at, self.names = Path(include), {}, {}
        text = (include / "sienna_cichlid_ip_offset.h").read_text()
        self.bases = {part: [int(n, 16) for n in words.replace(" ", "").split(",")] for part, words in
                      re.findall(r"IP_BASE (\w+)_BASE = \{ \{ \{ \{ ([^}]*) \} \}", text)
                      for words in [re.sub(r"\b0\b", "0x0", words)]}
        for part, path in HEADERS.items():
            text = (include / f"asic_reg/{path}_offset.h").read_text()
            found = dict(re.findall(r"#define mm(\w+)\s+(0x[0-9a-f]+|\d+)\s", text))
            for name, value in found.items():
                index = found.get(name + "_BASE_IDX")
                if index is not None:
                    at = self.bases[part][int(index)] + int(value, 16)
                    self.at[name] = at
                    self.names.setdefault(at, name)
        self.fields = {}
        text = (include / f"asic_reg/{HEADERS['DCN']}_sh_mask.h").read_text()
        for name, mask in re.findall(r"#define (\w+__\w+)_MASK\s+(0x[0-9A-Fa-f]+)", text):
            self.fields[name] = int(mask, 16)


def total(data):
    return sum(data) & 0xFFFF


def discovery(names):
    """The table at the end of the card's memory"""
    found = []
    for part, (ident, version) in PARTS.items():
        bases = names.bases[part]
        while bases[-1] == 0:
            bases = bases[:-1]
        found.append((ident, 0, version, bases))
    return parts_list(found, (4, 5, 0, 4, 16, 1024, 32, 32, 1792, 1024, 512, 32, 16, 32, 64, 1, 2, 4, 4))


def parts_list(found, shaders, newer=False):
    """`found`: hardware ID, number among those with the same one, version, register bases.
    `shaders`: the values that describe the 3D part, 19, 22 or 30 by the version of their table.
    `newer`: the fourth form of the list, as cards since 2022 have it, with parts of the same layout"""
    minor = {19: 0, 22: 1, 30: 2}[len(shaders)]
    parts = b"".join(struct.pack("<HBBBBBB", ident, number, len(bases), *version, 0) + struct.pack(f"<{len(bases)}I", *bases)
                     for ident, number, version, bases in found)
    table = bytearray(struct.pack("<IHHIH", 0x53445049, 4 if newer else 1, 0, 0, 1) + bytes(66))
    start = 12 + 48 + (0 if newer else 20)  # behind the header with its six tables
    struct.pack_into("<HH", table, 14, 0, start + len(table))
    table += struct.pack("<HH", 0, len(found)) + parts
    struct.pack_into("<H", table, 6, len(table))
    engine = struct.pack("<IHHI", 0x4347, 1, minor, 12 + len(shaders) * 4) + struct.pack(
        f"<{len(shaders)}I", *shaders)
    body = bytearray(start - 12) + table + engine
    struct.pack_into("<HHHH", body, 0, start, total(table), len(table), 0)
    struct.pack_into("<HHHH", body, 8, start + len(table), total(engine), len(engine), 0)
    off = struct.pack("<II", 0x56524148, 0) + bytes(4 * 32)  # nothing is switched off for good
    struct.pack_into("<HHHH", body, 16, start + len(table) + len(engine), total(off), len(off), 0)
    body += off
    rest = struct.pack("<H", 12 + len(body)) + body  # the checksum covers all behind itself
    return struct.pack("<IHHH", 0x28211407, 1, int(newer), total(rest)) + rest


def bios(names, memory):
    """One DisplayPort output, the clocks and the names of the commands. The
    commands themselves are carried out by the processor of the display."""
    rom = bytearray(32768)
    rom[0:3] = bytes([0x55, 0xAA, len(rom) // 512])
    rom[0x30:0x3A] = b" 761295520"
    place = [0x200]

    def add(body, version=None):
        at = place[0]
        if version:
            body = struct.pack("<HBB", len(body) + 4, *version) + body
        rom[at:at + len(body)] = body
        place[0] = (at + len(body) + 7) & ~7
        return at

    clocks = [10000, 10000]
    firmware = add(struct.pack("<6I4H", 1, *clocks, 0, 0, names.at["BIOS_SCRATCH_0"], 800, 800, 1350, 800)
                   + bytes(80), (3, 4))
    pins = add(struct.pack("<IBBBB", names.at["DC_GPIO_DDC1_A"], 0, 0, 0x90, 0)
               + struct.pack("<IBBBB", names.at["DC_GPIO_HPD_A"], 0, 0, 1, 0), (2, 1))
    path = struct.pack("<HBB", 8, 1, 0) + struct.pack("<6HHBB", 0x3113, 24, 0x211E, 0, 32, 0, 8, 0, 0)
    records = bytes([1, 4, 0x90, 0xA0, 2, 4, 1, 1])
    outputs = add(path + records + b"\xff\0" + bytes(14), (1, 4))
    display = add(struct.pack("<IIHH6H4B4BHH8BIIIIIHH3I", 0, 60000, 10000, 10000, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                              0, 0, 0, 0, 10000, 0, 0x30, 0x30, 6, 1, 6, 6, 6, 0, 365000, 10000,
                              0, 0, 0, 0, 0, 0, 0, 0), (4, 4))
    clock = add(struct.pack("<4B4HI", 0, 0, 0, 0, 0, 0, 0, 0, 10000) + bytes(200), (3, 6))
    ram = struct.pack("<IIHH8B8x4B7H40s", memory, 0xFFFF, 1350, 88, 1, 0x70, 16, 4, 0, 0, 0, 0,
                      0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, b"model")
    rams = add(struct.pack("<8H4B", 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0) + ram, (2, 5))
    timer = add(bytes(120), (2, 2))
    struct.pack_into("<I", rom, timer + 40, 10000)
    nothing = add(bytes(16), (1, 1))
    data = [0] * 35
    for index, at in {4: firmware, 8: clock, 12: pins, 14: timer, 22: outputs, 23: nothing, 27: display,
                      28: rams}.items():
        data[index] = at
    data_list = add(struct.pack("<35H", *data), (2, 1))
    commands = [0] * 81
    for index, version in {4: 5, 12: 7, 13: 1, 35: 1, 42: 3, 46: 1, 49: 3, 50: 3, 76: 6}.items():
        commands[index] = add(b"\0\0\x5b\0", (1, version))
    # Starts the card after a sleep. All it does here is to say that it is done.
    done = names.at["BIOS_SCRATCH_7"]
    commands[0] = add(b"\0\0" + struct.pack("<BBHIB", 1, 5, done, 0x200, 0x5B), (1, 1))
    command_list = add(struct.pack("<81H", *commands), (2, 1))
    header = add(b"ATOM" + bytes(22) + struct.pack("<HHHI", command_list, data_list, 0, 0), (2, 2))
    struct.pack_into("<H", rom, 0x48, header)
    return bytes(rom)


def display_firmware():
    """A file in the right form without a program, the model answers in its place"""
    code = bytearray(0x100 + 4096 + 0x100)
    struct.pack_into("<IIIIB", code, 0x100 + 4096 - 64, 0x444D5542, 4096, 65536, 0x02020000, 1)
    header = struct.pack("<IIHHHHIIII", 256 + len(code), 256, 1, 0, 3, 0, 0x02020000, len(code), 256, 0)
    return (header + struct.pack("<II", len(code), 0)).ljust(256, b"\0") + bytes(code)


def copy_firmware():
    """The same for the copy engine, see amd_copy.py"""
    header = struct.pack("<IIHHHHIIII", 256 + 1024, 48, 1, 0, 5, 2, 1, 1024, 256, 0)
    return (header + struct.pack("<4I", 1, 1, 0, 0)).ljust(256, b"\0") + bytes(1024)
