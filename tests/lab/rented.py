#!/usr/bin/env python3
"""The lab against a model of Hetzner's web service: limit, end and restart.

No computer is rented and no connection leaves this one.
"""
from datetime import timedelta
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from urllib.error import HTTPError, URLError
from urllib.parse import parse_qs, urlencode
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/lab"))
import book
import runner
import runs


class Robot(BaseHTTPRequestHandler):
    calls, date, broken, stuck = [], None, False, False
    status, refuse = "in process", False
    wall, mine, shuts = {}, "", True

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
        elif self.path == "/mine":
            self.send_response(200)
            self.end_headers()
            self.wfile.write(Robot.mine.encode())
        elif self.path == "/firewall/321":
            wall, Robot.wall = Robot.wall, dict(Robot.wall, status="active")
            self.reply({"firewall": wall})
        elif self.path == "/reset/321":
            self.reply({"reset": {"type": ["sw", "hw", "man"]}})
        elif self.path == "/order/server_market/product/77":
            free = {"net": "0.0000"}
            self.reply({"product": {"cpu": "Intel Core i7-6700", "description": ["2x SSD"], "price_hourly": "0.1330",
                                    "price_setup": "0.0000", "orderable_addons": [{"id": "primary_ipv4", "prices": [
                                        {"price": {"hourly_net": "0.0027"}, "price_setup": free}]}]}})
        elif self.path == "/order/server_market/transaction/B1":
            done = Robot.status == "ready"
            self.reply({"transaction": {"status": Robot.status, "server_number": 321 if done else None,
                                        "server_ip": "192.0.2.1" if done else None}})
        else:
            self.reply({"error": {"code": "SERVER_NOT_FOUND"}}, 404)

    def do_DELETE(self):
        Robot.calls.append(("DELETE", self.path, None))
        Robot.date = None
        self.send_response(200)
        self.end_headers()

    def do_POST(self):
        fields = parse_qs(self.rfile.read(int(self.headers["Content-Length"])).decode())
        Robot.calls.append(("POST", self.path, fields))
        if self.path.endswith("/cancellation") and Robot.date not in (None, "now"):
            return self.reply({"error": {"code": "CONFLICT"}}, 409)
        if self.path.endswith("/cancellation") and Robot.stuck and fields["cancellation_date"] == ["now"]:
            return self.reply({"error": {"code": "INTERNAL_ERROR"}}, 500)
        if self.path.endswith("/cancellation") and not Robot.broken:
            Robot.date = fields["cancellation_date"][0]
        if self.path == "/firewall/321":
            names = [fields[f"rules[input][{i}][name]"][0] for i in range(9) if f"rules[input][{i}][name]" in fields]
            Robot.wall = {"status": "in process", "filter_ipv6": Robot.shuts,
                          "rules": {"input": [{"name": name} for name in names]}}
            return self.reply({"firewall": Robot.wall}, 202)
        if self.path == "/key":
            return self.reply({"key": {"fingerprint": "15:28"}}, 201)
        if self.path == "/order/server_market/transaction":
            if Robot.refuse:
                return self.reply({"error": {"code": "PRECONDITION_FAILED"}}, 412)
            return self.reply({"transaction": {"id": "B1"}}, 201)
        self.reply(self.state())

    def log_message(self, *_):
        pass


class Model(unittest.TestCase):
    def setUp(self):
        Robot.calls, Robot.date, Robot.broken, Robot.stuck = [], None, False, False
        Robot.status, Robot.refuse = "in process", False
        Robot.wall, Robot.mine, Robot.shuts = {}, "192.0.2.77\n", True
        self.server = HTTPServer(("127.0.0.1", 0), Robot)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.work = tempfile.TemporaryDirectory()
        self.config = Path(self.work.name) / "config"
        self.config.mkdir()
        self.access(0o600)
        self.limit(25)
        (self.config / "key.pub").write_text("ssh-ed25519 AAAA anyos-lab")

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

    more = {}

    def lab(self, *words):
        env = os.environ | self.more | {"ANYOS_LAB_CONFIG": str(self.config), "ANYOS_LAB_STATE": self.work.name + "/state",
                            "ANYOS_LAB_ROBOT": f"http://127.0.0.1:{self.server.server_port}",
                            "ANYOS_LAB_MINE": f"http://127.0.0.1:{self.server.server_port}/mine", "ANYOS_LAB_PAUSE": "0"}
        r = subprocess.run([sys.executable, ROOT / "scripts/lab/lab.py", *words], env=env, capture_output=True, text=True)
        self.assertNotIn("secret-word", r.stdout + r.stderr)
        return r


