# SPDX-License-Identifier: MIT
"""Host checks for the cross-volume copy in fat_sticks.py."""
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import fat_sticks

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


class MountTest(unittest.TestCase):
    @staticmethod
    def log(mbr):
        # Arrival order differs from MEDIA. Public IDs need not match disk IDs.
        lines = []
        for public, disk, size, bits in [(3, 10, 512, 32), (5, 14, 300, 32),
                                        (6, 12, 64, 16), (8, 13, 256, 32)]:
            part = mbr and disk == 12
            extent = "Some(0) start=2048" if part else "None start=0"
            node = "sd" + chr(97 + disk) + ("1" if part else "")
            path = f"/Volumes/disk{disk}" + ("p1" if part else "")
            lines.extend([f"[123] [blockdev] registered: id={public} disk={disk} "
                          f"part={extent} size={size * 2048}",
                          f"[124] vfs: {path} has Fat{bits}",
                          f"[125]   [auto-mount] {node} -> {path} ({public})"])
        return "\r\n".join(lines).encode()

    def test_arrival_order_does_not_choose_copy_direction(self):
        for mbr in (False, True):
            paths = fat_sticks.mounted_media(self.log(mbr), mbr)
            self.assertEqual(paths, {"ehci": "/Volumes/disk12" + ("p1" if mbr else ""),
                                     "uas": "/Volumes/disk14", "xhci": "/Volumes/disk13",
                                     "card": "/Volumes/disk10"})

    def test_registration_confirms_transport_until_shutdown(self):
        for mbr in (False, True):
            mounts = self.log(mbr)
            paths = fat_sticks.mounted_media(mounts, mbr)
            events = (b"\r\nUSB Storage: registered as disk 12 (hd12) controller=Ehci protocol=0x50"
                      b"\r\nUSB Storage: registered as disk 13 (hd13) controller=Xhci protocol=0x50"
                      b"\r\nUSB Storage: registered as disk 14 (hd14) controller=Xhci protocol=0x62\r\n")
            log = mounts + events
            fat_sticks.check_transports(log, paths)
            fat_sticks.check_transports(events + mounts, paths)
            for bad in (mounts, log + events,
                        log.replace(b"Ehci", b"Xhci"), log.replace(b"hd13", b"hd12"),
                        log.replace(b"0x62", b"0x50"), log.replace(b"0x50", b"0x500"),
                        log + b"USB Storage: disk 14 (hd14) removed\n"):
                with self.subTest(mbr=mbr, log=bad), self.assertRaises(RuntimeError):
                    fat_sticks.check_transports(bad, paths)

    def test_four_paths_alone_do_not_identify_a_medium(self):
        log = self.log(True)
        for old, new in [(b"size=614400", b"size=614401"), (b"start=2048", b"start=1"),
                         (b"disk14 (5)", b"disk14 (8)"), (b"sdo ->", b"sdn ->"),
                         (b"disk13 has Fat32", b"disk13 has Fat16"),
                         (b"id=8 disk=13", b"id=5 disk=13"), (b"disk=10", b"disk=15")]:
            with self.subTest(field=old), self.assertRaises(RuntimeError):
                fat_sticks.mounted_media(log.replace(old, new), True)
        lines = log.splitlines()
        lines[0], lines[1] = lines[1], lines[0]
        with self.assertRaises(RuntimeError):
            fat_sticks.mounted_media(b"\n".join(lines), True)


class BootTest(unittest.TestCase):
    def test_only_the_private_kernel_overlay_is_writable(self):
        for kernel in (None, Path("kernel.elf")):
            with self.subTest(kernel=kernel), tempfile.TemporaryDirectory() as output:
                out = Path(output)
                original = out / "system.img"
                original.write_bytes(b"base")
                with tempfile.TemporaryDirectory(dir=out) as folder:
                    work = Path(folder)
                    private = work / "vm.qcow2"

                    def stop(args, disk, fresh):
                        self.assertTrue(fresh)
                        self.assertEqual(args.output, work)
                        self.assertEqual(args.persistent_overlay, kernel is not None)
                        self.assertEqual(disk, private if kernel else original)
                        (work / "verify.log").write_bytes(b"boot stopped")
                        raise RuntimeError("stop before boot")

                    with patch.object(fat_sticks, "MEDIA", []), \
                            patch.object(fat_sticks, "kernel_disk", return_value=private) as prepare, \
                            patch.object(fat_sticks.linux_gui, "boot", side_effect=stop):
                        with self.assertRaisesRegex(RuntimeError, "stop before boot"):
                            fat_sticks.run(original, out, work, kernel)
                        if kernel:
                            prepare.assert_called_once_with(original, kernel, work)
                        else:
                            prepare.assert_not_called()
                self.assertEqual((out / "verify.log").read_bytes(), b"boot stopped")
                self.assertEqual(original.read_bytes(), b"base")


