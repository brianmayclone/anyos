#!/usr/bin/env python3
"""DB Browser for SQLite opens a database, runs a statement, saves, and prints the
table to a test printer on this machine; the guest has no other network. Takes
the options of mxe_app.py; --app is the program, which is not part of the
repository. Needs `nc`, `pdfinfo` and `pdftoppm`."""
from http.server import HTTPServer
import os
from pathlib import Path
import re
import sqlite3
import subprocess
import sys
import tempfile
import threading

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "printing"))
from ipp_sink import Sink

NAME = "DB Browser for SQLite"
START = f'mxe run "/Applications/{NAME}.app/Contents/MacOS/{NAME}" $HOME/people.db'
STEPS = f"""
wait 18
click 391 102
wait 1
click 200 190
text "delete from people where id > 20"
key ctrl-ret
wait 2
key ctrl-s
wait 2
key ctrl-q
wait 3
shot ask
click 447 364
wait 4
shot gone
click 500 400
type {START!r}
wait 12
click 190 91
wait 2
shot kept
click 349 121
wait 4
shot preview
click 806 108
wait 3
shot dialog
key ret
wait 5
shot after
"""


def database(path):
    with sqlite3.connect(path) as db:
        db.execute("create table people(id integer primary key, name text, town text)")
        db.executemany("insert into people values(?, ?, ?)", [(n + 1, "Anna Bob Chris".split()[n % 3], "Köln Wien Basel".split()[n % 3]) for n in range(60)])
    db.close()


with tempfile.TemporaryDirectory() as folder, HTTPServer(("127.0.0.1", 0), Sink) as server:
    folder = Path(folder)
    steps, tables, printer = (folder / n for n in ("steps", "people.db", "printer.conf"))
    steps.write_text(STEPS)
    database(tables)
    printer.write_text("ipp://10.0.2.100:631/pdf")
    Sink.keep = []
    threading.Thread(target=server.serve_forever, daemon=True).start()
    status = subprocess.run([sys.executable, HERE / "mxe_app.py", *sys.argv[1:], "--file", f"{tables}=/Users/Shared/people.db", "--file", f"{printer}=/System/etc/printer.conf",
                             "--netdev", f"user,id=n0,restrict=on,guestfwd=tcp:10.0.2.100:631-cmd:nc -N 127.0.0.1 {server.server_port}",
                             "--run", f"cp /Users/Shared/people.db $HOME/people.db && {START}", steps],
                            env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/DB Browser for SQLite"}).returncode
    server.shutdown()
    if status:
        raise SystemExit(status)
    assert len(Sink.keep) == 1, f"{len(Sink.keep)} documents instead of one"
    pdf = folder / "table.pdf"
    pdf.write_bytes(Sink.keep[0])
    info = subprocess.check_output(["pdfinfo", pdf], text=True)
    # Of 60 lines, which need two pages, 20 are left after saving and a new start.
    assert re.search(r"Pages: +1\b", info), info
    page = subprocess.check_output(["pdftoppm", "-r", "144", "-gray", pdf])
    _, size, _, dots = page.split(b"\n", 3)
    width = int(size.split()[0])
    rows = [dots[n:n + width] for n in range(0, len(dots), width)]
    # The cells are dark. The numbers in the first column were once printed without their digits.
    left = min(x for row in rows for x in [next((k for k, v in enumerate(row) if v < 60 and max(row[k:k + 12]) < 60), width)])
    cells = [row[left:left + 12 * 2] for row in rows if row[left] < 60]
    written = sum(max(cell) > 150 for cell in cells)
    assert len(cells) > 200 and written > len(cells) // 4, (left, len(cells), written)
    print("PASS changed, saved, opened again, and printed with its numbers", flush=True)