class Lab(Model):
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

    def page(self):
        return json.loads(self.lab("state").stdout)["computers"][0]

    def test_provider_that_only_cancels_at_once(self):
        Robot.broken = True
        r = self.adopt()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("WARNING", r.stdout)
        self.assertFalse(self.page()["provider_ends"])
        self.lab("due")
        self.assertNotEqual(Robot.date, "now", "not over its last day yet")
        # Two days late, because this computer was off
        Robot.broken = False
        path = Path(self.work.name) / "state/book.json"
        kept = json.loads(path.read_text())
        kept["computers"][0]["until"] = kept["computers"][0]["latest"] = (book.now() - timedelta(days=2)).isoformat()
        kept["computers"][0]["begin"] = (book.now() - timedelta(days=5)).isoformat()
        path.write_text(json.dumps(kept))
        self.assertFalse(self.page()["over"])
        self.assertGreater(self.page()["spent"], 5 * 24 * 0.1357 * 1.19 - .01, "the late days cost as well")
        self.assertEqual(self.lab("due").returncode, 0)
        self.assertEqual(Robot.date, "now")
        self.assertTrue(self.page()["over"])

    def late(self):
        """The three days are over, the day at the provider is not."""
        path = Path(self.work.name) / "state/book.json"
        kept = json.loads(path.read_text())
        kept["computers"][0]["until"] = (book.now() - timedelta(minutes=1)).isoformat()
        path.write_text(json.dumps(kept))

    def test_ends_after_its_days_and_not_at_midnight(self):
        self.adopt()
        self.assertEqual(self.lab("due").returncode, 0)
        self.assertNotEqual(Robot.date, "now")
        self.late()
        self.assertEqual(self.lab("due").returncode, 0)
        self.assertEqual(Robot.date, "now")
        self.assertTrue(self.page()["over"])

    def test_day_stays_if_it_cannot_end_at_once(self):
        self.adopt()
        day, Robot.stuck = Robot.date, True
        self.late()
        self.assertIn("INTERNAL_ERROR", self.lab("due").stderr)
        self.assertEqual(Robot.date, day)
        self.assertTrue(self.page()["provider_ends"])
        self.assertFalse(self.page()["over"])

    def test_rescue(self):
        self.adopt()
        Robot.calls.clear()
        r = self.lab("rescue", "skylake")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.posts()[-2:], [("/boot/321/rescue", {"os": ["linux"], "authorized_key[]": ["15:28"]}),
                                             ("/reset/321", {"type": ["hw"]})])

    def test_firewall(self):
        self.adopt()
        self.assertEqual(self.lab("firewall", "skylake").returncode, 0)
        sent = [c[2] for c in Robot.calls if c[:2] == ("POST", "/firewall/321")]
        self.assertEqual(sent[0]["rules[input][0][src_ip]"], ["192.0.2.77/32"])
        self.assertEqual(sent[0]["filter_ipv6"], ["true"])
        self.assertEqual(sent[0]["rules[input][1][tcp_flags]"], ["ack"])
        self.assertEqual(self.lab("firewall", "skylake", "--closed").returncode, 0)
        self.assertNotIn("192.0.2.77", str([c[2] for c in Robot.calls if c[:2] == ("POST", "/firewall/321")][-1]))
        self.assertEqual([r["name"] for r in Robot.wall["rules"]["input"]], ["answers"])

    def test_firewall_that_is_not_shut(self):
        self.adopt()
        Robot.mine = "<html>"
        self.assertIn("not known", self.lab("firewall", "skylake").stderr)
        self.assertFalse(any(c[:2] == ("POST", "/firewall/321") for c in Robot.calls))
        Robot.mine, Robot.shuts = "192.0.2.77", False
        self.assertIn("do not start anyOS", self.lab("firewall", "skylake").stderr)

    def order(self, *more, cpu="i7-6700"):
        return self.lab("order", "skylake", "--product", "77", "--cpu", cpu, "--days", "3", *more)

    def sent(self):
        return [f for p, f in self.posts() if p == "/order/server_market/transaction"]

    def test_order_is_only_checked_without_buy(self):
        r = self.order()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual([f.get("test") for f in self.sent()], [["true"]])
        self.assertEqual(json.loads(self.lab("state").stdout)["computers"], [])
        for refused in (self.order("--buy", cpu="i7-7700"), (self.limit(5), self.order("--buy"))[1]):
            self.assertIn("Refused", refused.stderr)
        self.assertEqual(len(self.sent()), 1)

    def test_order(self):
        r = self.order("--buy")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.sent(), [{"product_id": ["77"], "authorized_key[]": ["15:28"], "addon[]": ["primary_ipv4"]}])
        self.assertIn("already", self.order("--buy").stderr)
        self.assertEqual(self.lab("due").returncode, 0)
        self.assertTrue(self.page()["waiting"])
        self.assertIn("not ready", self.lab("end", "skylake").stderr)
        Robot.status = "ready"
        self.assertEqual(self.lab("due").returncode, 0)
        self.assertRegex(Robot.date, r"^\d{4}-\d\d-\d\d$", "its end is fixed as soon as it is there")
        self.assertFalse(self.page()["waiting"])
        self.assertEqual(self.lab("end", "skylake").returncode, 0)
        self.assertEqual(Robot.date, "now")

    def test_refused_order(self):
        Robot.refuse = True
        self.assertIn("412", self.order("--buy").stderr)
        self.assertEqual(json.loads(self.lab("state").stdout)["computers"], [])

    def warnings(self):
        return " ".join(json.loads(self.lab("state").stdout)["warnings"])

    def test_guard_that_does_not_work_is_seen(self):
        self.assertEqual(self.warnings(), "")
        Robot.broken = True
        self.adopt()
        self.assertIn("never run", self.warnings())
        self.lab("due")
        self.assertEqual(self.warnings(), "")
        path = Path(self.work.name) / "state/timer.json"
        early = (book.now() - timedelta(days=2)).isoformat()
        path.write_text(json.dumps(json.loads(path.read_text()) | {"last": early}))
        self.assertIn("has not run since", self.warnings())
        self.lab("due")
        self.assertIn("was off from", self.warnings())
        # The computer is late and the access data are gone.
        pages = Path(self.work.name) / "state/book.json"
        kept = json.loads(pages.read_text())
        kept["computers"][0]["until"] = kept["computers"][0]["latest"] = early
        pages.write_text(json.dumps(kept))
        (self.config / "hetzner.json").unlink()
        self.assertNotEqual(self.lab("due").returncode, 0)
        self.assertIn("failed: skylake: The access data are missing", self.warnings())

    def test_limit(self):
        r = self.adopt("--setup", "49")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("Refused", r.stdout)
        self.assertIsNotNone(Robot.date, "even then the computer has to end")
        self.assertTrue(self.page()["blocked"])
        self.assertGreater(self.page()["most"], 25)
        folder = Path(self.work.name)
        (folder / "job.json").write_text(json.dumps({"image": "a.img", "tests": []}))
        r = self.lab("run", str(folder / "job.json"), "--on", "skylake", "--output", self.work.name + "/out")
        self.assertIn("over the limit", r.stderr)

    def test_no_limit_file_means_no_money(self):
        (self.config / "limit.json").unlink()
        self.assertIn("limit is 0.00", self.adopt().stdout)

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

    def test_state_for_the_page(self):
        self.adopt()
        before = json.loads(self.lab("state").stdout)
        self.assertEqual([before["limit"], len(before["computers"]), before["runs"]], [25, 1, []])
        computer = before["computers"][0]
        self.assertFalse(computer["over"])
        self.assertLess(computer["spent"], computer["most"])
        self.assertLessEqual(before["most"], before["limit"])
        self.assertNotIn("192.0.2.1", json.dumps(before))
        # A run that fails early is kept with its reason.
        folder = Path(self.work.name)
        (folder / "manifest.json").write_text(json.dumps({"commit": "0" * 40}))
        (folder / "job.json").write_text(json.dumps({"title": "Intel HD 530", "image": "a.img", "tests": [
            {"name": "start", "expect": "x"}]}))
        self.lab("run", str(folder / "job.json"), "--on", "skylake", "--output", self.work.name + "/out")
        run = json.loads(self.lab("state").stdout)["runs"][0]
        self.assertEqual([run["title"], run["on"], run["state"]], ["Intel HD 530", "skylake", "ended"])
        self.assertEqual(run["tests"], [{"name": "start", "picture": False}])
        self.assertIn("not on origin/main", run["trouble"])
        self.lab("end", "skylake")
        self.assertTrue(json.loads(self.lab("state").stdout)["computers"][0]["over"])

    def test_access_data_of_others(self):
        self.access(0o644)
        self.assertIn("chmod 600", self.adopt().stderr)
        self.assertEqual(Robot.calls, [])

    def test_cards_of_this_computer_stay(self):
        job = Path(self.work.name) / "job.json"
        job.write_text(json.dumps({"image": "a.img", "devices": ["0000:01:00.0"], "tests": [{"name": "a", "expect": "b"}]}))
        self.assertIn("never given", self.lab("run", str(job), "--output", self.work.name + "/out").stderr)


