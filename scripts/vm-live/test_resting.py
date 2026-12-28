import json
from pathlib import Path
import tempfile
import threading
import time
import unittest
from http.server import ThreadingHTTPServer
from types import SimpleNamespace
from urllib.error import HTTPError
from urllib.request import urlopen

import chat
import resting
import server


class Sessions(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.addCleanup(setattr, server, "ROOT", server.ROOT)
        server.ROOT = self.root
        self.talk = chat.Chat(lambda: [])
        for folder, name, last in (("-x-anyos-aoe", "anyOS Games", 50), ("-x-anyos-aoe", "old", 40),
                                   ("-x-anyos-office", "anyOS Office", 60), ("-x-anyos", "anyOS Master", 70),
                                   ("-x-anyos-avm", "anyOS AVM", -90000), ("-x-anyos-remote-1", "Ticket 1", 80)):
            self.talk.sessions[Path(f"/t/{folder}/{name}.jsonl")] = SimpleNamespace(
                id=name, name=name, team="claude", place=folder, last=time.time() - 100 + last)
        self.rest = resting.Resting(self.talk)

    def desktop(self, group):
        key = "ab" * 10
        (self.root / f"{key}.json").write_text(json.dumps(dict(name="Test", group=group, started=time.time())))
        (self.root / f"{key}.png").write_bytes(b"desktop")
        return key

    def names(self):
        items = server.cards()
        self.rest.keep(items, self.root)
        return {card["name"]: card for card in self.rest.cards(items)}

    def test_last_picture_stays(self):
        for group in ("Games", "AoE"):
            key = self.desktop(group)
            self.assertEqual(list(self.names()), ["Master", "Office"])
            for file in self.root.glob(key + "*"):
                file.unlink()
            card = self.names()["Games"]
            self.assertFalse(card["running"])
            self.assertLess(card["age"], 5)
            self.assertEqual(self.rest.picture(card["id"]), (b"desktop", "image/png"))
            self.assertIsNone(self.names()["Office"]["frame"])
            self.rest.kept.clear()
        self.desktop("Drivers")
        self.assertNotIn("Master", self.names())

    def test_newer_picture_wins(self):
        key = self.desktop("Office")
        self.names()
        for file in self.root.glob(key + "*"):
            file.unlink()
        self.talk.messages = [dict(agent="anyOS Office", time=1, picture="old"),
                              dict(agent="anyOS Office", time=time.time() + 9, picture="new")]
        self.talk.picture = lambda name, small: (name.encode(), "image/jpeg")
        self.assertEqual(self.rest.picture(self.names()["Office"]["id"]), (b"new", "image/jpeg"))

    def test_only_with_the_chat(self):
        with ThreadingHTTPServer(("127.0.0.1", 0), server.Handler) as http:
            http.authorities = {f"127.0.0.1:{http.server_port}"}
            threading.Thread(target=http.serve_forever, daemon=True).start()
            get = lambda path: urlopen(f"http://127.0.0.1:{http.server_port}{path}", timeout=5)
            self.assertEqual(json.load(get("/api/vms")), {"vms": []})
            with self.assertRaises(HTTPError):
                get("/resting/" + "0" * 20)
            http.resting = self.rest
            now = time.time()
            self.talk.messages = [dict(agent="anyOS Games", time=now - 70, picture="old"),
                                  dict(agent="anyOS Office", time=now - 50, picture="new")]
            self.desktop("Surf")
            self.assertEqual([vm["name"] for vm in json.load(get("/api/vms"))["vms"]], ["Test", "Office"])
            http.shutdown()


if __name__ == "__main__":
    unittest.main()
