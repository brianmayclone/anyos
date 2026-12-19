# SPDX-License-Identifier: MIT
"""Compile Unicode data into BMP ranges for WXE's UTF-16 APIs."""
import sys
import unicodedata


def delta(code, mapped):
    if len(mapped) == 1 and ord(mapped) <= 0xffff:
        return (ord(mapped) - code) & 0xffff
    return 0


def properties(code):
    c = chr(code)
    category = unicodedata.category(c)
    words = (
        c.isupper(), c.islower(), c.isdecimal(), c.isspace(),
        category.startswith("P") or (c.isascii() and category.startswith("S")),
        category == "Cc", category == "Zs" or c == "\t",
        c in "0123456789ABCDEFabcdef０１２３４５６７８９ＡＢＣＤＥＦａｂｃｄｅｆ",
        c.isalpha(), category not in ("Cn", "Cs"),
        category in ("Mn", "Me"),  # private CharNext/CharPrev continuation flag
    )
    flags = sum(1 << i for i, v in enumerate(words) if v)
    return flags, delta(code, c.lower()), delta(code, c.upper())


with open(sys.argv[1], "w", encoding="ascii") as output:
    last = None
    for code in range(0x10000):
        props = properties(code)
        if props != last:
            print("{%d,%d,%d,%d}," % (code, *props), file=output)
            last = props