SSH = """#!/usr/bin/env python3
import json, pathlib, sys
here, command = pathlib.Path(__file__).parent, sys.argv[-1]
with (here / "said").open("a") as file:
    file.write(command + "\\n")
boots = here / "boots"
count = int(boots.read_text()) if boots.exists() else 0
if "systemctl reboot" in command:
    boots.write_text(str(count + 1))
elif "boot_id" in command:
    print(count)
elif command.startswith("test -x"):
    sys.exit(0 if (here / "rescue").exists() else 1)
elif command.startswith("lsblk"):
    print(json.dumps({"blockdevices": [{"name": n, "type": t, "tran": b, "size": 1} for n, t, b in
        [("loop0", "loop", None), ("sda", "disk", "sata"), ("nvme1n1", "disk", "nvme"), ("nvme0n1", "disk", "nvme"),
         ("sdb", "disk", "usb")]]}))
elif command.startswith("ls /root/images"):
    print("/root/images/Ubuntu-2404-noble-amd64-base.tar.zst")
    print("/root/images/Ubuntu-2404-noble-amd64-base.tar.zst.sig")
elif "apt-get" in command and (here / "broken").exists():
    sys.exit("no network")
"""


class Setup(Model):
    """Linux for a rented computer, with a model of ssh"""

    def test_setup(self):
        self.lab("adopt", "skylake", "--number", "321", "--days", "3", "--hour", "0.1357")
        tools = Path(self.work.name) / "tools"
        tools.mkdir()
        (tools / "ssh").write_text(SSH)
        (tools / "ssh").chmod(0o755)
        (tools / "rescue").touch()
        self.more = {"PATH": f"{tools}:{os.environ['PATH']}", "ANYOS_LAB_PAUSE": "0.01"}
        known = Path(self.work.name) / "state/hosts-skylake"
        known.write_text("key of the rescue system")
        r = self.lab("setup", "skylake")
        self.assertEqual(r.returncode, 0, r.stderr)
        said = (tools / "said").read_text()
        self.assertIn(" -d nvme0n1 ", said)
        self.assertEqual(said.count("installimage -a"), 1)
        self.assertFalse(known.exists())
        # On a computer that has its Linux nothing is erased.
        (tools / "rescue").unlink()
        (tools / "said").unlink()
        self.assertEqual(self.lab("setup", "skylake").returncode, 0)
        self.assertNotIn("installimage -a", (tools / "said").read_text())
        (tools / "rescue").touch()
        (tools / "said").unlink()
        self.assertIn("no disk sdb", self.lab("setup", "skylake", "--disk", "sdb").stderr)
        self.assertEqual(self.lab("setup", "skylake", "--disk", "nvme1n1").returncode, 0)
        self.assertIn(" -d nvme1n1 ", (tools / "said").read_text())
        (tools / "rescue").unlink()
        (tools / "broken").touch()
        self.assertIn("no network", self.lab("setup", "skylake").stderr)


