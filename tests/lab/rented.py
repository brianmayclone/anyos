#!/usr/bin/env python3
"""The lab against a model of Hetzner's web service: limit, end and restart.

No computer is rented and no connection leaves this one.
"""
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import unittest
from urllib.parse import parse_qs

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/lab"))
import runner


class Robot(BaseHTTPRequestHandler):
    calls, date, broken = [], None, False

    def reply(self, value, code=200):
        body = json.dumps(value).encode()
        self.send_response(code)
        self.end_headers()
        self.wfile.write(body)

    def state(self):
        return {"cancellation": {"cancelled": Robot.date is not None, "cancellation_date": Robot.date,
                                 "reservation_possible": True}}

    def do_GET(self):
        Robot.calls.append(("GET", self.path, self.headers["Authorization"]))
        if self.path == "/server/321":
            self.reply({"server": {"server_ip": "192.0.2.1"}})
        elif self.path == "/server/321/cancellation":
            self.reply(self.state())
        elif self.path == "/reset/321":
            self.reply({"reset": {"type": ["sw", "hw", "man"]}})
        else:
            self.reply({"error": {"code": "SERVER_NOT_FOUND"}}, 404)

    def do_POST(self):
        fields = parse_qs(self.rfile.read(int(self.headers["Content-Length"])).decode())
        Robot.calls.append(("POST", self.path, fields))
        if self.path.endswith("/cancellation") and not Robot.broken:
            Robot.date = fields["cancellation_date"][0]
        self.reply(self.state())

    def log_message(self, *_):
        pass


class Lab(unittest.TestCase):
    def setUp(self):
        Robot.calls, Robot.date, Robot.broken = [], None, False
        self.server = HTTPServer(("127.0.0.1", 0), Robot)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.work = tempfile.TemporaryDirectory()
        self.config = Path(self.work.name) / "config"
        self.config.mkdir()
        self.access(0o600)
        self.limit(25)

    def tearDown(self):
        self.server.shutdown()
        self.server.server_close()
        self.work.cleanup()

    def access(self, mode):
        secret = self.config / "hetzner.json"
        secret.write_text('{"user": "u", "password": "secret-word"}')
        secret.chmod(mode)

    def limit(self, euro):
        (self.config / "limit.json").write_text(json.dumps({"month": euro, "vat": 19}))

    def lab(self, *words):
        env = os.environ | {"ANYOS_LAB_CONFIG": str(self.config), "ANYOS_LAB_STATE": self.work.name + "/state",
                            "ANYOS_LAB_ROBOT": f"http://127.0.0.1:{self.server.server_port}"}
        r = subprocess.run([sys.executable, ROOT / "scripts/lab/lab.py", *words], env=env, capture_output=True, text=True)
        self.assertNotIn("secret-word", r.stdout + r.stderr)
        return r

    def adopt(self, *more, days="3"):
        return self.lab("adopt", "skylake", "--number", "321", "--days", days, "--hour", "0.1357", *more)

    def posts(self):
        return [(p, f) for m, p, f in Robot.calls if m == "POST"]

    def test_end_is_fixed_before_use(self):
        r = self.adopt()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertRegex(Robot.date, r"^\d{4}-\d\d-\d\d$")
        self.assertEqual(self.posts()[0][1]["reserve_location"], ["false"])
        self.assertIn("at most", self.lab("status").stdout)

    def test_unconfirmed_end_is_an_error(self):
        Robot.broken = True
        r = self.adopt()
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("did not confirm", r.stderr)

    def test_limit(self):
        r = self.adopt("--setup", "49")
        self.assertIn("Refused", r.stderr)
        self.assertIsNotNone(Robot.date, "even then the computer has to end")
        self.assertIn("no running computer", self.lab("restart", "skylake").stderr)

    def test_no_limit_file_means_no_money(self):
        (self.config / "limit.json").unlink()
        self.assertIn("limit is 0.00", self.adopt().stderr)

    def test_end_and_restart(self):
        self.adopt()
        self.assertEqual(self.lab("restart", "skylake").returncode, 0)
        self.assertEqual(self.posts()[-1], ("/reset/321", {"type": ["hw"]}))
        self.assertEqual(self.lab("end", "skylake").returncode, 0)
        self.assertEqual(Robot.date, "now")
        self.assertIn("ended", self.lab("status").stdout)
        self.assertNotEqual(self.lab("end", "skylake").returncode, 0)

    def test_end_also_after_a_failed_run(self):
        self.adopt()
        r = self.lab("run", "/nowhere.json", "--on", "skylake", "--output", self.work.name + "/out", "--end")
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual(Robot.date, "now")

    def test_images_that_are_not_public_stay_here(self):
        self.adopt()
        folder = Path(self.work.name)
        (folder / "manifest.json").write_text(json.dumps({"commit": "0" * 40}))
        (folder / "job.json").write_text(json.dumps({"image": "a.img", "tests": []}))
        r = self.lab("run", str(folder / "job.json"), "--on", "skylake", "--output", self.work.name + "/out")
        self.assertIn("not on origin/main", r.stderr)

    def test_access_data_of_others(self):
        self.access(0o644)
        self.assertIn("chmod 600", self.adopt().stderr)
        self.assertEqual(Robot.calls, [])

    def test_cards_of_this_computer_stay(self):
        job = Path(self.work.name) / "job.json"
        job.write_text(json.dumps({"image": "a.img", "devices": ["0000:01:00.0"], "tests": [{"name": "a", "expect": "b"}]}))
        self.assertIn("never given", self.lab("run", str(job), "--output", self.work.name + "/out").stderr)


class HandOver(unittest.TestCase):
    """The group of a card in a model of /sys/bus/pci"""

    def group(self, folder, names):
        for name, kind in names.items():
            device = folder / "devices" / name
            device.mkdir(parents=True)
            (device / "class").write_text(kind + "\n")
        for name in names:
            group = folder / "devices" / name / "iommu_group/devices"
            group.mkdir(parents=True)
            for other in names:
                (group / other).symlink_to(folder / "devices" / other)

    def test_group(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            self.group(folder, {"0000:0d:00.0": "0x030000", "0000:0d:00.1": "0x040300", "0000:00:08.1": "0x060400"})
            with self.assertRaisesRegex(SystemExit, "0000:0d:00.1"):
                runner.hand_over(["0000:0d:00.0"], folder)
            with self.assertRaisesRegex(SystemExit, "no device"):
                runner.hand_over(["0000:0e:00.0"], folder)
            with self.assertRaisesRegex(SystemExit, "no PCI address"):
                runner.hand_over(["../../x"], folder)


if __name__ == "__main__":
    unittest.main()
