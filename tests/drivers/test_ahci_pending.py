"""Small protocol controls for the disposable SATA write test."""
from pathlib import Path
import select
import socket
import struct
import sys
import tempfile
from types import SimpleNamespace
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from ahci_pending import hold_write


class Pending(unittest.TestCase):
    def exercise(self, data, offset=4096, *, flush_after=4096, repeat=False):
        old = b"A" * 4096
        new = b"B" * 4096
        args = SimpleNamespace()
        with tempfile.TemporaryDirectory() as work:
            disk = Path(work) / "scratch"
            disk.write_bytes(bytes(8192))
            with hold_write(args, disk, new, old) as held:
                drives = args.adjust_qemu(["system", f"if=none,id=extra,format=raw,file={disk}"])
                self.assertEqual(drives[0], "system")
                with socket.socket(socket.AF_UNIX) as client:
                    client.settimeout(3)
                    client.connect(drives[1].split("nbd:unix:")[1])
                    self.assertEqual(len(client.recv(152, socket.MSG_WAITALL)), 152)

                    def send(cmd, pos, size, content=b""):
                        client.sendall(struct.pack(">IIQQI", 0x25609513, cmd, 9, pos, size) + content)

                    reply = struct.pack(">IIQ", 0x67446698, 0, 9)

                    def write_old(start, end):
                        if end > start:
                            send(1, 4096 + start, end - start, old[start:end])
                            self.assertEqual(client.recv(16, socket.MSG_WAITALL), reply)

                    if flush_after is None:
                        write_old(0, len(old))
                    else:
                        write_old(0, flush_after)
                        send(3, 0, 0)
                        self.assertEqual(client.recv(16, socket.MSG_WAITALL), reply)
                        write_old(flush_after, len(old))
                    if repeat:
                        write_old(3584, 4096)
                    send(0, 4096, len(old))
                    self.assertEqual(client.recv(4112, socket.MSG_WAITALL), reply + old)
                    self.assertFalse(held.is_set())
                    send(1, offset, len(data), data)
                    if data == new and offset == 4096 and flush_after == len(old) and not repeat:
                        self.assertTrue(held.wait(3))
                        self.assertFalse(select.select([client], [], [], 0.05)[0])
            self.assertFalse(hasattr(args, "adjust_qemu"))
            self.assertEqual(disk.read_bytes(), bytes(4096) + old)

    def test_no_reply_or_change(self):
        self.exercise(b"B" * 4096)

    def test_missing_flush(self):
        with self.assertRaisesRegex(RuntimeError, "no flush covering original pattern"):
            self.exercise(b"B" * 4096, flush_after=None)

    def test_flush_before_first_write(self):
        with self.assertRaisesRegex(RuntimeError, "no flush covering original pattern"):
            self.exercise(b"B" * 4096, flush_after=0)

    def test_flush_after_only_half_the_original_pattern(self):
        with self.assertRaisesRegex(RuntimeError, "no flush covering original pattern"):
            self.exercise(b"B" * 4096, flush_after=2048)

    def test_write_after_flush_invalidates_even_identical_bytes(self):
        with self.assertRaisesRegex(RuntimeError, "no flush covering original pattern"):
            self.exercise(b"B" * 4096, repeat=True)

    def test_wrong_old_data(self):
        with self.assertRaisesRegex(RuntimeError, "wrong old data"):
            self.exercise(b"B" * 4096, 0)

    def test_incomplete(self):
        with self.assertRaisesRegex(RuntimeError, "incomplete overwrite"):
            self.exercise(b"B" * 512)

    def test_outside_disk(self):
        with self.assertRaisesRegex(RuntimeError, "bad disk request"):
            self.exercise(b"B" * 4096, 8192)


if __name__ == "__main__":
    unittest.main()
