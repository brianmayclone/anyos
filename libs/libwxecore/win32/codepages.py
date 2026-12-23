#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Compile the upper halves of the single-byte code pages for MLang."""
import sys

# number, codec, family, GDI charset, web name, header and body name, description
PAGES = [
    (1252, "cp1252", 1252, 0, "Windows-1252", "iso-8859-1", "Western European (Windows)"),
    (1250, "cp1250", 1250, 238, "windows-1250", "iso-8859-2", "Central European (Windows)"),
    (1251, "cp1251", 1251, 204, "windows-1251", "koi8-r", "Cyrillic (Windows)"),
    (1253, "cp1253", 1253, 161, "windows-1253", "iso-8859-7", "Greek (Windows)"),
    (1254, "cp1254", 1254, 162, "windows-1254", "iso-8859-9", "Turkish (Windows)"),
    (1255, "cp1255", 1255, 177, "windows-1255", "windows-1255", "Hebrew (Windows)"),
    (1256, "cp1256", 1256, 178, "windows-1256", "windows-1256", "Arabic (Windows)"),
    (1257, "cp1257", 1257, 186, "windows-1257", "windows-1257", "Baltic (Windows)"),
    (1258, "cp1258", 1258, 163, "windows-1258", "windows-1258", "Vietnamese (Windows)"),
    (874, "cp874", 874, 222, "windows-874", "windows-874", "Thai (Windows)"),
    (437, "cp437", 1252, 0, "IBM437", "IBM437", "OEM United States"),
    (850, "cp850", 1252, 0, "ibm850", "ibm850", "Western European (DOS)"),
    (852, "cp852", 1250, 238, "ibm852", "ibm852", "Central European (DOS)"),
    (855, "cp855", 1251, 204, "IBM855", "IBM855", "OEM Cyrillic"),
    (857, "cp857", 1254, 162, "ibm857", "ibm857", "Turkish (DOS)"),
    (858, "cp858", 1252, 0, "IBM00858", "IBM00858", "OEM Multilingual Latin I"),
    (860, "cp860", 1252, 0, "IBM860", "IBM860", "Portuguese (DOS)"),
    (861, "cp861", 1252, 0, "ibm861", "ibm861", "Icelandic (DOS)"),
    (863, "cp863", 1252, 0, "IBM863", "IBM863", "French Canadian (DOS)"),
    (865, "cp865", 1252, 0, "IBM865", "IBM865", "Nordic (DOS)"),
    (866, "cp866", 1251, 204, "cp866", "cp866", "Cyrillic (DOS)"),
    (20866, "koi8_r", 1251, 204, "koi8-r", "koi8-r", "Cyrillic (KOI8-R)"),
    (21866, "koi8_u", 1251, 204, "koi8-u", "koi8-u", "Cyrillic (KOI8-U)"),
    (28591, "iso8859_1", 1252, 0, "iso-8859-1", "iso-8859-1", "Western European (ISO)"),
    (28592, "iso8859_2", 1250, 238, "iso-8859-2", "iso-8859-2", "Central European (ISO)"),
    (28593, "iso8859_3", 1254, 162, "iso-8859-3", "iso-8859-3", "Latin 3 (ISO)"),
    (28594, "iso8859_4", 1257, 186, "iso-8859-4", "iso-8859-4", "Baltic (ISO)"),
    (28595, "iso8859_5", 1251, 204, "iso-8859-5", "iso-8859-5", "Cyrillic (ISO)"),
    (28596, "iso8859_6", 1256, 178, "iso-8859-6", "iso-8859-6", "Arabic (ISO)"),
    (28597, "iso8859_7", 1253, 161, "iso-8859-7", "iso-8859-7", "Greek (ISO)"),
    (28598, "iso8859_8", 1255, 177, "iso-8859-8", "iso-8859-8", "Hebrew (ISO-Visual)"),
    (28599, "iso8859_9", 1254, 162, "iso-8859-9", "iso-8859-9", "Turkish (ISO)"),
    (28603, "iso8859_13", 1257, 186, "iso-8859-13", "iso-8859-13", "Estonian (ISO)"),
    (28605, "iso8859_15", 1252, 0, "iso-8859-15", "iso-8859-15", "Latin 9 (ISO)"),
]
# Unicode pages and ASCII are converted by rule and have no table.
RULES = [
    (65001, 1200, 0, "utf-8", "utf-8", "Unicode (UTF-8)"),
    (1200, 1200, 0, "utf-16", "utf-16", "Unicode"),
    (1201, 1200, 0, "unicodeFFFE", "unicodeFFFE", "Unicode (Big-Endian)"),
    (20127, 1252, 0, "us-ascii", "us-ascii", "US-ASCII"),
]


def upper(codec):
    for byte in range(128, 256):
        try:
            yield ord(bytes([byte]).decode(codec))
        except UnicodeDecodeError:
            # Windows passes unassigned C1 codes of its own pages through.
            yield byte if byte < 160 and codec.startswith("cp125") else 0xFFFD


out = ["static const u16 upper_halves[][128] = {"]
for page in PAGES:
    values = list(upper(page[1]))
    out.append(f"    {{  // {page[0]}")
    out += ["        " + ", ".join(f"0x{v:04x}" for v in values[i:i + 16]) + "," for i in range(0, 128, 16)]
    out.append("    },")
out += ["};", "static const CodePage code_pages[] = {"]
rows = [(p[0], p[2], p[3], i, *p[4:]) for i, p in enumerate(PAGES)] + [(r[0], r[1], r[2], -1, *r[3:]) for r in RULES]
out += [f'    {{{n}, {family}, {charset}, {table}, "{web}", "{mail}", "{text}"}},' for n, family, charset, table, web, mail, text in rows]
out.append("};")
with open(sys.argv[1], "w", encoding="ascii") as output:
    output.write("\n".join(out) + "\n")
