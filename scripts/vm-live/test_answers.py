"""Questions, the PIN and typing into a terminal, without a real session."""
import json
from pathlib import Path
import tempfile
import threading
import unittest
from http.server import ThreadingHTTPServer
from unittest import mock
from urllib.error import HTTPError
from urllib.request import Request, urlopen

import answers
import chat
import lab
import server
from test_chat import entry

ASK = "Alles geprüft?\n\nFertig.\n\nDarf ich Version **0.1.4** veröffentlichen?"
LINE = "─" * 40


def said(text, second, reason="end_turn"):
    return entry("assistant", [dict(type="text", text=text)], second).replace(
        '"role":"assistant"', f'"role":"assistant","stop_reason":"{reason}"')


def user(text, second, **more):
    return entry("user", text, second, **more)


class Questions(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.file = Path(folder.name) / "s1.jsonl"
        self.file.write_text("")
        self.chat = chat.Chat(lambda: [Path(folder.name)])

    def add(self, *lines):
        with self.file.open("a") as file:
            file.writelines(lines)
        self.chat.update()
        return [q["text"] for q in self.chat.questions()]

    def test_open_until_the_user_answers(self):
        self.assertEqual(self.add(said("Soll ich?", 1, "tool_use")), [])
        self.assertEqual(self.add(said(ASK, 2)), ["Darf ich Version **0.1.4** veröffentlichen?"])
        note = dict(origin=dict(kind="task-notification"), promptSource="system")
        self.assertEqual(len(self.add(user("<task-notification>", 3, **note), said("Läuft weiter.", 4))), 1)
        self.assertEqual(len(self.add(user("A message", 5, origin=dict(kind="peer"), promptSource="system", isMeta=True))), 1)
        tool = [dict(type="tool_result", tool_use_id="t", content="x")]
        self.assertEqual(len(self.add(entry("user", tool, 6))), 1)
        self.assertEqual(self.add(user("Ja", 7)), [])

    def test_only_at_the_end(self):
        self.assertIsNone(chat.question_in("Warum? Darum."))
        self.assertIsNone(chat.question_in("Darf ich?\n\nIch warte."))
        self.assertEqual(chat.question_in("Gut.\n\n**Darf ich das?**"), "**Darf ich das?**")


class Pin(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.file = Path(folder.name) / "answers.json"
        self.lock = answers.Lock(self.file)

    def test_sign_in(self):
        for bad in ("123", "abcdef", None, 123456):
            with self.assertRaises(answers.Refused):
                self.lock.sign_in(bad, "me")
        self.assertFalse(self.lock.chosen())
        token = self.lock.sign_in("246810", "me")
        self.assertTrue(answers.Lock(self.file).signed_in(token, "me"))
        self.assertFalse(self.lock.signed_in(token, "other"))
        self.assertFalse(self.lock.signed_in(None, "me"))
        self.assertEqual(self.file.stat().st_mode & 0o777, 0o600)
        self.assertNotIn("246810", self.file.read_text())
        self.assertNotIn(token, self.file.read_text())
        with self.assertRaises(answers.Refused):
            self.lock.sign_in("246810", "other")

    def test_set_beforehand(self):
        self.lock.set("1357")
        with self.assertRaises(answers.Refused):
            self.lock.sign_in("1358", "me")
        self.assertTrue(self.lock.signed_in(self.lock.sign_in("1357", "me"), "me"))
        with self.assertRaises(answers.Refused):
            self.lock.sign_in("1357", "other")

    def test_wrong_pins_lock_it(self):
        self.lock.sign_in("246810", "me")
        for _ in range(answers.TRIES):
            with self.assertRaisesRegex(answers.Refused, "not the PIN"):
                self.lock.sign_in("000000", "me")
        with self.assertRaisesRegex(answers.Refused, "Too many"):
            self.lock.sign_in("246810", "me")


class Typing(unittest.TestCase):
    def deliver(self, lines, x=2, y=2, program="claude", text="Ja."):
        sent = []

        def run(*args):
            if args[0] == "display-message":
                return f"{x} {y} {program}\n"
            if args[0] == "capture-pane":
                return "\n".join(lines)
            sent.append(args[-1])
        answers.deliver("claude-x", text, run, lambda _: None)
        return sent

    def test_types_into_an_empty_line(self):
        text = "Antwort: " + "ä" * 60
        for prompt in ("❯\u00a0", "❯\u00a0Ja, veröffentliche"):
            sent = self.deliver(["old", LINE, prompt, LINE], text=text)
            self.assertEqual((sent[-1], "".join(sent[:-1])), ("Enter", text))

    def test_refuses_everything_else(self):
        ready = ["old", LINE, "❯\u00a0text", LINE]
        for change in (dict(x=7), dict(program="bash"), dict(lines=["Allow this?", "Really", "❯ 1. Yes", "  2. No"])):
            with self.assertRaises(answers.Refused):
                self.deliver(**{"lines": ready, **change})

    def test_reply(self):
        self.assertEqual(answers.reply("yes", "", "Darf ich **das**?"), "Antwort auf deine Rückfrage „Darf ich das?“: Ja.")
        self.assertTrue(answers.reply("text", "a\nb\x1b[A\x03c", "?").endswith(": a b [A c"))
        for kind, text in (("text", " "), ("text", "x" * 1001), ("maybe", "")):
            with self.assertRaises(answers.Refused):
                answers.reply(kind, text, "?")


class Managers(unittest.TestCase):
    """The leading manager gets a note, the second one if that does not work."""
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root, self.typed = Path(folder.name), []
        self.team, _ = answers.the_team()
        self.post = self.team.Team(self.root / "state", self.root / "list")
        (self.root / "list").write_text("x\ty\tz\tanyOS Master\t1\n")
        self.post.change(self.team.SECOND, dict(thread="m", folder="/"))
        change = mock.patch.object(answers, "the_team", lambda: (self.team, self.post))
        change.start()
        self.addCleanup(change.stop)

    def type_in(self, terminal, text):
        self.typed.append((terminal, text))

    def busy(self, terminal, text):
        raise answers.Refused("The session shows a dialog.")

    def test_the_leading_one(self):
        self.assertEqual(answers.to_manager("claude-x", "/clear\nbitte", self.type_in), self.team.LEAD)
        self.assertEqual(self.typed, [("claude-x", "Nachricht von der Agentenseite: /clear bitte ")])
        self.assertEqual(self.post.take(self.team.SECOND), [])

    def test_the_second_one(self):
        self.assertEqual(answers.to_manager("claude-x", "Hallo", self.busy), self.team.SECOND)
        message, = self.post.take(self.team.SECOND)
        self.assertTrue(message["owner"] and message["text"].endswith("Hallo"))
        self.team.write(self.post.state / "lead.json", dict(name=self.team.SECOND))
        self.assertEqual(answers.manager(), (self.team.SECOND, True))
        self.assertEqual(answers.to_manager("claude-x", "Hallo", self.type_in), self.team.SECOND)
        self.assertEqual(self.typed, [])

    def test_nobody(self):
        self.post.change(self.team.SECOND, None)
        with self.assertRaisesRegex(answers.Refused, "dialog"):
            answers.to_manager("claude-x", "Hallo", self.busy)
        for text in (" \n", "x" * 3001):
            with self.assertRaises(answers.Refused):
                answers.to_manager("claude-x", text, self.type_in)


class Requests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        (root / "s1.jsonl").write_text(said(ASK, 1))
        (root / "sessions.tsv").write_text("# list\nclaude-x\tfolder\ts1\tName\t1\n")
        http = ThreadingHTTPServer(("127.0.0.1", 0), server.Handler)
        http.authorities, http.proxy = {"pc.test:8446"}, "pc.test:8446"
        http.chat = chat.Chat(lambda: [root])
        http.chat.update()
        http.lock, http.terminals = answers.Lock(root / "answers.json"), root / "sessions.tsv"
        http.answering = threading.Lock()
        threading.Thread(target=http.serve_forever, daemon=True).start()
        self.addCleanup(http.server_close)
        self.addCleanup(http.shutdown)
        self.http = http
        self.id = http.chat.questions()[0]["id"]

    def post(self, path, body, cookie=None, **change):
        head = {"Host": "pc.test:8446", "Origin": "https://pc.test:8446", "Content-Type": "application/json",
                "Tailscale-User-Login": "me", **change}
        if cookie:
            head["Cookie"] = cookie
        request = Request(f"http://127.0.0.1:{self.http.server_port}/api/{path}", json.dumps(body).encode(),
                          {k: v for k, v in head.items() if v is not None})
        try:
            with urlopen(request) as answer:
                return answer.status, answer.headers.get("Set-Cookie", "").partition(";")[0]
        except HTTPError as error:
            with error:
                return error.code, ""

    def test_answer_needs_the_pin(self):
        body = dict(question=self.id, answer="yes")
        with mock.patch.object(answers, "deliver") as deliver:
            self.assertEqual(self.post("answer", body)[0], 409)
            self.assertEqual(self.post("answer", body, "__Host-answers=guess")[0], 409)
            deliver.assert_not_called()
            status, cookie = self.post("sign-in", dict(pin="246810"))
            self.assertEqual(status, 200)
            self.assertEqual(self.post("answer", body, cookie)[0], 200)
            deliver.assert_called_once_with(
                "claude-x", "Antwort auf deine Rückfrage „Darf ich Version 0.1.4 veröffentlichen?“: Ja.")
            self.assertEqual(self.post("answer", body, cookie)[0], 409)  # only once
            self.assertEqual(deliver.call_count, 1)

    def test_a_guest_only_looks(self):
        self.http.releases, self.http.release_terminal, self.http.tasks = None, "claude-x", None
        def get(path, who):
            head = {"Host": "pc.test:8446", "Tailscale-User-Login": who}
            with urlopen(Request(f"http://127.0.0.1:{self.http.server_port}/{path}", headers=head)) as answer:
                return answer.read()
        cookie = self.post("sign-in", dict(pin="246810"))[1]
        guest = {"Tailscale-User-Login": "friend"}
        with mock.patch.object(answers, "deliver") as deliver, mock.patch.object(answers, "to_manager") as send:
            for path, body in (("sign-in", dict(pin="246810")), ("answer", dict(question=self.id, answer="yes")),
                               ("note", dict(text="Hallo")), ("task", dict(kind="wake")), ("lab/close", dict(guide="x"))):
                self.assertEqual(self.post(path, body, cookie, **guest)[0], 403, path)
            deliver.assert_not_called()
            send.assert_not_called()
        self.assertIn(b"<body data-guest", get("", "friend"))
        self.assertNotIn(b"data-guest", get("", "me"))
        self.assertFalse(json.loads(get("api/managers", "friend"))["available"])
        self.assertFalse(json.loads(get("api/tasks", "friend"))["available"])
        self.assertTrue(self.http.lock.signed_in(cookie.partition("=")[2], "me"))

    def test_a_note_needs_the_pin(self):
        with mock.patch.object(answers, "to_manager", return_value="anyOS Master") as send:
            self.http.releases, self.http.release_terminal = None, "claude-x"
            self.assertEqual(self.post("note", dict(text="Hallo"))[0], 409)
            cookie = self.post("sign-in", dict(pin="246810"))[1]
            self.assertEqual(self.post("note", dict(text="Hallo"), cookie)[0], 200)
            self.assertEqual(self.post("note", dict(text="Hallo"), cookie, Origin="https://elsewhere")[0], 403)
        send.assert_called_once_with("claude-x", "Hallo")

    def test_two_profiles_with_the_same_terminal_id(self):
        path = self.http.terminals.parent / "other" / "s1.jsonl"
        path.parent.mkdir()
        path.write_text(said(ASK, 1))
        self.http.chat.sessions[path] = chat.Session(path, "Second", "claude2")
        cookie = self.post("sign-in", dict(pin="246810"))[1]
        with mock.patch.object(answers, "deliver") as deliver:
            self.assertEqual(self.post("answer", dict(question=self.id, answer="no"), cookie)[0], 409)
            deliver.assert_not_called()

    def test_a_failure_keeps_the_question(self):
        cookie = self.post("sign-in", dict(pin="246810"))[1]
        with mock.patch.object(answers, "deliver", side_effect=answers.Refused("busy")):
            self.assertEqual(self.post("answer", dict(question=self.id, answer="no"), cookie)[0], 409)
        self.assertEqual(len(self.http.chat.questions()), 1)

    def test_access_data_of_the_lab(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        (root / "access.py").write_text(
            "import json,sys\n"
            "d=json.load(sys.stdin)\n"
            f"open({str(root / 'seen')!r},'w').write(json.dumps([sys.argv[1:],d]))\n"
            "good=d['password']=='right'\n"
            "print(json.dumps(dict(good=good,text='Klappt.' if good else 'Falsch: '+d['password'])))\n")
        self.http.lab = lab.Lab(root)
        body = dict(user="#ws+me", password="right", month="25")
        self.assertEqual(self.post("lab/access", body)[0], 409)
        self.assertFalse((root / "seen").exists())  # nothing without the PIN
        cookie = self.post("sign-in", dict(pin="246810"))[1]
        self.assertEqual(self.post("lab/access", body, cookie)[0], 200)
        self.assertEqual(json.loads((root / "seen").read_text()), [["--stdin"], body])
        self.assertEqual(self.post("lab/access", dict(body, password="wrong"), cookie)[0], 409)
        with self.assertRaises(lab.Refused) as why:
            self.http.lab.access(dict(body, password="secret"))
        self.assertNotIn("secret", str(why.exception))  # never repeated
        (root / "access.py").write_text("raise SystemExit(1)")
        with self.assertRaises(lab.Refused):
            self.http.lab.access(body)

    def test_a_closed_guide_stays_closed(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        guide = Path(folder.name) / "guide.md"
        guide.write_text("Bitte überweisen.")
        with mock.patch.dict("os.environ", ANYOS_LAB_STATE=folder.name):
            self.http.lab = lab.Lab(folder.name)
            self.assertEqual(self.post("lab/close", dict(guide="Etwas anderes"))[0], 409)
            self.assertEqual(self.post("lab/close", {})[0], 409)
            self.assertEqual(self.http.lab.guide(), "Bitte überweisen.")
            self.assertEqual(self.post("lab/close", dict(guide="Bitte überweisen."))[0], 200)
            self.assertEqual(lab.Lab(folder.name).guide(), "")  # also after a restart
            guide.write_text("Bitte bestellen.")
            self.assertEqual(self.http.lab.guide(), "Bitte bestellen.")

    def test_other_origins(self):
        for change in ({"Origin": "https://evil.test"}, {"Origin": None}, {"Host": "127.0.0.1"},
                       {"Content-Type": "text/plain"}, {"Tailscale-User-Login": None}):
            self.assertEqual(self.post("sign-in", dict(pin="246810"), **change)[0], 403, change)
        self.assertFalse(self.http.lock.chosen())


if __name__ == "__main__":
    unittest.main()
