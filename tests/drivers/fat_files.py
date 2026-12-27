"""Read all files of a FAT16 or FAT32 image without changing it."""
import struct


def files(path):
    data = open(path, "rb").read()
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
