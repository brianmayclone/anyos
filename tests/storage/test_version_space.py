"""Synthetic full-volume reports. No disk or guest required."""
import unittest

from version_space import check


def sample():
    return {
        "cluster": 4096,
        "ready": dict(bitmap_free=8192, statfs_free=20480, reclaimable=12288, fixed=8192),
        "opened_size": 4096,
        "open": dict(bitmap_free=8192, statfs_free=16384, reclaimable=8192, fixed=12288),
        "appended": 16384,
        "next_write": "NoSpace",
        "full": dict(bitmap_free=0, statfs_free=0, reclaimable=0, fixed=12288),
        "current_ok": True, "appended_ok": True, "open_read_ok": True, "put_back_ok": True,
    }


class FullVolume(unittest.TestCase):
    def test_consumes_real_and_reclaimable_bytes(self):
        check(sample())

    def test_rejects_bad_accounting(self):
        for stage, key, wrong in [
            ("ready", "statfs_free", 8192),     # only physical space
            ("ready", "statfs_free", 28672),    # update counted as free
            ("open", "statfs_free", 20480),     # held version counted as free
            ("open", "fixed", 8192),
            ("full", "fixed", 4096),
            ("full", "reclaimable", -4096),
        ]:
            with self.subTest(stage=stage, key=key, wrong=wrong):
                report = sample()
                report[stage][key] = wrong
                with self.assertRaises(ValueError):
                    check(report)

    def test_rejects_premature_failure_or_unverified_data(self):
        for key, wrong in [
            ("appended", 8192), ("appended", 20480), ("appended", 16383),
            ("next_write", "IoError"), ("opened_size", 0), ("current_ok", False),
            ("open_read_ok", False), ("appended_ok", False), ("put_back_ok", False),
        ]:
            with self.subTest(key=key, wrong=wrong):
                report = sample()
                report[key] = wrong
                with self.assertRaises(ValueError):
                    check(report)


if __name__ == "__main__":
    unittest.main()
