#!/usr/bin/env python3
"""Lets LibreOffice calculate the formulas of formulas.txt and writes expected.tsv.

Only needed when formulas or data.tsv change. LibreOffice gets an XLSX file without
results, so it calculates everything, and answers with a file of its own kind.
"""
import re
import subprocess
import sys
import tempfile
import zipfile
from datetime import datetime
import xml.etree.ElementTree as ET
from pathlib import Path
from xml.sax.saxutils import escape

HERE = Path(__file__).parent
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PACKAGE = "http://schemas.openxmlformats.org/package/2006"
# Formulas that need all cells of an area are array formulas in files
ARRAY = re.compile(r"^(SUM|MAX|SUMPRODUCT|MATCH|LOOKUP|INDEX|COUNTA)\(.*(\*|>|=|IF\(|LEN\(|ROW\(|FILTER|SORT|UNIQUE|SEQUENCE|TRANSPOSE|FREQUENCY|MMULT|LARGE|XLOOKUP)")


def newer():
    names = (HERE / "../../src/formula/names.rs").read_text()
    return {n: ("_xlfn._xlws." if "X" in f else "_xlfn.") for n, f in re.findall(r'f\("([^"]+)", "[^"]+", \d+, \d+, ([^)]*)\)', names) if "N" in f or "X" in f}


def prefixed(formula, new):
    parts = re.split(r'("(?:[^"]|"")*")', formula)
    parts[::2] = [re.sub(r"[A-Z][A-Z0-9.]*(?=\()", lambda m: new.get(m[0], "") + m[0], p) for p in parts[::2]]
    return "".join(parts)


def cell(place, text):
    if text.startswith("="):
        return f'<c r="{place}"><f>{escape(text[1:])}</f></c>'
    if text in ("TRUE", "FALSE"):
        return f'<c r="{place}" t="b"><v>{int(text == "TRUE")}</v></c>'
    if text == "#N/A":
        return f'<c r="{place}" t="e"><v>#N/A</v></c>'
    try:
        if text in (" 7", "007"):
            raise ValueError
        float(text)
        return f'<c r="{place}"><v>{text}</v></c>'
    except ValueError:
        return f'<c r="{place}" t="inlineStr"><is><t xml:space="preserve">{escape(text)}</t></is></c>'


def main():
    data = [line.split("\t") for line in (HERE / "data.tsv").read_text().splitlines()]
    formulas = (HERE / "formulas.txt").read_text().splitlines()
    new = newer()
    rows = {}
    for place, text in data:
        column, row = re.match(r"([A-Z]+)(\d+)", place).groups()
        rows.setdefault(int(row), {})[column] = cell(place, text)
    # The formulas stand far below and to the right, where no data is beside them
    for at, formula in enumerate(formulas):
        place = f"Z{at + 101}"
        kind = f' t="array" ref="{place}"' if ARRAY.match(formula) else ""
        rows.setdefault(at + 101, {})["Z"] = f'<c r="{place}"><f{kind}>{escape(prefixed(formula, new))}</f></c>'
    body = "".join(f'<row r="{r}">' + "".join(rows[r][c] for c in sorted(rows[r], key=lambda c: (len(c), c))) + "</row>" for r in sorted(rows))
    with tempfile.TemporaryDirectory() as folder:
        file = Path(folder) / "all.xlsx"
        with zipfile.ZipFile(file, "w") as z:
            z.writestr("[Content_Types].xml", f'<Types xmlns="{PACKAGE}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>')
            z.writestr("_rels/.rels", f'<Relationships xmlns="{PACKAGE}/relationships"><Relationship Id="r1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>')
            z.writestr("xl/workbook.xml", f'<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="Sheet1" sheetId="1" r:id="r1"/></sheets></workbook>')
            z.writestr("xl/_rels/workbook.xml.rels", f'<Relationships xmlns="{PACKAGE}/relationships"><Relationship Id="r1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>')
            z.writestr("xl/worksheets/sheet1.xml", f'<worksheet xmlns="{MAIN}"><sheetData>{body}</sheetData></worksheet>')
        subprocess.run(["soffice", f"-env:UserInstallation=file://{folder}/profile", "--headless", "--convert-to", "fods", "--outdir", folder, str(file)], check=True, timeout=55, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env={"HOME": folder, "PATH": "/usr/bin:/bin", "LC_ALL": "en_US.UTF-8", "LANG": "en_US.UTF-8"})
        tree = ET.parse(Path(folder) / "all.fods")
    found = results(tree)
    lines = [f"{formula}\t{found.get(at + 100, ('empty', ''))[0]}\t{found.get(at + 100, ('empty', ''))[1]}" for at, formula in enumerate(formulas)]
    (HERE / "expected.tsv").write_text("\n".join(lines) + "\n")


def days(text):
    """A date or a duration as the number that a cell holds."""
    if text.lstrip("-").startswith("PT"):
        hours, minutes, seconds = re.match(r"-?PT(\d+)H(\d+)M([\d.]+)S", text).groups()
        return repr((int(hours) * 3600 + int(minutes) * 60 + float(seconds)) / 86400)
    if text.startswith("-") or len(text.split("-")[0]) > 4:
        return text
    return repr((datetime.fromisoformat(text) - datetime(1899, 12, 30)).total_seconds() / 86400)


def results(tree):
    """{row: (kind, value)} of column Z"""
    ns = {"t": "urn:oasis:names:tc:opendocument:xmlns:table:1.0", "o": "urn:oasis:names:tc:opendocument:xmlns:office:1.0", "x": "urn:oasis:names:tc:opendocument:xmlns:text:1.0", "c": "urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0"}
    key = lambda space, name: f"{{{ns[space]}}}{name}"
    found, row = {}, 0
    for r in tree.iter(key("t", "table-row")):
        times = int(r.get(key("t", "number-rows-repeated"), 1))
        column = 0
        for c in r:
            many = int(c.get(key("t", "number-columns-repeated"), 1))
            if column <= 25 < column + many and (kind := c.get(key("o", "value-type"))):
                text = "\n".join("".join(p.itertext()) for p in c.findall("x:p", ns))
                if c.get(key("c", "value-type")) == "error":
                    kind, value = "error", text
                elif kind == "boolean":
                    value = c.get(key("o", "boolean-value")).upper()
                elif kind == "string":
                    value = c.get(key("o", "string-value")) or text
                else:
                    kind, value = "number", c.get(key("o", "value")) or days(c.get(key("o", "date-value")) or c.get(key("o", "time-value")))
                found[row] = (kind, value)
            column += many
        row += times
    return found


if __name__ == "__main__":
    sys.exit(main())
