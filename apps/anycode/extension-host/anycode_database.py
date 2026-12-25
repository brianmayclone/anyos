"""Reads and changes SQLite files. Talks to anyOS Studio in lines of JSON.

In:  {"open": "/home/..."} first, {"interrupt": true}, and orders with a number:
     {"id": 1, "do": "tables"}
     {"id": 2, "do": "show", "table": "t", "from": 0, "order": "name", "down": false}
     {"id": 3, "do": "run", "sql": "..."}
     {"id": 4, "do": "set", "table": "t", "key": [1], "column": "name", "value": "text" or null}
     {"id": 5, "do": "add", "table": "t"}
     {"id": 6, "do": "delete", "table": "t", "keys": [[1], [2]]}
     {"id": 7, "do": "csv", "table": "t"} or with "sql"
Out: {"ready": "3.40.1", "writable": true} or {"failed": "..."}, {"id": 7, "part": "..."},
     {"id": 1, ...} with the answer or {"id": 1, "error": "...", "line": 0}

A cell is null, a text, {"bytes": 12} or {"part": "..."} for a text that is not shown whole.
"""
import csv
import io
import json
import os
import queue
import re
import sqlite3
import sys
import threading
import time
import urllib.parse

PAGE = 200
MOST = 1000
LONGEST = 2000
COUNTING = 0.3


def quoted(name):
    return '"' + name.replace('"', '""') + '"'


def cell(value):
    if value is None:
        return None
    if isinstance(value, bytes):
        return {"bytes": len(value)}
    text = value if isinstance(value, str) else repr(value)
    # What is not shown as it is must not be written back.
    if len(text) > LONGEST or "\ufffd" in text or "\0" in text:
        return {"part": text[:LONGEST].replace("\0", "\ufffd")}
    return text


def statements(sql):
    """Every statement with the line it begins in."""
    start = at = 0
    while (at := sql.find(";", at) + 1) > 0:
        if sqlite3.complete_statement(sql[start:at]):
            yield from one(sql, start, at)
            start = at
    yield from one(sql, start, len(sql))


def place(sql, error):
    """The line of a statement that the error speaks of. The first if unsure."""
    name = re.match(r'near "(.+)": syntax error$|no such (?:column|table|function): (.+)$', error, re.S)
    if not name:
        return 0
    found = [m.start() for m in re.finditer(rf"(?<!\w){re.escape(name[1] or name[2])}(?!\w)", sql)]
    return sql.count("\n", 0, found[0]) if len(found) == 1 else 0


def one(sql, start, end):
    """Nothing if there are only comments."""
    at = start
    while at < end:
        if sql[at].isspace() or sql[at] == ";":
            at += 1
        elif sql.startswith("--", at):
            at = sql.find("\n", at) + 1 or end
        elif sql.startswith("/*", at):
            at = sql.find("*/", at + 2) + 2
            if at == 1:
                return
        else:
            yield sql[at:end], sql.count("\n", 0, at)
            return


def writable(path):
    try:
        # Trying is more reliable than asking for the rights.
        with open(path, "r+b"):
            return True
    except OSError:
        return False