class ChainTest(unittest.TestCase):
    def check_links(self, bits, links):
        with tempfile.TemporaryDirectory() as work:
            image = Path(work) / "chain.img"
            with image.open("xb") as stream:
                stream.truncate((16 if bits == 16 else 64) << 20)
            subprocess.run(["mkfs.fat", "-F", str(bits), image], check=True)
            with image.open("rb") as stream:
                boot = stream.read(512)
            cluster = boot[13] * 512
            first = 2 if bits == 16 else 3
            reserved = struct.unpack_from("<H", boot, 14)[0]
            length = (struct.unpack_from("<H", boot, 22)[0] if bits == 16
                      else struct.unpack_from("<I", boot, 36)[0])
            content = b"x" * (cluster + 1)
            add(image, "TEST.BIN", content)
            add(image, "NEXT.BIN", b"next")
            self.assertEqual(files(image), {"TEST.BIN": content, "NEXT.BIN": b"next"})
            for link, reason in links:
                with self.subTest(bits=bits, link=link):
                    with image.open("r+b") as stream:
                        for table in range(boot[16]):
                            stream.seek((reserved + table * length) * 512 + first * (bits // 8))
                            stream.write(link.to_bytes(bits // 8, "little"))
                    with self.assertRaisesRegex(ValueError, reason):
                        files(image)

    def test_padding_cannot_supply_file_data(self):
        with tempfile.TemporaryDirectory() as work:
            for bits, mib in [(16, 16), (32, 64)]:
                image = Path(work) / f"padded{bits}.img"
                with image.open("xb") as stream:
                    stream.truncate(mib << 20)
                subprocess.run(["mkfs.fat", "-F", str(bits), image], check=True)
                add(image, "TEST.BIN", b"fixture")
                with image.open("r+b") as stream:
                    boot = stream.read(512)
                    wide = bits == 32
                    length = struct.unpack_from("<I" if wide else "<H", boot, 36 if wide else 22)[0]
                    root = struct.unpack_from("<H", boot, 14)[0] + boot[16] * length
                    start = root + (struct.unpack_from("<H", boot, 17)[0] + 15) // 16
                    first = 3 if wide else 2
                    # Keep the original data and both FAT copies intact. Only
                    # move the declared end past, then into, TEST.BIN's cluster.
                    end = start + (first - 1) * boot[13]
                    for sectors in (end, end - 1, (mib << 11) + 1):
                        with self.subTest(bits=bits, sectors=sectors):
                            stream.seek(32 if wide else 19)
                            stream.write(struct.pack("<I" if wide else "<H", sectors))
                            stream.flush()
                            if sectors == end:
                                self.assertEqual(files(image), {"TEST.BIN": b"fixture"})
                            else:
                                with self.assertRaises(ValueError):
                                    files(image)

    def test_premature_end_of_chain(self):
        for bits in (16, 32):
            self.check_links(bits, [((1 << bits) - 1, "short chain")])

    def test_invalid_links(self):
        for bits in (16, 32):
            first = 2 if bits == 16 else 3
            bad = 0xfff7 if bits == 16 else 0xffffff7
            self.check_links(bits, [
                (first, "repeated cluster"),
                (first + 2, "repeated cluster"),  # NEXT.BIN owns this cluster
                (0, "invalid cluster"),
                (1, "invalid cluster"),
                (bad, "invalid cluster"),
                (bad - 8, "invalid cluster"),  # beyond the image
            ])


if __name__ == "__main__":
    unittest.main()
