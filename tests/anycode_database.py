"""python3 -m unittest tests/anycode_database.py

Talks to the script of anyOS Studio for databases as the window does.
"""
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import unittest

SCRIPT = os.path.join(os.path.dirname(__file__), "../apps/anycode/extension-host/anycode_database.py")

BEGIN = """
CREATE TABLE person (id INTEGER PRIMARY KEY, name TEXT NOT NULL, age INT, photo BLOB, double AS (age * 2));
INSERT INTO person VALUES (1, 'Ada', 36, x'0102'), (2, 'Grace', NULL, NULL), (7, 'Ünal; "x"', 5, NULL);
CREATE TABLE pair (a TEXT, b INT, note, PRIMARY KEY (a, b)) WITHOUT ROWID;
INSERT INTO pair VALUES ('x', 1, 5), ('x', 2, 'text');
CREATE TABLE "odd ""name" (rowid TEXT, "a b" TEXT);
INSERT INTO "odd ""name" VALUES ('r', 'v');
CREATE VIEW adults AS SELECT name FROM person WHERE age > 17;
CREATE VIEW broken AS SELECT * FROM nowhere;
CREATE TABLE many (n INTEGER);
WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM c WHERE i < 1500) INSERT INTO many SELECT i FROM c;
"""


class Talk(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.file = os.path.join(self.folder.name, "my %data#.db")
        with sqlite3.connect(self.file) as link:
            link.executescript(BEGIN)
        link.close()
        self.number = 0
        self.tool = self.start(self.file)
        self.assertTrue(self.read()["writable"])

    def tearDown(self):
        self.tool.stdin.close()
        self.assertEqual(self.tool.wait(10), 0)
        self.tool.stdout.close()
        self.folder.cleanup()

    def start(self, file):
        tool = subprocess.Popen([sys.executable, "-u", SCRIPT], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.tool = tool
        self.write({"open": file})
        return tool

    def write(self, message):
        self.tool.stdin.write(json.dumps(message) + "\n")
        self.tool.stdin.flush()

    def read(self):
        return json.loads(self.tool.stdout.readline())

    def ask(self, do, **more):
        self.number += 1
        self.write({"id": self.number, "do": do, **more})
        answer = self.read()
        self.assertEqual(answer.pop("id"), self.number)
        return answer

    def test_tables(self):
        tables = {t["name"]: t for t in self.ask("tables")["tables"]}
        self.assertEqual(list(tables), ["many", 'odd "name', "pair", "person", "adults", "broken"])
        self.assertEqual([c["name"] for c in tables["person"]["columns"]], ["id", "name", "age", "photo", "double"])
        self.assertEqual([c["key"] for c in tables["pair"]["columns"]], [True, True, False])
        self.assertTrue(tables["adults"]["view"] and tables["broken"]["columns"] == [])

    def test_show(self):
        page = self.ask("show", table="person", order="name", down=True)
        self.assertEqual(page["rows"][0][:3], ["7", 'Ünal; "x"', "5"])
        self.assertEqual(page["rows"][2][3], {"bytes": 2})
        self.assertEqual((page["keys"], page["count"], page["more"]), ([[7], [2], [1]], 3, False))
        self.assertEqual(page["numbers"], [True, False, True, False, True])
        self.assertEqual(page["fixed"], [False, False, False, False, True])
        page = self.ask("show", table="many", **{"from": 1400})
        self.assertEqual((page["rows"][0], len(page["rows"]), page["more"], page["count"]), (["1401"], 100, False, 1500))
        self.assertTrue(self.ask("show", table="many")["more"])
        self.assertFalse(self.ask("show", table="adults")["change"])
        self.assertIn("nowhere", self.ask("show", table="broken")["error"])

    def test_change(self):
        row = self.ask("set", table="person", key=[2], column="age", value="85")
        self.assertEqual(row["rows"], [["2", "Grace", "85", None, "170"]])
        self.assertEqual(self.ask("set", table="person", key=[2], column="id", value="9")["keys"], [[9]])
        self.assertIsNone(self.ask("set", table="person", key=[9], column="age", value=None)["rows"][0][2])
        self.assertIn("NOT NULL", self.ask("set", table="person", key=[9], column="name", value=None)["error"])
        self.assertIn("someone else", self.ask("set", table="person", key=[2], column="age", value="1")["error"])
        # The number in a column without a type stays one.
        self.ask("set", table="pair", key=["x", 1], column="note", value="6")
        self.assertEqual(self.ask("run", sql="SELECT typeof(note) FROM pair")["rows"], [["integer"], ["text"]])
        self.assertEqual(self.ask("set", table="pair", key=["x", 1], column="a", value="y")["keys"], [["y", 1]])
        self.assertEqual(self.ask("set", table='odd "name', key=[1], column="a b", value="w")["rows"], [["r", "w"]])
        self.assertIn("cannot be changed", self.ask("set", table="adults", key=[1], column="name", value="x")["error"])

    def test_add_and_delete(self):
        self.assertEqual(self.ask("add", table="person")["rows"], [["8", "", None, None, None]])
        self.assertIn("someone else", self.ask("delete", table="person", keys=[[8], [99]])["error"])
        self.assertEqual(self.ask("show", table="person")["count"], 4)
        self.assertEqual(self.ask("delete", table="person", keys=[[8], [1]])["changed"], 2)
        # Another program sees it at once.
        with sqlite3.connect(self.file) as link:
            self.assertEqual(link.execute("SELECT count(*) FROM person").fetchone()[0], 2)
        link.close()

    def test_run(self):
        answer = self.ask("run", sql="-- first; comment\nINSERT INTO many VALUES (0);\nSELECT 'a;b' AS t, 1.5, x'00';\n/* end; */")
        self.assertEqual((answer["rows"], answer["changed"], answer["done"]), ([["a;b", "1.5", {"bytes": 1}]], 1, 2))
        answer = self.ask("run", sql="SELECT 1;\n\nSELEC 2;")
        self.assertEqual((answer["line"], answer["done"]), (2, 1))
        for sql, line in (("SELECT *\nFROM person\nWHERE nme = 3", 2), ("SELECT 1\nFROM nowhere", 1), ("SELECT nme,\nnme FROM person", 0), ("SELECT 1\nFROM person WHERE )", 1)):
            self.assertEqual(self.ask("run", sql=sql)["line"], line, sql)
        self.assertIn("SELEC", answer["error"])
        answer = self.ask("run", sql="SELECT n FROM many")
        self.assertTrue(answer["more"] and len(answer["rows"]) == 1000)
        self.assertTrue(self.ask("run", sql="BEGIN; DELETE FROM many")["open"])
        self.assertFalse(self.ask("run", sql="ROLLBACK")["open"])
        trigger = "CREATE TRIGGER t AFTER INSERT ON many BEGIN DELETE FROM pair; SELECT 1; END; INSERT INTO many VALUES (1);"
        self.assertEqual(self.ask("run", sql=trigger)["done"], 2)
        self.assertEqual(self.ask("run", sql=" -- nothing")["done"], 0)
        self.assertEqual(self.ask("run", sql="SELECT 'a' || char(0), printf('%3000d', 1)")["rows"][0][0], {"part": "a\ufffd"})

    def test_interrupt(self):
        self.write({"id": 1, "do": "run", "sql": "WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM c) SELECT count(*) FROM c"})
        with self.assertRaises(subprocess.TimeoutExpired):
            self.tool.wait(0.5)
        self.write({"interrupt": True})
        self.assertIn("interrupted", self.read()["error"])
        self.number = 1
        self.assertEqual(self.ask("run", sql="SELECT 1")["rows"], [["1"]])

    def test_csv(self):
        self.write({"id": 1, "do": "csv", "table": "many"})
        text = ""
        while "part" in (answer := self.read()):
            text += answer["part"]
        self.assertEqual((answer["count"], len(text.splitlines()), text[:6]), (1500, 1501, "n\r\n1\r\n"))
        self.write({"id": 2, "do": "csv", "sql": "DELETE FROM many; SELECT 1"})
        self.assertIn("readonly", self.read()["error"])

    def test_only_read(self):
        first = self.tool
        os.chmod(self.file, 0o444)
        tool = self.start(self.file)
        if self.read()["writable"]:
            self.skipTest("root may write everywhere")
        self.assertFalse(self.ask("show", table="person")["change"])
        self.assertIn("readonly", self.ask("run", sql="DELETE FROM person")["error"])
        tool.stdin.close()
        tool.wait(10)
        tool.stdout.close()
        self.tool = first

    def test_no_database(self):
        first = self.tool
        text = os.path.join(self.folder.name, "text.db")
        with open(text, "w") as file:
            file.write("This is only a text, but it is long enough to be looked at. " * 30)
        for file in (text, os.path.join(self.folder.name, "missing.db")):
            tool = self.start(file)
            self.assertTrue(self.read()["failed"])
            tool.stdin.close()
            tool.wait(10)
            tool.stdout.close()
        self.assertFalse(os.path.exists(os.path.join(self.folder.name, "missing.db")))
        self.tool = first


if __name__ == "__main__":
    unittest.main()
