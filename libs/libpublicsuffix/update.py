#!/usr/bin/env python3
"""Turn the public suffix list into the table of this library.

    curl -O https://publicsuffix.org/list/public_suffix_list.dat
    python3 libs/libpublicsuffix/update.py public_suffix_list.dat

Names with letters beyond ASCII are stored as they travel in the network.
"""
import pathlib
import re
import sys


def ascii_name(label: str) -> str:
    return label if label.isascii() else "xn--" + label.encode("punycode").decode()


def main() -> None:
    text = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
    version = re.search(r"^// VERSION: (\S+)", text, re.M).group(1)
    rules = set()
    for line in text.splitlines():
        rule = line.split()[0].lower() if line.strip() else ""
        if not rule or rule.startswith("//"):
            continue
        mark = "!" if rule.startswith("!") else ""
        name = ".".join(ascii_name(label) for label in rule.lstrip("!").split("."))
        if not re.fullmatch(r"(\*\.)?[a-z0-9.-]+", name):
            sys.exit(f"unexpected rule: {rule!r}")
        rules.add(mark + name)
    if len(rules) < 5000:
        sys.exit("the list is too short")
    folder = pathlib.Path(__file__).parent / "src"
    (folder / "rules.txt").write_text("\n".join(sorted(rules)) + "\n", encoding="ascii")
    (folder / "version.txt").write_text(version + "\n", encoding="ascii")
    print(len(rules), "rules of", version)


if __name__ == "__main__":
    main()