class Guard(unittest.TestCase):
    def test_command(self):
        with tempfile.TemporaryDirectory() as work:
            for name in ("systemctl", "systemd-run"):
                (Path(work) / name).write_text(f"#!/bin/sh\necho {name} $* >> {work}/said\n")
                (Path(work) / name).chmod(0o755)
            old = os.environ["PATH"]
            self.addCleanup(os.environ.update, PATH=old)
            os.environ["PATH"] = f"{work}:{old}"
            runner.guard(500)
            runner.guard(0)
            said = (Path(work) / "said").read_text().splitlines()
            self.assertIn("--on-active=500 systemctl reboot --force", said[1])
            self.assertEqual(len(said), 3)


class Access(Model):
    """The page for the access data, on this computer only"""

    def test_link(self):
        (self.config / "hetzner.json").unlink()
        tools = Path(self.work.name) / "tools"
        tools.mkdir()
        (tools / "systemctl").write_text("#!/bin/sh\n")
        (tools / "systemctl").chmod(0o755)
        env = os.environ | {"ANYOS_LAB_CONFIG": str(self.config), "ANYOS_LAB_ADDRESS": "127.0.0.1",
                            "ANYOS_LAB_ROBOT": f"http://127.0.0.1:{self.server.server_port}",
                            "XDG_CONFIG_HOME": self.work.name + "/xdg",
                            "XDG_DATA_HOME": self.work.name + "/data", "ANYOS_LAB_STATE": self.work.name + "/state", "PATH": f"{tools}:{os.environ['PATH']}"}
        (self.config / "key").touch()
        out = subprocess.run([sys.executable, ROOT / "scripts/lab/access.py", "--link"], env=env, capture_output=True,
                             text=True, timeout=20)
        address = out.stdout.split()[-1]
        with self.assertRaises(HTTPError):
            urlopen(address[:-1], timeout=10)
        self.assertIn("type=\"password\"", urlopen(address, timeout=10).read().decode())
        answer = urlopen(address, urlencode({"user": "#ws+a", "password": "secret-word", "month": "25"}).encode(), timeout=10)
        text = answer.read().decode()
        self.assertIn("Anmeldung klappt", text)
        self.assertNotIn("secret-word", text)
        self.assertEqual((self.config / "hetzner.json").stat().st_mode & 0o777, 0o600)
        self.assertEqual(json.loads((self.config / "hetzner.json").read_text())["password"], "secret-word")
        for limit, good in (("0", True), ("much", False)):
            r = subprocess.run([sys.executable, ROOT / "scripts/lab/access.py", "--stdin"], env=env, capture_output=True,
                               text=True, input=json.dumps({"user": "#ws+a", "password": "secret-word", "month": limit}))
            self.assertEqual(json.loads(r.stdout)["good"], good)
            self.assertNotIn("secret-word", r.stdout + r.stderr)
        # The timer uses a copy that runs without this folder.
        copy = Path(self.work.name) / "data/anyos-lab/lab.py"
        unit = (Path(self.work.name) / "xdg/systemd/user/anyos-lab-due.service").read_text()
        self.assertIn(f'"{copy}" due', unit)
        self.assertEqual(subprocess.run([sys.executable, copy, "due"], env=env, cwd="/").returncode, 0)
        time.sleep(.5)
        with self.assertRaises(URLError):
            urlopen(address, timeout=10)

    def test_console(self):
        env = os.environ | {"ANYOS_LAB_CONFIG": str(self.config), "ANYOS_LAB_ADDRESS": "127.0.0.1"}
        (self.config / "key").touch()
        (self.config / "key.pub").touch()
        out = subprocess.run([sys.executable, ROOT / "scripts/lab/access.py", "--console"], env=env, capture_output=True,
                             text=True, timeout=20)
        address = out.stdout.split()[-1]
        given = {"address": "http://console.example", "user": "guest", "password": "secret-word"}
        self.assertIn("Nichts gespeichert", urlopen(address, urlencode(given).encode(), timeout=10).read().decode())
        given["address"] = "https://console.example"
        text = urlopen(address, urlencode(given).encode(), timeout=10).read().decode()
        self.assertIn("Gespeichert", text)
        self.assertNotIn("secret-word", text)
        path = self.config / "console.json"
        self.assertEqual(path.stat().st_mode & 0o777, 0o600)
        self.assertEqual(json.loads(path.read_text()), given)


