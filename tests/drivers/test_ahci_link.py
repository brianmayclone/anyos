"""Synthetic boot logs for the private one- and two-disk SATA checks."""
import unittest

from ahci_link import verify

DMA = b"[OK] AHCI initialized (port 0, DMA mode)\n"
DISK = b"AHCI: port %d sig=0x00000101 det=3 (SATA disk)\n"
FIRST = b"AHCI: port 0 link power salp=1 alpe=0 hipm=1 dipm=0 dipm_on=0 link=active\n"
SECOND = b"AHCI: port 1 link power salp=1 alpe=0 hipm=0 dipm=1 dipm_on=0 link=active\n"
BOOT = DISK % 0 + FIRST + DMA
PAIR = BOOT + DISK % 1 + SECOND


class LinkSamples(unittest.TestCase):
    def test_controller_shared_but_capabilities_per_disk(self):
        verify(BOOT)
        verify(PAIR, scratch=True)
        verify(PAIR.replace(b"hipm=0 dipm=1 dipm_on=0", b"hipm=? dipm=? dipm_on=?"), scratch=True)

    def test_single_disk_rejects_extra_sample(self):
        with self.assertRaises(RuntimeError):
            verify(PAIR)

    def test_pair_requires_distinct_samples_and_signatures(self):
        for log in (BOOT, PAIR + SECOND, PAIR.replace(SECOND, FIRST), PAIR.replace(DISK % 1, b""),
                    PAIR.replace(b"port 1 link", b"port 10 link"), PAIR.replace(DMA, b"")):
            with self.subTest(log=log), self.assertRaises(RuntimeError):
                verify(log, scratch=True)

    def test_secondary_state_checked_independently(self):
        for before, after in ((b"salp=1", b"salp=0"), (b"alpe=0", b"alpe=1"),
                              (b"dipm_on=0", b"dipm_on=1"), (b"link=active", b"link=partial")):
            with self.subTest(field=before), self.assertRaises(RuntimeError):
                verify(PAIR.replace(SECOND, SECOND.replace(before, after)), scratch=True)

    def test_diagnostics_still_fail(self):
        with self.assertRaises(RuntimeError):
            verify(PAIR + b"AHCI flush failed\n", scratch=True)


if __name__ == "__main__":
    unittest.main()
