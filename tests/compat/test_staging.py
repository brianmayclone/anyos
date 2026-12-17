"""Host regression checks for the compatibility disk staging lifetime."""
from pathlib import Path
import tempfile
import unittest

from run import stage_image


class Staging(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.output = Path(work.name)

    @staticmethod
    def build(root, disk):
        root.mkdir()
        (root / "copied").write_bytes(b"copy")
        disk.write_bytes(b"disk")

    def test_only_complete_image_is_kept(self):
        disk = stage_image(self.output, self.build)
        self.assertEqual(list(self.output.iterdir()), [disk])
        self.assertEqual(disk.read_bytes(), b"disk")

    def test_interrupted_build_keeps_diagnostics(self):
        def interrupt(root, disk):
            self.build(root, disk)
            (self.output / "mkimage.log").write_text("stopped")
            raise KeyboardInterrupt

        with self.assertRaises(KeyboardInterrupt):
            stage_image(self.output, interrupt)
        self.assertEqual(list(self.output.iterdir()), [self.output / "mkimage.log"])

    def test_concurrent_or_existing_image_is_never_replaced(self):
        disk = self.output / "guest.img"

        def concurrent(root, partial):
            self.build(root, partial)
            disk.write_bytes(b"original")

        with self.assertRaises(FileExistsError):
            stage_image(self.output, concurrent)
        with self.assertRaises((AssertionError, RuntimeError)):
            stage_image(self.output, self.build)
        self.assertEqual(list(self.output.iterdir()), [disk])
        self.assertEqual(disk.read_bytes(), b"original")


if __name__ == "__main__":
    unittest.main()