class Runs(unittest.TestCase):
    """The record of a run while it goes on, and after it was broken off"""

    def test_progress(self):
        with tempfile.TemporaryDirectory() as work:
            work, old = Path(work), book.STATE
            book.STATE = work / "state"
            self.addCleanup(setattr, book, "STATE", old)
            job = {"image": str(work / "a.img"), "tests": [{"name": "one"}, {"name": "two"}]}
            (work / "out/two").mkdir(parents=True)
            (work / "out/two/test.json").write_text('{"result": "PASS"}')  # of an earlier run
            with self.assertRaises(KeyboardInterrupt), runs.recorded(job, work / "job.json", None, work / "out"):
                (work / "out/one").mkdir()
                (work / "out/one/test.json").write_text('{"name": "one", "result": "PASS", "seconds": 3}')
                (work / "out/one/screen.png").write_bytes(b"picture")
                now = runs.listed()[0]
                self.assertEqual([now["state"], now["title"]], ["going", "job"])
                self.assertEqual([t.get("result") for t in now["tests"]], ["PASS", None])
                raise KeyboardInterrupt
            now = runs.listed()[0]
            self.assertEqual([now["state"], now["trouble"]], ["ended", "KeyboardInterrupt"])
            self.assertTrue(now["tests"][0]["picture"])
            # Nobody could write the end, for example after a power failure.
            path = book.STATE / "runs" / now["id"] / "run.json"
            kept = json.loads(path.read_text())
            del kept["ended"], kept["results"]
            path.write_text(json.dumps(kept))
            self.assertEqual(runs.listed()[0]["state"], "broken off")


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
