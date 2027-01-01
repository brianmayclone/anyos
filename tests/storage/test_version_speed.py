"""Check the evidence required before comparing version workloads."""
import argparse
from contextlib import contextmanager
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from version_speed import KEYS, measure, parse, ratios

WRITE = (b"VS3203 large 1 ms=97\r\nVS3203 small 1 ms=97\n"
         b"VS3203 large 2 ms=97\nVS3203 small 2 ms=97\nVS3203 WRITE_OK\n")
WARM = WRITE.replace(b"VS3203 WRITE_OK", b"VS3203 WARM files=1025\nVS3203 WRITE_OK")
COLD = b"VS3203 COLD_OK\n"


def samples():
    return [dict(role=role, kernel=role, base="one", probe="fixed",
                 history_files=1025 if role == "after" else 0, ms=dict.fromkeys(KEYS, 97 if role == "before" else 100))
            for role in ("before", "after", "after", "before", "before", "after")]


class Speed(unittest.TestCase):
    def test_both_boots_use_same_private_disk(self):
        from version_speed import ROOT
        import sys
        with tempfile.TemporaryDirectory() as work, patch.object(sys, "path", sys.path.copy()), patch.dict("os.environ"):
            sys.path.insert(0, str(ROOT / "tests/compat"))
            base = Path(work).resolve()
            (base / "manifest.json").write_text("{}")
            args = argparse.Namespace(output=base / "run", base=base, role="before",
                                      probe=base / "probe", kernel=base / "kernel")
            args.probe.write_bytes(b"fixture")
            args.kernel.write_bytes(b"test")
            calls = []

            @contextmanager
            def boot(options, disk, fresh, online):
                self.assertEqual(disk.parent, options.output.resolve())
                self.assertTrue(fresh and options.persistent_overlay and not online)
                self.assertTrue(disk.is_file())
                (options.output / "verify.log").write_bytes(b"Found kernel: test (0x4 bytes)")
                def command(name, **kwargs):
                    calls.append(name)
                    if name == "versionspeed enabled":
                        return WARM
                    if name == "versionspeed history":
                        return b"VS3203 HISTORY_OK files=1025\n" + COLD
                    return COLD if name == "versionspeed verify" else WRITE
                yield argparse.Namespace(command=command)

            with patch("common_base.overlay", lambda base, disk, files: disk.touch()), \
                    patch("overlay_files.inject_esp_kernel"), patch("linux_gui.boot", boot), patch("builtins.print"):
                measure(args)
                args.output = base / "candidate"
                args.role = "after"
                measure(args)
            self.assertEqual(calls, ["versionspeed", "versionspeed verify",
                                     "versionspeed enabled", "versionspeed history"])
            self.assertFalse((base / "run/speed.qcow2").exists())
            self.assertFalse((args.output / "speed.qcow2").exists())
            for name in ("write.log", "cold.log", "sample.json"):
                self.assertTrue((args.output / name).is_file())

    def test_require_readback_and_times(self):
        self.assertEqual(parse(WRITE, COLD, "before"), dict.fromkeys(KEYS, 97))
        for write, cold in [(WRITE, b""), (WRITE, COLD * 2), (WRITE * 2, COLD),
                            (WRITE.replace(b"97", b"0"), COLD), (WRITE[25:], COLD),
                            (WRITE.replace(b"WRITE_OK", b"FAILED"), COLD)]:
            with self.assertRaises(ValueError):
                parse(write, cold, "before")

    def test_history_required_on_candidate(self):
        proof = b"VS3203 HISTORY_OK files=1025\r\n"
        self.assertEqual(parse(WARM, proof + COLD, "after"), dict.fromkeys(KEYS, 97))
        for broken in (WRITE, WARM.replace(b"1025", b"1024"), WARM * 2):
            with self.assertRaises(ValueError):
                parse(broken, proof + COLD, "after")
        for marker in (b"", proof * 2, proof.replace(b"1025", b"1024")):
            with self.assertRaises(ValueError):
                parse(WARM, marker + COLD, "after")
        with self.assertRaises(ValueError):
            parse(WRITE, proof + COLD, "before")
        data = samples()
        del data[1]["history_files"]
        with self.assertRaises(ValueError):
            ratios(data)

    def test_relative_throughput_each_workload(self):
        data = samples()
        self.assertEqual(ratios(data), dict.fromkeys(KEYS, .97))
        data[1]["ms"]["large2"] = 200
        self.assertEqual(ratios(data)["large2"], .97)
        data[2]["ms"]["large2"] = 110
        self.assertLess(ratios(data)["large2"], .97)
        self.assertEqual(ratios(data)["small2"], .97)

    def test_no_mixed_or_incomplete_runs(self):
        for key in ("base", "probe", "kernel", "role"):
            data = samples()
            data[-1][key] = "different"
            with self.assertRaises(ValueError):
                ratios(data)
        for data in (samples()[:-1], samples()[:4], samples()[::-1]):
            with self.assertRaises(ValueError):
                ratios(data)
