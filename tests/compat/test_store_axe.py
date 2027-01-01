"""Offline checks for the two Aegis installation logs."""

from itertools import permutations
import unittest
from unittest.mock import Mock, patch

from store_axe import AEGIS, Store, check_install


DOWNLOAD = (b"AXE-PROGRESS 45 Receiving package data",
            b"AXE-PROGRESS 82 Checking the publisher")
CACHED = (b"AXE_CACHE_HIT " + AEGIS.encode(),)
FINISH = (b"AXE-PROGRESS 87 Installing", b"AXE_FINDER_PUBLISHED " + AEGIS.encode())


def serial(records):
    return b"\r\n".join(records) + b"\r\n"


class InstallOrder(unittest.TestCase):
    def test_required_steps(self):
        for offline, start in ((False, DOWNLOAD), (True, CACHED)):
            expected = start + FINISH
            check_install(serial(expected), offline=offline)
            invalid = [order for order in permutations(expected) if order != expected]
            invalid.extend(expected[:i] + expected[i + 1:] for i in range(len(expected)))
            invalid.append(expected[:-1] + (expected[-1] + b".other",))
            for records in invalid:
                with self.subTest(records=records, offline=offline), self.assertRaises(RuntimeError):
                    check_install(serial(records), offline=offline)

    def test_download_before_cache_hit(self):
        with self.assertRaises(RuntimeError):
            check_install(serial(DOWNLOAD + CACHED + FINISH), offline=True)


class DownloadTime(unittest.TestCase):
    def install(self, times, chunks):
        guest = Mock()
        guest.wait.side_effect = chunks
        with patch("axe_store.time") as clock:
            clock.monotonic.side_effect = [0, *times]
            log = Store(guest, Mock()).install("aegis", AEGIS)
        return log, [call.args[1] for call in guest.wait.call_args_list]

    def test_slow_catalog_keeps_progress_records_and_deadline(self):
        chunks = [serial((line,)) for line in (*DOWNLOAD, *FINISH)]
        log, limits = self.install([0, 230, 460, 690], [chunks[0]] * 2 + chunks[1:])
        self.assertEqual(limits, [90, 240, 240, 240, 210])
        check_install(log)

    def test_stalled_catalog(self):
        with self.assertRaises(TimeoutError):
            self.install([0], [serial(DOWNLOAD), TimeoutError()])


if __name__ == "__main__":
    unittest.main()