class Database:
    def __init__(self, path):
        self.writable = writable(path)
        place = "file:" + urllib.parse.quote(path) + ("?mode=rw" if self.writable else "?mode=ro")
        self.link = sqlite3.connect(place, uri=True, timeout=5, isolation_level=None, check_same_thread=False)
        self.link.text_factory = lambda data: data.decode(errors="replace")
        # Files from elsewhere must not call functions with side effects.
        self.link.execute("PRAGMA trusted_schema=OFF")
        self.link.execute("PRAGMA foreign_keys=ON")
        self.link.execute("SELECT count(*) FROM sqlite_master").fetchone()

    def about(self, table):
        """Columns, and what names a row: None if rows cannot be changed."""
        columns = [
            {"name": name, "type": kind, "key": key, "needed": bool(needed) and default is None, "made": hidden > 1}
            for _, name, kind, needed, default, key, hidden in self.link.execute(f"PRAGMA table_xinfo({quoted(table)})")
            if hidden != 1
        ]
        kind = self.link.execute("SELECT type, wr FROM pragma_table_list(?) WHERE schema='main'", (table,)).fetchone()
        if kind is None or kind[0] != "table" or not self.writable or table.startswith("sqlite_"):
            return columns, None
        if kind[1]:
            keys = sorted((c for c in columns if c["key"]), key=lambda c: c["key"])
            return columns, [quoted(c["name"]) for c in keys]
        names = {c["name"].lower() for c in columns}
        free = next((name for name in ("rowid", "_rowid_", "oid") if name not in names), None)
        return columns, [free] if free else None

    def tables(self, _):
        found = []
        rows = self.link.execute(
            "SELECT name, type FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite!_%' ESCAPE '!'"
            " ORDER BY type, name COLLATE NOCASE"
        ).fetchall()
        for name, kind in rows:
            try:
                columns, _ = self.about(name)
            except sqlite3.Error:
                columns = []  # a view of something that is gone
            found.append({
                "name": name,
                "view": kind == "view",
                "columns": [{"name": c["name"], "type": c["type"], "key": bool(c["key"])} for c in columns],
            })
        return {"tables": found, "open": self.link.in_transaction}

    def result(self, cursor, most, keys=0):
        """`keys` columns in front name the row and are not shown."""
        rows = cursor.fetchmany(most + 1)
        width = len(cursor.description) - keys
        shown = rows[:most]
        return {
            "columns": [d[0] for d in cursor.description[keys:]],
            "numbers": [
                any(r[keys + i] is not None for r in shown)
                and all(r[keys + i] is None or isinstance(r[keys + i], (int, float)) for r in shown)
                for i in range(width)
            ],
            "rows": [[cell(v) for v in r[keys:]] for r in shown],
            "more": len(rows) > most,
            **({"keys": [[self.key(v) for v in r[:keys]] for r in shown]} if keys else {}),
        }

    @staticmethod
    def key(value):
        return {"hex": value.hex()} if isinstance(value, bytes) else value

    @staticmethod
    def unkey(key):
        return [bytes.fromhex(v["hex"]) if isinstance(v, dict) else v for v in key]

    def count(self, table):
        """None if counting takes too long."""
        end = time.monotonic() + COUNTING
        self.link.set_progress_handler(lambda: time.monotonic() > end, 10000)
        try:
            return self.link.execute(f"SELECT count(*) FROM {quoted(table)}").fetchone()[0]
        except sqlite3.OperationalError:
            return None
        finally:
            self.link.set_progress_handler(None, 0)

    def show(self, order):
        table, start = order["table"], max(0, order.get("from", 0))
        columns, keys = self.about(table)
        sql = f"SELECT {', '.join([*(keys or []), '*'])} FROM {quoted(table)}"
        if order.get("order") in [c["name"] for c in columns]:
            sql += f" ORDER BY {quoted(order['order'])}{' DESC' if order.get('down') else ''}"
        cursor = self.link.execute(f"{sql} LIMIT {PAGE + 1} OFFSET {start}")
        answer = self.result(cursor, PAGE, len(keys or []))
        made = {c["name"] for c in columns if c["made"]}
        return {
            **answer,
            "from": start,
            "count": self.count(table),
            "change": keys is not None,
            "fixed": [name in made for name in answer["columns"]],
        }

    def run(self, order):
        begun = time.monotonic()
        answer, changed, count = {}, 0, 0
        for sql, line in statements(order["sql"]):
            try:
                cursor = self.link.execute(sql)
                if cursor.description:
                    answer = self.result(cursor, MOST)
                changed += max(0, cursor.rowcount)
                cursor.close()
            except (sqlite3.Error, sqlite3.Warning) as error:
                return {"error": str(error), "line": line + place(sql, str(error)), "done": count, "open": self.link.in_transaction}
            count += 1
        return {
            **answer,
            "changed": changed,
            "done": count,
            "ms": int((time.monotonic() - begun) * 1000),
            "open": self.link.in_transaction,
        }

    def where(self, table):
        columns, keys = self.about(table)
        if keys is None:
            raise ValueError("The rows of this table cannot be changed")
        return columns, " AND ".join(f"{key} IS ?" for key in keys), keys

    def exactly(self, count, sql, values):
        """Changes nothing at all if the rows are not what they were."""
        self.link.execute("SAVEPOINT studio")
        try:
            changed = sum(self.link.execute(sql, one).rowcount for one in values)
            if changed != count:
                raise ValueError("The row was changed or deleted by someone else")
        except BaseException:
            self.link.execute("ROLLBACK TO studio")
            self.link.execute("RELEASE studio")
            raise
        self.link.execute("RELEASE studio")

    def set(self, order):
        table, column, value = order["table"], order["column"], order["value"]
        columns, where, keys = self.where(table)
        key = self.unkey(order["key"])
        old = self.link.execute(f"SELECT {quoted(column)} FROM {quoted(table)} WHERE {where}", key).fetchone()
        if value is not None and old and isinstance(old[0], (int, float)):
            # Columns without a type would keep the text.
            for number in (int, float):
                try:
                    value = number(value)
                    break
                except ValueError:
                    pass
            if isinstance(value, int) and value.bit_length() > 63:
                value = order["value"]
        self.exactly(1, f"UPDATE {quoted(table)} SET {quoted(column)} = ? WHERE {where}", [[value, *key]])
        # The key itself may be what has changed.
        names = [quoted(c["name"]) for c in columns]
        whole = [c["name"] for c in columns if c["type"].upper() == "INTEGER" and c["key"]]
        if quoted(column) in keys:
            key[keys.index(quoted(column))] = value
        elif whole == [column] and sum(bool(c["key"]) for c in columns) == 1:
            key = [int(value)]
        cursor = self.link.execute(f"SELECT {', '.join(keys + names)} FROM {quoted(table)} WHERE {where}", key)
        return self.result(cursor, 1, len(keys))

    def add(self, order):
        table = order["table"]
        columns, where, keys = self.where(table)
        try:
            cursor = self.link.execute(f"INSERT INTO {quoted(table)} DEFAULT VALUES")
        except sqlite3.IntegrityError:
            # What must have a value begins empty.
            needed = [c for c in columns if c["needed"] and not c["made"]]
            if not needed:
                raise
            numbers = ("INT", "REAL", "FLOA", "DOUB", "NUM", "DEC", "BOOL")
            values = [0 if any(n in c["type"].upper() for n in numbers) else "" for c in needed]
            names = ", ".join(quoted(c["name"]) for c in needed)
            cursor = self.link.execute(f"INSERT INTO {quoted(table)} ({names}) VALUES ({', '.join('?' * len(values))})", values)
        if len(keys) != 1 or keys[0].startswith('"'):
            return {"rows": []}
        names = [quoted(c["name"]) for c in columns]
        return self.result(self.link.execute(f"SELECT {', '.join(keys + names)} FROM {quoted(table)} WHERE {where}", [cursor.lastrowid]), 1, 1)

    def delete(self, order):
        _, where, _ = self.where(order["table"])
        keys = [self.unkey(key) for key in order["keys"]]
        self.exactly(len(keys), f"DELETE FROM {quoted(order['table'])} WHERE {where}", keys)
        return {"changed": len(keys)}

    def csv(self, order, tell):
        if "table" in order:
            cursor = self.link.execute(f"SELECT * FROM {quoted(order['table'])}")
        else:
            # Only what reads: running it again must not change anything.
            self.link.execute("PRAGMA query_only=ON")
            try:
                cursor = None
                for sql, _ in statements(order["sql"]):
                    found = self.link.execute(sql)
                    cursor = found if found.description else cursor
            finally:
                self.link.execute("PRAGMA query_only=OFF")
            if cursor is None:
                raise ValueError("There is no result")
        count = 0
        text = io.StringIO()
        write = csv.writer(text).writerow
        write([d[0] for d in cursor.description])
        while rows := cursor.fetchmany(500):
            count += len(rows)
            for row in rows:
                write([v.hex() if isinstance(v, bytes) else v for v in row])
            tell({"part": text.getvalue()})
            text.seek(0)
            text.truncate()
        tell({"part": text.getvalue()})
        return {"count": count}


def main():
    out = os.fdopen(os.dup(1), "wb", buffering=0)

    def send(message):
        data = json.dumps(message).encode() + b"\n"
        while data:
            data = data[out.write(data):]

    path = json.loads(sys.stdin.readline())["open"]
    try:
        database = Database(path)
    except sqlite3.Error as error:
        return send({"failed": str(error)})
    send({"ready": sqlite3.sqlite_version, "writable": database.writable})
    orders = queue.Queue()

    def listen():
        for line in sys.stdin:
            order = json.loads(line)
            if order.get("interrupt"):
                database.link.interrupt()
            else:
                orders.put(order)
        orders.put(None)
        database.link.interrupt()

    threading.Thread(target=listen, daemon=True).start()
    while order := orders.get():
        number = order["id"]
        try:
            if order["do"] == "csv":
                answer = database.csv(order, lambda part: send({"id": number, **part}))
            elif order["do"] in ("tables", "show", "run", "set", "add", "delete"):
                answer = getattr(database, order["do"])(order)
            else:
                answer = {"error": "Unknown order"}
        except (sqlite3.Error, ValueError, OverflowError) as error:
            answer = {"error": str(error)}
        send({"id": number, **answer})
    database.link.close()


if __name__ == "__main__":
    main()
