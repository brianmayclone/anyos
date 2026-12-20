#!/usr/bin/env python3
"""Check the release ISO's Startup Disk Creator and hybrid boot metadata."""

import pathlib
import struct
import subprocess
import sys
import tempfile


def main():
    image = pathlib.Path(sys.argv[1]).resolve()
    # Startup Disk Creator extracts this exact path into an existing temp file.
    with tempfile.TemporaryDirectory() as directory:
        info = pathlib.Path(directory) / "info"
        info.touch()
        subprocess.run(
            ["xorriso", "-osirrox", "on", "-dev", str(image),
             "-extract", "/.disk/info", str(info)],
            check=True,
        )
        assert info.read_text().strip().startswith("anyOS"), "missing creator label"

    with image.open("rb") as disk:
        mbr = disk.read(512)
        assert mbr[510:512] == b"\x55\xaa", "missing MBR signature"
        assert mbr[440:444] == b"ANYO", "missing installer disk signature"
        assert mbr[450] == 0xEF, "missing MBR EFI system partition"
        start, count = struct.unpack_from("<II", mbr, 454)
        assert start > 0 and count > 0
        assert (start + count) * 512 <= image.stat().st_size

        # Both optical and USB boots must use the exact same FAT ESP.
        disk.seek(17 * 2048)
        record = disk.read(2048)
        assert record[:7] == b"\x00CD001\x01"
        assert record[7:39].rstrip(b"\x00 ") == b"EL TORITO SPECIFICATION"
        catalog_lba, = struct.unpack_from("<I", record, 71)
        disk.seek(catalog_lba * 2048)
        catalog = disk.read(2048)
        assert catalog[:2] == b"\x01\x00", "missing BIOS validation entry"
        assert catalog[32:34] == b"\x88\x00", "missing BIOS boot entry"
        assert catalog[64:66] == b"\x91\xef", "missing EFI section"
        assert catalog[96:98] == b"\x88\x00", "missing EFI boot entry"
        efi_count, efi_lba = struct.unpack_from("<HI", catalog, 102)
        assert (start, count) == (efi_lba * 4, efi_count), "EFI boot extents disagree"

        disk.seek(start * 512)
        bpb = disk.read(512)
        assert bpb[510:512] == b"\x55\xaa", "ESP lacks FAT boot signature"
        assert struct.unpack_from("<H", bpb, 11)[0] == 512
    print("Installer ISO metadata and hybrid boot extents verified")


if __name__ == "__main__":
    main()
