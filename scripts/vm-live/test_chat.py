"""Reading made-up transcripts. Needs only Pillow."""
import base64
import io
import json
from pathlib import Path
import tempfile
import threading
import time
import unittest
from http.server import ThreadingHTTPServer
from urllib.request import Request, urlopen
from urllib.error import HTTPError

from PIL import Image

import chat
import server
import usage


def entry(role, content, second, **more):
    return json.dumps(dict(parentUuid=None, isSidechain=False, message=dict(role=role, content=content), type=role,
                           uuid=f"u{second}", timestamp=f"2026-12-27T08:00:{second:02}.000Z", **more),
                      separators=(",", ":")) + "\n"


def picture(second):
    out = io.BytesIO()
    Image.new("RGB", (1200, 600), "navy").save(out, "PNG")
    source = dict(type="base64", media_type="image/png", data=base64.b64encode(out.getvalue()).decode())
    return entry("user", [dict(type="tool_result", tool_use_id="t1", content=[dict(type="image", source=source)])], second)


class Limits(unittest.TestCase):
    def test_read(self):
        limits = usage.read("You use your subscription\n\nCurrent session: 3% used · resets 11:30pm (Europe/Berlin)\n"
                            "Current week (all models): 10% used · day 1 of 7 · resets Jan 3, 2027, 3am (Europe/Berlin)\n"
                            "Current week (Fable): 0% used · resets soon\n  99%  Run fewer sessions")
        self.assertEqual([(l["kind"], l["scope"], l["used"]) for l in limits],
                         [("session", "", 3), ("week", "", 10), ("week", "Fable", 0)])
        self.assertEqual(usage.datetime.fromtimestamp(limits[1]["resets"]).isoformat(), "2027-01-03T03:00:00")
        self.assertGreater(limits[0]["resets"], usage.time.time())
        self.assertIsNone(limits[2]["resets"])
        found = usage.codex_limits(dict(rateLimits=dict(primary=dict(usedPercent=4, windowDurationMins=10080, resetsAt=9), secondary=None)))
        self.assertEqual(found, [dict(kind="week", scope="", used=4.0, resets=9)])

    def test_balance(self):
        plan = dict(version=1, goal="Equal use", now="<b>Focus</b>", current=3,
                    steps=[dict(when=str(i), do="Action") for i in range(4)],
                    areas=[dict(area="Tools", team="codex", note="In progress", extra="ignored")])
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "balance.json"
            self.assertIsNone(usage.balance(path))
            path.write_text(json.dumps(plan))
            data = usage.balance(path)
            self.assertEqual(data["now"], "<b>Focus</b>")
            self.assertNotIn("current", data)
            self.assertNotIn("extra", data["areas"][0])
            for bad in [None, [], dict(plan, version=True), dict(plan, steps=[]), dict(plan, now=42),
                        dict(plan, areas=[None]), dict(plan, areas=[dict(plan["areas"][0], team="other")])]:
                path.write_text(json.dumps(bad))
                self.assertIsNone(usage.balance(path))
            for broken in [b"{", b"\xff", b" " * 65537 + json.dumps(plan).encode()]:
                path.write_bytes(broken)
                self.assertIsNone(usage.balance(path))

    def test_codex_sessions(self):
        out = io.BytesIO()
        Image.new("RGB", (8, 6)).save(out, "PNG")
        url = "data:image/png;base64," + base64.b64encode(out.getvalue()).decode()
        thread = "01a2bc57-3e29-7121-ba8a-bcfdeaf1b1c3"
        with tempfile.TemporaryDirectory() as folder:
            home = chat.Path(folder)
            day = home / "sessions/2026/12/28"
            day.mkdir(parents=True)
            (home / "session_index.jsonl").write_text(json.dumps(dict(id=thread, thread_name="Codex Tests")) + "\n")
            path = day / f"rollout-2026-12-28T12-00-00-{thread}.jsonl"
            say = lambda kind, **values: json.dumps(dict(timestamp="2026-12-28T11:00:00.000Z", type=kind, payload=values), separators=(",", ":")) + "\n"
            words = lambda text: say("event_msg", type="item_completed", item=dict(type="UserMessage", content=[dict(type="text", text=text)]))
            path.write_text(
                say("response_item", type="message", role="assistant", content=[dict(type="output_text", text="Fertig.\n\nDarf ich?")])
                + say("response_item", type="custom_tool_call_output", call_id="c", output=[dict(type="input_image", image_url=url)])
                + say("event_msg", type="task_complete", turn_id="t", last_agent_message="Fertig.\n\nDarf ich?")
                + words("[anyOS team] Message from somebody"))
            talk = chat.Chat(lambda: [], (), home)
            talk.update()
            page = talk.page()
            self.assertEqual([(a["name"], a["team"]) for a in page["agents"]], [("Codex Tests", "codex")])
            self.assertEqual(page["messages"][0]["text"], "Fertig.\n\nDarf ich?")
            self.assertEqual(talk.picture(page["messages"][1]["picture"]), (out.getvalue(), "image/png"))
            self.assertEqual(talk.questions()[0]["text"], "Darf ich?")  # post does not answer it
            with path.open("a") as file:
                file.write(words("Ja."))
            talk.update()
            self.assertEqual(talk.questions(), [])



