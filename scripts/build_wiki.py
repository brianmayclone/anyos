#!/usr/bin/env python3
"""Turns docs/wiki into the pages of the GitHub wiki.

  build_wiki.py --check      check links, headings, pictures and the sidebar
  build_wiki.py OUT          the same, then write the pages to the folder OUT

The sources link to files of the repository by relative paths, so they also work
when read in docs/wiki. In the wiki a link to another page becomes its name, and
everything else an address of the main branch. OUT can be a clone of the wiki:
pages without a source are removed there, other files and .git stay.
"""
import argparse
import re
import sys
from pathlib import Path
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parent.parent
REPO = "brianmayclone/anyos"
PICTURES = {".png", ".jpg", ".jpeg", ".gif", ".svg", ".webp"}
SPECIAL = ("_Sidebar", "_Footer")
LINK = re.compile(r"(!?)\[((?:[^\[\]]|\[[^\]]*\]\([^)]*\))*)\]\(([^()\s]+)\)")
FENCE = re.compile(r"^\s*(```|~~~)")


def slug(heading):
    """The anchor that GitHub gives a heading."""
    text = re.sub(r"!?\[([^\]]*)\]\([^)]*\)", r"\1", heading.strip()).lower()
    return re.sub(r"[^\w\- ]", "", text).replace(" ", "-")


def prose(text):
    """Every line with the note whether it lies outside of a code block."""
    fence = None
    for line in text.splitlines(keepends=True):
        mark = FENCE.match(line)
        if mark and fence in (None, mark[1]):
            fence = None if fence else mark[1]
            yield line, False
        else:
            yield line, fence is None


def anchors(text):
    found, seen = set(re.findall(r'<a (?:id|name)="([^"]+)"', text)), {}
    for line, outside in prose(text):
        heading = re.match(r"#{1,6}\s+(.*?)\s*#*\s*$", line) if outside else None
        if heading:
            name = slug(heading[1])
            count = seen.get(name, 0)
            seen[name] = count + 1
            found.add(f"{name}-{count}" if count else name)
    return found


class Wiki:
    def __init__(self, root=ROOT, folder="docs/wiki"):
        self.root = root.resolve()
        self.folder = self.root / folder
        self.pages = {p.stem: p for p in sorted(self.folder.glob("*.md"))}
        self.errors = []
        self.linked = {}

    def address(self, page, picture, target):
        """The address of a link in the wiki. Mistakes go to self.errors."""
        def wrong(what):
            self.errors.append(f"{page}: {what}: {target}")
            return target

        if re.match(r"[a-z][a-z0-9+.-]*:", target):
            if re.match(rf"https://(github\.com/{REPO}/(blob|tree|wiki)/|raw\.githubusercontent\.com/{REPO}/)", target):
                return wrong("use a relative path for a file of the repository or a page")
            return target
        path, _, anchor = target.partition("#")
        file = (self.folder / unquote(path)).resolve() if path else self.pages[page]
        if not file.is_relative_to(self.root) or not file.exists():
            return wrong("missing file")
        if anchor and file.suffix == ".md" and anchor not in anchors(file.read_text()):
            return wrong("missing heading")
        end = f"#{anchor}" if anchor else ""
        if not path:
            return end
        if file.parent == self.folder and file.suffix == ".md":
            self.linked.setdefault(page, set()).add(file.stem)
            return file.stem + end
        name = file.relative_to(self.root).as_posix()
        if picture:
            if file.suffix.lower() not in PICTURES:
                return wrong("not a picture")
            return f"https://raw.githubusercontent.com/{REPO}/main/{name}"
        kind = "tree" if file.is_dir() else "blob"
        return f"https://github.com/{REPO}/{kind}/main/{name}{end}"

    def convert(self, page):
        def link(match):
            picture, text, target = match.groups()
            if picture and not text.strip():
                self.errors.append(f"{page}: picture without a description: {target}")
            # A picture can be the text of a link.
            text = LINK.sub(link, text)
            return f"{picture}[{text}]({self.address(page, picture, target)})"

        out = []
        for line, outside in prose(self.pages[page].read_text()):
            if outside:
                # Inline code stays as it is.
                parts = re.split(r"(`+[^`]*`+)", line)
                if any("](" in p for p in parts[1::2]):
                    parts = [p if i % 2 else LINK.sub(link, p) for i, p in enumerate(parts)]
                    line = "".join(parts)
                else:
                    line = LINK.sub(link, line)
            out.append(line)
        return "".join(out)

    def build(self):
        for name in ("Home", *SPECIAL):
            if name not in self.pages:
                self.errors.append(f"{name}: page is missing")
        pages = {name: self.convert(name) for name in self.pages}
        if "_Sidebar" in self.pages:
            listed = self.linked.get("_Sidebar", set())
            for name in self.pages:
                if name not in SPECIAL and name not in listed:
                    self.errors.append(f"{name}: not in the sidebar")
        return pages


def write(pages, out):
    out.mkdir(parents=True, exist_ok=True)
    for old in out.glob("*.md"):
        if old.stem not in pages:
            old.unlink()
    for name, text in pages.items():
        (out / f"{name}.md").write_text(text)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("out", nargs="?", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    if not args.check and args.out is None:
        parser.error("name a folder or use --check")
    wiki = Wiki()
    pages = wiki.build()
    if wiki.errors:
        print("\n".join(wiki.errors), file=sys.stderr)
        return 1
    if args.out and not args.check:
        write(pages, args.out)
    print(f"{len(pages)} pages, no mistakes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
