#!/usr/bin/env python3
"""pandoc turns a text into a web page, a Word document and a book, which go to an FTP
server of this computer. Takes the options of mxe_app.py; --program is the pandoc for
macOS, which is not part of the repository."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import zipfile

from ftp_files import Server

TEXT = """---
title: Grüße
lang: de
---

# Erstes Kapitel

Ein *kurzer* Text mit $x^2 + y^2$ und einer Liste:

1. eins
2. zwei

| Stadt | Einwohner |
|-------|----------:|
| Köln  | 1087353   |
"""
MADE = ("made.html", "made.docx", "made.epub")
STEPS = "\n".join([f'expect "{MADE[-1]} size=" 150', "wait 3", 'type "ftp 10.0.2.100"', "wait 3",
                   *(line for name in MADE for line in (f'type "put /Users/brian/{name} /{name}"', "wait 3")), 'type "bye"', "wait 1", "shot sent"])

cli = argparse.ArgumentParser()
cli.add_argument("--program", type=Path, required=True)
own, others = cli.parse_known_args()
with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    files, text = folder / "files", folder / "text.md"
    files.mkdir()
    text.write_text(TEXT)
    (folder / "steps").write_text(STEPS)
    server = Server(files)
    line = " && ".join(["cd $HOME", *(f"mxe run /Users/Shared/pandoc -s --mathml /Users/Shared/text.md -o {name}" for name in MADE)])
    done = subprocess.run([sys.executable, Path(__file__).parent / "mxe_app.py", *others, "--file", f"{own.program}=/Users/Shared/pandoc",
                           "--file", f"{text}=/Users/Shared/text.md", "--run", line, "--netdev", server.netdev(), folder / "steps"],
                          env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/pandoc"})
    if done.returncode:
        raise SystemExit(done.returncode)
    page = (files / "made.html").read_text()
    word = zipfile.ZipFile(files / "made.docx").read("word/document.xml").decode()
    book = zipfile.ZipFile(files / "made.epub")
    chapters = "".join(book.read(n).decode() for n in book.namelist() if re.search(r"ch\d+\.xhtml$", n))
    for name, content in zip(MADE, (page, word, chapters)):
        missing = [w for w in ("Erstes Kapitel", "kurzer", "Köln", "1087353") if w not in content]
        if missing:
            raise SystemExit(f"{name} lacks {missing}")
    if "<math" not in page or "<m:sSup>" not in word:
        raise SystemExit("the formula is missing")
    print("PASS a page, a document and a book", flush=True)