class Reading(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        for name in ("one", "two"):
            (self.root / name).mkdir()
        secret = self.root / "wifi.conf"
        secret.write_text("# note=nothing\nssid=Home Net\npassword='pa55 word'\n")
        self.one, self.two = self.root / "one" / "a.jsonl", self.root / "two" / "b.jsonl"
        self.one.write_text(
            json.dumps(dict(type="custom-title", customTitle="anyOS One"), separators=(",", ":")) + "\n"
            + entry("user", "typed by the user", 1)
            + entry("assistant", [dict(type="text", text="The pa55 word of Home Net and ghp_" + "a" * 36)], 2)
            + entry("assistant", [dict(type="tool_use", id="t1", input=dict(command="secret command", description="Look"))], 4)
            + picture(5)
            + entry("assistant", [dict(type="text", text="No response requested.")], 6)
            + entry("assistant", [dict(type="text", text="by a helper")], 7).replace('"isSidechain":false', '"isSidechain":true'))
        self.two.write_text(entry("assistant", [dict(type="text", text="between")], 3))
        self.chat = chat.Chat(lambda: [self.root / "one", self.root / "two"], [secret])
        self.chat.update()

    def test_new_session_is_listed_before_it_speaks(self):
        (self.root / "two" / "c.jsonl").write_text(
            json.dumps(dict(type="custom-title", customTitle="anyOS New"), separators=(",", ":")) + "\n"
            + entry("user", "begin", 8) + entry("assistant", [dict(type="tool_use", id="t2", input={})], 9))
        self.chat.update()
        page = self.chat.page()
        self.assertIn("anyOS New", [a["name"] for a in page["agents"]])
        self.assertEqual(len(page["messages"]), 3)

    def test_silent_sessions_move_to_the_end(self):
        now = time.time()
        for session in self.chat.sessions.values():
            session.last = now - (9000 if session.name == "anyOS One" else 60)
        self.assertEqual([a["name"] for a in self.chat.page()["agents"]], ["two", "anyOS One"])

    def test_order_names_and_secrets(self):
        page = self.chat.page()
        said = [m.get("text") for m in page["messages"]]
        self.assertEqual(said, ["The ••• of ••• and •••", "between", None])
        self.assertEqual([a["name"] for a in page["agents"]], ["anyOS One", "two"])
        shot = page["messages"][2]
        self.assertEqual((shot["title"], shot["width"], shot["height"]), ("Look", 1200, 600))
        self.assertNotIn("command", json.dumps(page).replace("Look", ""))

    def test_goes_on_after_whole_lines(self):
        last = self.chat.page()["latest"]
        line = entry("assistant", [dict(type="text", text="later")], 9)
        with self.two.open("a") as file:
            file.write(line[:40])
            file.flush()
            self.chat.update()
            self.assertEqual(self.chat.page(after=last)["messages"], [])
            file.write(line[40:])
        self.chat.update()
        self.assertEqual([m["text"] for m in self.chat.page(after=last)["messages"]], ["later"])
        self.one.unlink()
        self.chat.update()
        self.assertEqual([a["name"] for a in self.chat.page()["agents"]], ["two"])

    def test_earlier_pages_and_one_agent(self):
        page = self.chat.page(limit=1)
        self.assertTrue(page["more"])
        page = self.chat.page(before=page["messages"][0]["n"], limit=5)
        self.assertEqual((len(page["messages"]), page["more"]), (2, False))
        two = next(a["id"] for a in page["agents"] if a["name"] == "two")
        self.assertEqual([m["text"] for m in self.chat.page(agent=two)["messages"]], ["between"])

    def test_server(self):
        with ThreadingHTTPServer(("127.0.0.1", 0), server.Handler) as http:
            http.authorities = {f"127.0.0.1:{http.server_port}"}
            threading.Thread(target=http.serve_forever, daemon=True).start()
            get = lambda path, **headers: urlopen(Request(f"http://127.0.0.1:{http.server_port}{path}", headers=headers))
            self.assertEqual(json.load(get("/api/chat")), dict(available=False, link=None))
            key = self.chat.page()["messages"][2]["picture"]
            with self.assertRaises(HTTPError):
                get(f"/chat/picture/{key}")
            http.chat = self.chat
            self.assertEqual(len(json.load(get("/api/chat?after=1&before=x"))["messages"]), 2)
            self.assertEqual(Image.open(get(f"/chat/picture/{key}")).size, (1200, 600))
            self.assertEqual(Image.open(get(f"/chat/picture/{key}/small")).size, (900, 450))
            for path in ("/chat/picture/" + "0" * 20, "/chat.py", "/chat/picture/../../x"):
                with self.assertRaises(HTTPError):
                    get(path)
            with self.assertRaises(HTTPError):
                get("/api/chat", **{"Sec-Fetch-Site": "cross-site"})
            http.shutdown()


if __name__ == "__main__":
    unittest.main()
