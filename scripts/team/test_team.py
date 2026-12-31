import subprocess
import sys
from pathlib import Path
import tempfile
import time
import types
import unittest

import jobs
import team


class Codex:
    """The Codex service as far as the carrier uses it"""
    def __init__(self):
        self.events, self.told, self.fails = [], [], False

    def join(self, thread):
        return None

    def wait(self, seconds):
        events, self.events = self.events, []
        return events

    def tell(self, thread, text, turn=None):
        if self.fails:
            raise OSError("gone")
        self.told.append((thread, text, turn))
        return "turn"

    def close(self):
        pass


class Tests(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        root = Path(self.folder.name)
        (root / "list").write_text("# tmux\tfolder\tid\tname\nx\ty\tz\tanyOS Master\t1\nx\ty\tz\tanyOS GPU\t1\n")
        self.team = team.Team(root / "state", root / "list")
        self.team.change(team.SECOND, dict(thread="m", folder="/"))
        self.team.change("Codex Tests", dict(thread="t", folder="/"))
        self.codex, self.time = Codex(), time.time() + 1000
        self.carrier = team.Carrier(self.team, lambda: self.codex, lambda: self.time)
        self.carrier.quiet = 1e12

    def test_a_lead_gets_through_the_hourly_limit(self):
        self.carrier.service = self.codex
        self.carrier.sent["t"] = [self.time] * (team.HOURLY + 1)
        self.team.send("anyOS GPU", "Codex Tests", "chatter")
        self.carrier.deliver("Codex Tests", "t")
        self.assertEqual(self.codex.told, [])
        self.team.send(team.LEAD, "Codex Tests", "stop")
        self.carrier.deliver("Codex Tests", "t")
        self.assertIn("stop", self.codex.told[0][1])
        self.assertIn("chatter", self.codex.told[0][1])

    def test_post_reaches_both_kinds(self):
        self.assertEqual(self.team.send("Codex Tests", "gpu", "hello"), "anyOS GPU")
        self.assertIn("hello", team.shown(self.team.take("anyOS GPU")))
        self.assertEqual(self.team.take("anyOS GPU"), [])
        self.team.send("anyOS GPU", "Codex Tests", "work")
        self.carrier.round(0)
        thread, text, _ = self.codex.told[0]
        self.assertEqual(thread, "t")
        self.assertTrue(text.startswith(team.MARK) and "not the user" in text and "work" in text)
        with self.assertRaises(team.Wrong):
            self.team.send("a", "nobody", "x")
        with self.assertRaises(team.Wrong):
            self.team.send("a", "GPU", " \n")

    def test_nothing_is_lost(self):
        self.team.send("anyOS GPU", "Codex Tests", "work")
        self.codex.fails = True
        with self.assertRaises(OSError):
            self.carrier.round(0)
        self.carrier.drop()
        self.codex.fails = False
        self.carrier.round(0)
        self.assertEqual(len(self.codex.told), 1)

    def turn(self, words, seconds=600):
        self.codex.told.clear()
        self.codex.events = [dict(method="turn/started", params=dict(threadId="t", turn=dict(id="1")))]
        self.carrier.round(0)
        self.time += seconds
        self.codex.events = [
            dict(method="item/completed", params=dict(threadId="t", item=dict(type="agentMessage", text=words))),
            dict(method="turn/completed", params=dict(threadId="t", turn=dict(id="1", status="completed")))]
        self.carrier.round(0)
        return [(t, text) for t, text, _ in self.codex.told]

    def test_who_has_finished_goes_on_alone(self):
        self.carrier.round(0)
        ((to, text),) = self.turn("all green")
        self.assertEqual(to, "t")
        self.assertIn("Go on at once", text)
        # A turn that ends at once has nothing to do: the lead hears it, and the next push comes later.
        ((to, text),) = self.turn("nothing", 5)
        self.assertEqual((to, "nothing" in text), ("m", True))
        self.carrier.round(0)
        self.assertEqual(len(self.codex.told), 1)
        self.time += team.RETRY
        self.carrier.round(0)
        self.assertEqual(self.codex.told[-1][0], "t")

    def test_who_rests_at_the_start_is_pushed(self):
        self.carrier.round(0)
        self.time += 31
        self.carrier.round(0)
        self.assertEqual([t for t, _, _ in self.codex.told], ["t"])

    def test_the_second_lead_hears_who_waits(self):
        self.carrier.round(0)
        ((to, text),) = self.turn("**WARTET** auf anyOS Master: Nummer")
        self.assertEqual((to, "Nummer" in text), ("m", True))
        # It does not hear about itself.
        self.codex.events = [dict(method="turn/completed", params=dict(threadId="m", turn=dict(id="2", status="completed")))]
        self.carrier.round(0)
        self.assertEqual(len(self.codex.told), 1)

    def test_who_waits_for_a_place_is_told_to_start(self):
        self.carrier.round(0)
        ((to, text),) = self.turn("WARTET auf die VM-Zuteilung.")
        self.assertEqual((to, "queue NAME" in text), ("t", True))

    def test_who_has_a_job_rests_until_its_result(self):
        self.carrier.round(0)
        calls = []
        run = lambda command: calls.append(command) or types.SimpleNamespace(returncode=0)
        self.assertTrue(jobs.register(self.team.state, "Codex Tests", ["true"], run))
        self.assertEqual(self.turn("registered"), [])
        self.assertEqual(calls[0][0], "systemd-run")
        file = calls[0][-1]
        jobs.carry_out(file, lambda name, job: 3, self.team.send)
        self.assertEqual(jobs.pending(self.team.state, "Codex Tests"), [])
        self.carrier.round(0)
        self.assertIn("exit code 3", self.codex.told[-1][1])

    def test_a_job_without_its_program_is_forgotten(self):
        run = lambda command: types.SimpleNamespace(returncode=0)
        jobs.register(self.team.state, "Codex Tests", ["true"], run)
        self.assertEqual(len(jobs.pending(self.team.state, "Codex Tests")), 1)
        self.assertEqual(jobs.pending(self.team.state, "Codex Tests", lambda: time.time() + 99), [])

    def test_errors_reach_both_leads(self):
        self.carrier.round(0)
        self.codex.events = [dict(method="turn/completed", params=dict(threadId="t", turn=dict(
            id="1", status="failed", error=dict(message="limit reached"))))]
        self.carrier.round(0)
        self.assertIn("limit reached", team.shown(self.team.take(team.LEAD)))
        self.assertIn("limit reached", self.codex.told[0][1])

    def test_the_lead_changes_and_returns(self):
        self.team.send("Codex Tests", "Master", "question")
        path = self.team.post(team.LEAD)[0]
        path.rename(path.with_name(f"{int(self.time * 1e9)}.json"))
        self.carrier.round(0)
        self.assertEqual(self.team.lead(), team.LEAD)
        self.time += team.AWAY + 1
        self.carrier.round(0)
        self.assertEqual(self.team.lead(), team.SECOND)
        self.team.take(team.LEAD)
        self.carrier.round(0)
        self.assertEqual(self.team.lead(), team.LEAD)

    def test_two_sessions_cannot_run_for_ever(self):
        for _ in range(team.HOURLY + 5):
            self.team.send("anyOS GPU", "Codex Tests", "again")
            self.carrier.round(0)
        self.assertEqual(len(self.codex.told), team.HOURLY)
        self.assertEqual(len(self.team.take(team.LEAD)), 1)
        self.time += 3601
        self.carrier.round(0)
        self.assertEqual(len(self.codex.told), team.HOURLY + 1)

    def test_one_trims_for_all(self):
        calls = []
        def run(command, **_):
            calls.append(command)
            return types.SimpleNamespace(returncode=0, stdout="1 GiB trimmed", stderr="")
        self.assertIn("1 GiB trimmed", team.disk(self.team.state, True, run, lambda: self.time))
        with self.assertRaises(team.Wrong):
            team.disk(self.team.state, True, run, lambda: self.time + 60)
        self.assertEqual(len(calls), 1)

    def test_the_leads_hear_that_it_is_too_busy(self):
        self.carrier.quiet = 0
        self.carrier.watch_load(lambda: 80, lambda state: "who")
        self.carrier.watch_load(lambda: 80, lambda state: "who")
        self.assertEqual(len(self.team.take(team.LEAD)), 1)
        self.time += 3601
        self.carrier.watch_load(lambda: 10, lambda state: "who")
        self.assertEqual(self.team.take(team.LEAD), [])

    def test_heavy_jobs_wait_for_a_place(self):
        code = ("import sys; from pathlib import Path; import team; "
                "sys.exit(team.heavy(Path(sys.argv[1]), 'x', ['sleep', '0.4'], 0.05))")
        begin = time.monotonic()
        jobs = [subprocess.Popen([sys.executable, "-c", code, self.team.state], cwd=Path(team.__file__).parent, stderr=subprocess.DEVNULL) for _ in range(team.PLACES + 1)]
        self.assertEqual([job.wait() for job in jobs], [0] * len(jobs))
        self.assertGreater(time.monotonic() - begin, 0.8)
        self.assertEqual(list((self.team.state / "heavy").glob("*.json")), [])

    def test_heavy_jobs_start_in_the_order_of_arrival(self):
        folder = self.team.state / "heavy"
        folder.mkdir(exist_ok=True)
        said = self.team.state / "said"
        code = ("import sys; from pathlib import Path; import team; team.PLACES = 1; "
                "sys.exit(team.heavy(Path(sys.argv[1]), sys.argv[2], ['sh', '-c', f'echo {sys.argv[2]} >>{sys.argv[3]}; sleep 0.3'], 0.05))")
        def start(name, count):
            job = subprocess.Popen([sys.executable, "-c", code, self.team.state, name, said], cwd=Path(team.__file__).parent, stderr=subprocess.DEVNULL)
            while len(team.waiting(folder)) + len(team.heavy_jobs(self.team.state)) < count:
                time.sleep(0.01)
            return job
        with (folder / "0.lock").open("w") as busy:
            team.fcntl.flock(busy, team.fcntl.LOCK_EX)
            gone = start("gone", 1)
            jobs = [start(name, i) for i, name in enumerate(("a", "a", "b", "c"), 2)]
            gone.kill()
            gone.wait()
            team.write(folder / "0.json", dict(name="a", what="", time=0))  # a has a place already
            time.sleep(0.2)
        self.assertEqual([job.wait() for job in jobs], [0] * 4)
        order = said.read_text().split()
        self.assertEqual((order[0], sorted(order), order.index("b") < order.index("c")), ("b", ["a", "a", "b", "c"], True))
        self.assertEqual(list(folder.glob("*.wait")), [])

    def test_what_the_owner_typed_is_not_marked(self):
        self.team.send("the page", "Codex Tests", "Ja.", owner=True)
        self.assertEqual(team.shown(self.team.take("Codex Tests")), "Ja.")


class Waiting(unittest.TestCase):
    def test_the_lead_is_not_kept_waiting(self):
        import json, tempfile
        with tempfile.TemporaryDirectory() as folder:
            def put(at, sender):
                path = Path(folder) / f"{int(at * 1e9)}.json"
                path.write_text(json.dumps(dict(sender=sender, text="x")))
                return path
            colleague, lead = put(1000, "Codex Tools"), put(1001, "anyOS Master")
            self.assertFalse(team.due([], 15, 1002))
            self.assertFalse(team.due([colleague], 15, 1002))
            self.assertTrue(team.due([colleague], 15, 1900))
            self.assertTrue(team.due([colleague, lead], 15, 1002))


if __name__ == "__main__":
    unittest.main()
