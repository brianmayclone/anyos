#!/usr/bin/env python3
"""Check how scripts/count_lines.py tells code from comments."""
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts"))
from count_lines import code_lines, language

CASES = [
    ("code before a comment", "a.rs", "let a = 1; /* one */\nlet b = 2;\n", 2),
    ("comment marks in a string", "a.rs", 'let g = "*/*";\nlet b = 2; // two\n// three\n', 2),
    ("raw string", "a.rs", 'let g = r#"/* " //"#;\nlet b = 2;\n', 2),
    ("lifetimes and characters", "a.rs", "fn f<'a>(x: &'a str) {}\nlet q = '\"';\n/* no */\n", 2),
    ("nested comment", "a.rs", "/* a /* b */\nstill */\nlet a = 1;\n", 1),
    ("comment over several lines", "a.c", "int a; /* one\ntwo\n\n*/ int b;\n", 2),
    ("path in a string", "a.c", 'open("/tmp//x");\n#include <a.h>\n', 2),
    ("apostrophe in a comment", "a.c", "// don't\nint a;\n/* can't */\n", 1),
    ("template text", "a.js", "let a = `/*`;\nlet b;\n", 2),
    ("shell", "a.sh", "#!/bin/sh\n# note\necho '#'\n\n", 1),
    ("assembly", "a.asm", "; note\n  mov eax, 1 ; one\n", 1),
    ("assembly include", "a.inc", "; it's a table\ndb 1\n", 1),
    ("C include", "a.inc", "/* table */\n1, 2,\n", 1),
    ("make", "Makefile", "# note\nall:\n", 1),
    ("empty", "a.c", "", 0),
]

failed = 0
for name, path, text, wanted in CASES:
    found = code_lines(text, language(path, text))
    if found != wanted:
        failed += 1
        print(f"FAILED {name}: {found} lines, expected {wanted}")
for path in ("a.json", "a.md", "a.lock", "Icon.ico"):
    if language(path) is not None:
        failed += 1
        print(f"FAILED {path} counts as code")
print(f"{len(CASES)} cases, {failed} failed")
sys.exit(failed != 0)
