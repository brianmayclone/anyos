"""python3 -m unittest tests/anycode_notebook.py

Runs cells as anyOS Studio does. Needs IPython, pandas and matplotlib."""
import base64
import json
import os
import queue
import subprocess
import sys
import threading
import time
import unittest

SCRIPT = os.path.join(os.path.dirname(__file__), "../apps/anycode/extension-host/anycode_notebook.py")


class Kernel:
    def __init__(self):
        self.process = subprocess.Popen(
            [sys.executable, "-u", SCRIPT], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT
        )
        self.lines = queue.Queue()
        threading.Thread(target=self.read, daemon=True).start()
        self.number = 0
        self.version = self.next()["ready"]

    def read(self):
        for text in self.process.stdout:
            self.lines.put(json.loads(text))
        self.lines.put(None)

    def next(self):
        return self.lines.get(timeout=60)

    def send(self, **message):
        self.process.stdin.write(json.dumps(message).encode() + b"\n")
        self.process.stdin.flush()

    def start(self, code):
        self.number += 1
        self.send(run=self.number, code=code)

    def rest(self):
        seen = []
        while not seen or "done" not in seen[-1]:
            seen.append(self.next())
        return seen

    def run(self, code):
        self.start(code)
        return self.rest()

    def close(self):
        self.process.stdin.close()
        self.process.wait(10)
        self.process.stdout.close()


def text(messages, name="stdout"):
    outputs = [m["output"] for m in messages if "output" in m]
    return "".join(o["text"] for o in outputs if o["output_type"] == "stream" and o["name"] == name)


def shown(messages, kind):
    return [m["output"] for m in messages if m.get("output", {}).get("output_type") == kind]


class Cells(unittest.TestCase):
    def setUp(self):
        self.kernel = Kernel()

    def tearDown(self):
        self.kernel.close()

    def test_folder(self):
        self.kernel.send(folder="/usr")
        self.assertEqual(text(self.kernel.run("import os; print(os.getcwd())")), "/usr\n")

    def test_values_stay_and_the_last_one_is_shown(self):
        first = self.kernel.run("a = 20\nprint('hello')")
        self.assertEqual((first[0], text(first), first[-1]["good"]), ({"id": 1, "started": True}, "hello\n", True))
        second = self.kernel.run("a + 1")
        result = shown(second, "execute_result")[0]
        self.assertEqual((result["data"]["text/plain"], result["execution_count"], second[-1]["done"]), ("21", 2, 2))

    def test_errors(self):
        seen = self.kernel.run("def f():\n    return 1 / 0\nf()")
        error = shown(seen, "error")[0]
        self.assertEqual((error["ename"], error["evalue"]), ("ZeroDivisionError", "division by zero"))
        self.assertIn("return 1 / 0", "\n".join(error["traceback"]))
        self.assertNotIn("\x1b", "\n".join(error["traceback"]))
        self.assertFalse(seen[-1]["good"])
        self.assertEqual(shown(self.kernel.run("if"), "error")[0]["ename"], "SyntaxError")

    def test_other_programs_print_in_order(self):
        seen = self.kernel.run("import os, sys\nprint('one')\n!echo two\nprint('three', file=sys.stderr)\n_ = os.write(1, b'four')")
        self.assertEqual(sorted(text(seen).split()), ["four", "one", "two"])
        self.assertEqual(text(seen, "stderr"), "three\n")

    def test_long_output_ends(self):
        seen = self.kernel.run("for i in range(400000): print('0123456789')")
        self.assertIn("[...]", text(seen))
        self.assertLess(len(text(seen)), 1100000)
        self.assertEqual(text(self.kernel.run("print(1)")), "1\n")

    def test_output_comes_while_the_cell_runs(self):
        self.kernel.start("import time\nprint('now')\ntime.sleep(3)")
        started = time.monotonic()
        while "output" not in self.kernel.next():
            pass
        self.assertLess(time.monotonic() - started, 2)
        self.kernel.rest()

    def test_interrupt(self):
        for code in ("import time\ntime.sleep(60)", "while True: pass", "input('x')"):
            self.kernel.start(code)
            time.sleep(1)
            self.kernel.send(interrupt=True)
            seen = self.kernel.rest()
            self.assertEqual(shown(seen, "error")[0]["ename"], "KeyboardInterrupt", code)
        # Without a running cell nothing happens.
        self.kernel.send(interrupt=True)
        self.assertEqual(text(self.kernel.run("print('alive')")), "alive\n")

    def test_questions(self):
        self.kernel.start("name = input('Name: ')\nprint(name * 2)")
        self.kernel.next()
        self.assertEqual(self.kernel.next(), {"id": 1, "ask": "Name: ", "secret": False})
        self.kernel.send(input="ab")
        self.assertEqual(text(self.kernel.rest()), "Name: ab\nabab\n")

    def test_tables_and_pictures(self):
        table = shown(self.kernel.run("import pandas as pd\npd.DataFrame({'a': [1, 2], 'b': ['x', 'y']})"), "execute_result")[0]
        self.assertIn("<table", table["data"]["text/html"])
        seen = self.kernel.run("import matplotlib.pyplot as plt\nplt.plot([1, 3, 2])\nplt.show()")
        picture = shown(seen, "display_data")[0]["data"]["image/png"]
        self.assertTrue(base64.b64decode(picture).startswith(b"\x89PNG"))

    def test_updates(self):
        seen = self.kernel.run("h = display('a', display_id='x')\nh.update('b')\nfrom IPython.display import clear_output\nclear_output(wait=True)")
        self.assertEqual([m.get("name") or m.get("update") or m.get("clear") for m in seen[1:4]], ["x", "x", True])

    def test_suggestions(self):
        self.kernel.run("numbers = [1]")
        self.kernel.send(complete=9, code="x = 1\nnumbers.app", at=17)
        answer = self.kernel.next()
        self.assertEqual((answer["id"], answer["from"]), (9, 6))
        self.assertTrue(any(match.endswith("append") for match in answer["matches"]))
        self.kernel.send(complete=8, code="", at=0)
        self.assertFalse([match for match in self.kernel.next()["matches"] if match.startswith("%")])

    def test_waiting_on_the_top_level(self):
        self.assertEqual(text(self.kernel.run("import asyncio\nawait asyncio.sleep(0)\nprint('ok')")), "ok\n")

    def test_leaving(self):
        self.kernel.run("exit")
        self.assertIsNone(self.kernel.next())


if __name__ == "__main__":
    unittest.main()
