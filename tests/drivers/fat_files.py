"""Prepare and inspect disposable FAT16 and FAT32 test images."""
from pathlib import Path
import struct


SECTORS = 4096


def payload(marker):
    """Identify both the medium and the position of each synthetic sector."""
    return b"".join(marker + i.to_bytes(4, "little").ljust(512 - len(marker), b"\0")
                    for i in range(SECTORS))


def files(path):
    data = Path(path).read_bytes()
    u16, u32 = (lambda at: struct.unpack_from("<H", data, at)[0]), (lambda at: struct.unpack_from("<I", data, at)[0])
    cluster, reserved, tables, slots = data[13] * 512, u16(14), data[16], u16(17)
    wide = u16(22) == 0
    length = u32(36) if wide else u16(22)
    table = data[reserved * 512:(reserved + length) * 512]
    second = data[(reserved + length) * 512:(reserved + 2 * length) * 512]
    assert table == second, "the two tables differ"
    root = (reserved + tables * length) * 512
    start = root + slots * 32

    def chain(number):
        parts = []
        while 2 <= number < (0x0FFFFFF8 if wide else 0xFFF8):
            at = start + (number - 2) * cluster
            parts.append(data[at:at + cluster])
            number = struct.unpack_from("<I", table, number * 4)[0] & 0x0FFFFFFF if wide else \
                struct.unpack_from("<H", table, number * 2)[0]
        return b"".join(parts)

    result = {}

    def folder(content, prefix):
        long = ""
        for at in range(0, len(content), 32):
            entry = content[at:at + 32]
            if entry[0] == 0:
                break
            if entry[0] == 0xE5:
                long = ""
                continue
            if entry[11] == 15:
                part = (entry[1:11] + entry[14:26] + entry[28:32]).decode("utf-16le", "replace")
                long = part.split("\0")[0].rstrip("\uffff") + long
                continue
            short = entry[:8].decode("latin1").rstrip()
            ending = entry[8:11].decode("latin1").rstrip()
            short += "." + ending if ending else ""
            lower = entry[12]
            name, long = long or (short.lower() if lower & 0x18 else short), ""
            if entry[11] & 8 or entry[0] == ord("."):
                continue
            first = struct.unpack_from("<H", entry, 26)[0] | (struct.unpack_from("<H", entry, 20)[0] << 16 if wide else 0)
            if entry[11] & 16:
                folder(chain(first), f"{prefix}{name}/")
            else:
                result[prefix + name] = chain(first)[:struct.unpack_from("<I", entry, 28)[0]]

    folder(chain(u32(44)) if wide else data[root:start], "")
    return result


def add(path, name, content):
    """Put a file into the root folder of a freshly formatted image. `name` is an 8.3 name in capitals."""
    data = bytearray(Path(path).read_bytes())
    u16 = lambda at: struct.unpack_from("<H", data, at)[0]
    cluster, reserved, tables, slots = data[13] * 512, u16(14), data[16], u16(17)
    wide = u16(22) == 0
    length = struct.unpack_from("<I", data, 36)[0] if wide else u16(22)
    root = (reserved + tables * length) * 512
    start = root + slots * 32
    form, step, end = ("<I", 4, 0x0FFFFFFF) if wide else ("<H", 2, 0xFFFF)
    count = -(-len(content) // cluster)
    # FAT16 has a fixed root outside the data area. Skipping cluster 2
    # would leave a hole before the source and split the guest's first copy.
    first_data = 3 if wide else 2
    first = next(n for n in range(first_data, 1000) if struct.unpack_from(form, data, reserved * 512 + n * step)[0] == 0)
    for table in range(tables):
        for i in range(count):
            at = (reserved + table * length) * 512 + (first + i) * step
            assert struct.unpack_from(form, data, at)[0] == 0
            struct.pack_into(form, data, at, end if i == count - 1 else first + i + 1)
    at = start + (first - 2) * cluster
    data[at:at + len(content)] = content
    folder = start + (struct.unpack_from("<I", data, 44)[0] - 2) * cluster if wide else root
    while data[folder]:
        folder += 32
    stem, _, ending = name.partition(".")
    data[folder:folder + 32] = struct.pack("<11sB8xHHHHI", f"{stem:8}{ending:3}".encode(), 32, first >> 16, 0, 0x5C21,
                                           first & 0xFFFF, len(content))
    if wide:
        # The number of free clusters
        info = u16(48) * 512
        free = struct.unpack_from("<I", data, info + 488)[0]
        struct.pack_into("<I", data, info + 488, free - count)
    Path(path).write_bytes(data)
