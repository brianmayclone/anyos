"""Generate extended FAT package-session fixtures from a small WiX test MSI."""
from pathlib import Path
from struct import pack, pack_into, unpack_from
import sys


def fixtures(source: Path, dest: Path):
    data = source.read_bytes()
    if (len(data) % 512 or len(data) > 129 * 512 or len(data) < 1024
            or unpack_from("<HHH", data, 26) != (3, 0xfffe, 9)
            or unpack_from("<I", data, 44)[0] != 1):
        raise ValueError("expected CFB v3 with a single FAT sector")
    count = len(data) // 512 - 1
    original = unpack_from("<I", data, 76)[0]
    if original >= count:
        raise ValueError("invalid FAT sector")
    # Keep every data sector at its original offset. Add only allocation
    # tables and unused sectors, so the database itself stays identical.
    sectors = 65537
    fat = [original, *range(count, count + 512)]
    pages = list(range(count + 512, count + 516))
    image = bytearray((sectors + 1) * 512)
    image[:len(data)] = data
    pack_into("<I", image, 44, len(fat))
    pack_into("<II", image, 68, pages[0], len(pages))
    pack_into("<109I", image, 76, *fat[:109])
    for i, page in enumerate(pages):
        ids = fat[109 + i * 127:109 + (i + 1) * 127]
        link = pages[i + 1] if i + 1 < len(pages) else 0xfffffffe
        pack_into("<128I", image, 512 * (1 + page), *ids,
                  *([0xffffffff] * (127 - len(ids))), link)
    table = bytearray(b"\xff" * (len(fat) * 512))
    table[:512] = data[(original + 1) * 512:(original + 2) * 512]
    for sector in fat + pages:
        pack_into("<I", table, sector * 4, 0xfffffffc if sector in pages else 0xfffffffd)
    for i, sector in enumerate(fat):
        image[(sector + 1) * 512:(sector + 2) * 512] = table[i * 512:(i + 1) * 512]
    dest.mkdir(parents=True, exist_ok=True)
    (dest / "Session.msi").write_bytes(image)
    for name, pos, value in [
        ("loop", 512 * (pages[0] + 2) - 4, pages[0]),
        ("duplicate", 512 * (pages[0] + 1), original),
        ("marker", 512 * (original + 1) + original * 4, 0xfffffffe),
    ]:
        saved = image[pos:pos + 4]
        image[pos:pos + 4] = pack("<I", value)
        (dest / (name + ".msi")).write_bytes(image)
        image[pos:pos + 4] = saved


if __name__ == "__main__":
    fixtures(Path(sys.argv[1]), Path(sys.argv[2]))
