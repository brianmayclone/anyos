#!/usr/bin/env python3
"""Count the source lines of anyOS: all lines, and code without comments and blank lines.

Only files tracked by git count. Code from other projects in third_party is
listed separately. Python docstrings count as code.
"""
import collections
import os
import re
import subprocess
import sys

THIRD_PARTY = "third_party"
C_LIKE = {".rs", ".c", ".h", ".cpp", ".hpp", ".cc", ".cs", ".java", ".js", ".ts", ".S", ".ld"}
SEMICOLON = {".asm", ".nasm"}
HASH = {".py", ".sh", ".ps1", ".cmake", ".mk", ".s"}
HASH_NAMES = {"Makefile", "CMakeLists.txt"}
MIXED = {".inc"}  # C or assembly, told apart by content

COMMENT = r"(?P<line>//[^\n]*)|(?P<block>/\*)"
TOKENS = {
    # Rust strings may span lines, and 'a is a lifetime unless a quote follows one character.
    "rust": re.compile(
        r'\bb?r(?P<h>\#*)".*?"(?P=h)|"(?:\\.|[^"\\])*"|'
        r"'(?:\\[^\n]{1,10}?|[^\\'\n])'|" + COMMENT, re.S),
    "c": re.compile(
        r'"(?:\\.|[^"\\\n])*"|' r"'(?:\\.|[^'\\\n])*'|" + COMMENT, re.S),
    "js": re.compile(
        r'"(?:\\.|[^"\\\n])*"|' r"'(?:\\.|[^'\\\n])*'|`(?:\\.|[^`\\])*`|" + COMMENT, re.S),
}


def language(path, text=""):
    """The comment style of a file, or None if it is not source code."""
    ext = os.path.splitext(path)[1]
    if ext == ".rs":
        return "rust"
    if ext in (".js", ".ts"):
        return "js"
    if ext in C_LIKE:
        return "c"
    if ext in SEMICOLON:
        return ";"
    if ext in HASH or os.path.basename(path) in HASH_NAMES:
        return "#"
    if ext in MIXED:
        return ";" if re.search(r"^\s*;", text, re.M) else "c"
    return None


def block_end(text, start, nested):
    """The position after the comment that opens at `start`."""
    if not nested:
        end = text.find("*/", start + 2)
        return len(text) if end < 0 else end + 2
    depth = 0
    for mark in re.compile(r"/\*|\*/").finditer(text, start):
        depth += 1 if mark[0] == "/*" else -1
        if depth == 0:
            return mark.end()
    return len(text)


def code_lines(text, style):
    """The number of lines that hold more than comments and spaces."""
    if style in (";", "#"):
        lines = (line.strip() for line in text.split("\n"))
        return sum(1 for line in lines if line and not line.startswith(style))
    out, at, tokens = [], 0, TOKENS[style]
    while match := tokens.search(text, at):
        if match["line"] is None and match["block"] is None:
            out.append(text[at:match.end()])
            at = match.end()
            continue
        out.append(text[at:match.start()])
        end = match.end() if match["line"] is not None else block_end(
            text, match.start(), style == "rust")
        out.append(" " + "\n" * text.count("\n", match.start(), end))
        at = end
    out.append(text[at:])
    return sum(1 for line in "".join(out).split("\n") if line.strip())


def table(title, rows):
    print(f"\n  {title:<16} {'Files':>8} {'Total':>10} {'Code':>10}")
    print(f"  {'-' * 16} {'-' * 8} {'-' * 10} {'-' * 10}")
    for name, row in sorted(rows.items(), key=lambda item: -item[1][2]):
        print(f"  {name:<16} {row[0]:>8} {row[1]:>10} {row[2]:>10}")


def main():
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    listing = subprocess.run(["git", "-C", root, "ls-files", "-z"],
                             check=True, stdout=subprocess.PIPE).stdout
    areas, kinds, foreign, total = (collections.defaultdict(lambda: [0, 0, 0]) for _ in range(4))
    for name in map(os.fsdecode, listing.split(b"\0")[:-1]):
        path = os.path.join(root, name)
        if language(name) is None or os.path.islink(path) or not os.path.isfile(path):
            continue
        with open(path, encoding="utf-8", errors="replace", newline=None) as file:
            text = file.read()
        lines = text.count("\n") + (not text.endswith("\n") and text != "")
        code = code_lines(text, language(name, text))
        parts = name.split("/")
        if parts[0] == THIRD_PARTY:
            targets = (foreign[THIRD_PARTY],)
        else:
            targets = (areas[parts[0] if len(parts) > 1 else "(top level)"],
                       kinds[os.path.splitext(name)[1] or parts[-1]], total["anyOS"])
        for row in targets:
            row[0] += 1
            row[1] += lines
            row[2] += code
    table("Directory", areas)
    table("Type", kinds)
    table("Own code", total)
    table("Other projects", foreign)
    print()
    return 0


if __name__ == "__main__":
    sys.exit(main())
