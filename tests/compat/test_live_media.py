# SPDX-License-Identifier: MIT
"""Offline checks for the live-media acceptance evidence."""
from pathlib import Path
from tempfile import TemporaryDirectory
import struct
import unittest
from unittest.mock import patch
from types import SimpleNamespace

import live_media

from live_media import check_stick, digest, verify_counters, verify_params


class LiveMedia(unittest.TestCase):
    def test_require_the_save_request_even_when_memory_is_expected(self):
        verify_params(b'Boot params: "live=save verbose iso_disk esp=42"', False)
        verify_params(b'Boot params: "live=save iso_cd"', False, True)
        verify_params(b'Boot params: "setup verbose iso_cd"', True, True)
        for flags in (b'live iso_disk', b'live=save iso_cd', b'setup live=save iso_disk',
                      b'live=save iso_disk iso_cd', b'live=save live=save iso_disk'):
            with self.subTest(flags=flags), self.assertRaises(RuntimeError):
                verify_params(b'Boot params: "' + flags + b'"', False)
        with self.assertRaises(RuntimeError):
            verify_params(b'Boot params: "setup iso_cd"' * 2, True, True)

    def test_raw_medium_synced_after_copy_and_extension(self):
        with TemporaryDirectory() as work:
            iso = Path(work) / "tiny.iso"
            iso.write_bytes(b"ISO")
            sizes = []
            def record_size(fd):
                sizes.append(live_media.os.fstat(fd).st_size)
            with patch.object(live_media.os, "fsync", side_effect=record_size):
                disk = live_media.medium(iso, Path(work) / "stick.raw")
            self.assertEqual(sizes, [3 + (512 << 20)])
            with disk.open("rb") as stream:
                self.assertEqual(stream.read(4), b"ISO\0")

    def test_hash_covers_spare_space_after_iso(self):
        with TemporaryDirectory() as work:
            disk = Path(work) / 'disk.raw'
            disk.write_bytes(b'ISO' + bytes(8192))
            before = digest(disk)
            with disk.open('r+b') as handle:
                handle.seek(-1, 2)
                handle.write(b'x')
            self.assertNotEqual(before, digest(disk))

    def test_only_new_entry_may_change_in_iso(self):
        with TemporaryDirectory() as work:
            iso, stick = Path(work) / 'source', Path(work) / 'stick'
            iso.write_bytes(bytes(1024))
            data = bytearray(2048)
            data[466] = 0xda
            struct.pack_into('<II', data, 470, 2, 2)
            stick.write_bytes(data)
            check_stick(iso, stick)
            for offset in (0, 466, 470, 474, 511, 1023):
                bad = data.copy()
                bad[offset] ^= 1 if offset == 474 else 3
                stick.write_bytes(bad)
                with self.subTest(offset=offset), self.assertRaises(RuntimeError):
                    check_stick(iso, stick)

    def test_collect_counters_even_when_shell_input_fails(self):
        with TemporaryDirectory() as work, patch.object(live_media, "Machine") as machine, \
                patch.object(live_media, "check_writes") as counters:
            iso = Path(work) / "tiny.iso"
            iso.write_bytes(b"ISO")
            vm = machine.return_value.__enter__.return_value
            vm.log.read_bytes.return_value = b'Boot params: "live=save iso_disk"'
            vm.guest.command.side_effect = RuntimeError("copy failed")
            with patch.object(live_media, "medium", side_effect=live_media.shutil.copyfile), \
                    self.assertRaisesRegex(RuntimeError, "copy failed"):
                live_media.run(SimpleNamespace(iso=iso), Path(work), "late", False)
            counters.assert_called_once()
            self.assertEqual(set(counters.call_args.args[1]), {"hd", "stick"})

    def test_missing_counter_or_reverted_write_is_not_clean(self):
        zero = dict(wr_operations=0, wr_bytes=0, unmap_operations=0, unmap_bytes=0)
        rows = [dict(device='hd', stats=zero)]
        verify_counters(rows, ['hd'])
        with self.assertRaises(RuntimeError):
            verify_counters(rows, ['hd', 'stick'])
        for key in zero:
            for value in (1, None):
                stats = zero.copy()
                if value:
                    stats[key] = value
                else:
                    del stats[key]
                with self.subTest(key=key, value=value), self.assertRaises(RuntimeError):
                    verify_counters([dict(device='hd', stats=stats)], ['hd'])


if __name__ == '__main__':
    unittest.main()
