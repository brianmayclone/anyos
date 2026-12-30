# SPDX-License-Identifier: MIT
"""Host checks for the cross-volume copy in fat_sticks.py."""
from pathlib import Path
import subprocess
import tempfile
import unittest

from fat_sticks import MEDIA, SCRIPT, add, check_exchange, files, marker


class Exchange(unittest.TestCase):
    def setUp(self):
        self.media = {name: {"ID.BIN": marker(name), "renamed file.bin": b"same content"}
                      for name, *_ in MEDIA}
        self.dest = self.media["ehci"]
        self.dest["source medium.bin"] = marker("uas")
        self.dest["from another.bin"] = b"same content"

    def test_distinct_source_and_destination(self):
        self.assertEqual(check_exchange(self.media), ("uas", "ehci"))

    def test_truncated_or_changed_copy(self):
        for data in (b"", b"same conten", b"same contenX", b"same content!"):
            self.dest["from another.bin"] = data
            with self.subTest(data=data), self.assertRaises(RuntimeError):
                check_exchange(self.media)

    def test_local_or_unknown_source(self):
        for name in ("ehci", "absent"):
            self.dest["source medium.bin"] = marker(name)
            with self.subTest(name=name), self.assertRaises(RuntimeError):
                check_exchange(self.media)

    def test_missing_or_split_files(self):
        for key in ("source medium.bin", "from another.bin"):
            value = self.dest.pop(key)
            with self.assertRaises(RuntimeError):
                check_exchange(self.media)
            self.media["card"][key] = value
            with self.assertRaises(RuntimeError):
                check_exchange(self.media)
            self.dest[key] = self.media["card"].pop(key)

    def test_source_has_numbered_sectors_on_every_medium(self):
        for name, have in self.media.items():
            raw = have["ID.BIN"]
            self.assertEqual(len(raw), 2 << 20)
            prefix = f"anyOS FAT fixture {name}\n".encode()
            for index in range(4096):
                start = index * 512
                self.assertEqual(raw[start:start + 512],
                                 (prefix + index.to_bytes(4, "little")).ljust(512, b"\0"))

    def test_mixed_and_repeated_sectors(self):
        raw = self.dest["source medium.bin"]
        other = self.media["xhci"]["ID.BIN"]
        for offset in (0, 512, len(raw) // 2, len(raw) - 512):
            for sector in (other[offset:offset + 512], raw[512:1024] if not offset else raw[:512]):
                self.dest["source medium.bin"] = raw[:offset] + sector + raw[offset + 512:]
                with self.subTest(offset=offset), self.assertRaises(RuntimeError):
                    check_exchange(self.media)

    def test_source_marker_must_survive(self):
        self.media["uas"]["ID.BIN"] = marker("xhci")
        with self.assertRaises(RuntimeError):
            check_exchange(self.media)

    def test_private_fat_images_keep_script_and_marker(self):
        with tempfile.TemporaryDirectory() as work:
            for bits, mib in [(16, 16), (32, 64)]:
                image = Path(work) / f"fat{bits}.img"
                with image.open("xb") as stream:
                    stream.truncate(mib << 20)
                subprocess.run(["mkfs.fat", "-F", str(bits), image], check=True)
                add(image, "DO.SH", SCRIPT)
                add(image, "ID.BIN", marker("uas"))
                self.assertEqual(files(image), {"DO.SH": SCRIPT, "ID.BIN": marker("uas")})
                subprocess.run(["fsck.fat", "-n", image], check=True)


if __name__ == "__main__":
    unittest.main()
