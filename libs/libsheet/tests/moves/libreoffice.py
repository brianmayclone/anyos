#!/usr/bin/env python3
"""Lets LibreOffice make the changes of changes.txt and writes expected.txt.

Only needed when changes.txt or data.tsv change. Needs LibreOffice with its Python
module `uno`. Every change starts with a new workbook. Below `## change` stand the
cells `sheet <tab> cell <tab> formula <tab> value`, for all but the first only those
that are not as before the change. `gone` is a cell that is empty now.

    irows, drows, icols, dcols   sheet first count
    copy, move                   sheet area target
    sort                         sheet area, then column and direction, more than once
    fill                         sheet area direction count
"""
import os
import re
import subprocess
import tempfile
import time
from pathlib import Path

import uno
from com.sun.star.beans import PropertyValue
from com.sun.star.sheet.FillDirection import TO_BOTTOM, TO_RIGHT
from com.sun.star.table import CellAddress, TableSortField

HERE = Path(__file__).parent


def option(name, value):
    result = PropertyValue()
    result.Name, result.Value = name, value
    return result


def to_office(text):
    """Sheets with a point, and `!` for the common cells of two areas."""
    text = re.sub(r"(?<=\d) (?=[A-Z]+\d)", "!", text)
    return re.sub(r"(Sheet\d)!", r"$\1.", text)


def from_office(text):
    """The spelling of anyCal. What is left of a deleted cell is only `#REF!`."""
    if "#REF!" in text:
        return "#REF!"
    text = re.sub(r"(?<=\d)!(?=\$?[A-Z]+\$?\d)", " ", text)
    return re.sub(r"\$?(Sheet\d)\.", r"\1!", text).removeprefix("=")


def workbook(desktop, data):
    book = desktop.loadComponentFromURL("private:factory/scalc", "_blank", 0, (option("Hidden", True),))
    sheets = book.Sheets
    sheets.getByIndex(0).Name = "Sheet1"
    for name in sheets.ElementNames[1:]:
        sheets.removeByName(name)
    sheets.insertNewByName("Sheet2", 1)
    book.NamedRanges.addNewByName("Amounts", "$Sheet1.$B$2:$B$6", CellAddress(0, 0, 0), 0)
    for sheet, place, text in data:
        cell = sheets.getByIndex(int(sheet)).getCellRangeByName(place)
        if text.startswith("="):
            cell.Formula = to_office(text)
        elif re.fullmatch(r"-?[\d.]+", text):
            cell.Value = float(text)
        else:
            cell.String = text
    return book


def change(book, words):
    kind, sheet, *words = words
    sheet = book.Sheets.getByIndex(int(sheet))
    if kind[1:] in ("rows", "cols"):
        lines = sheet.Rows if kind[1:] == "rows" else sheet.Columns
        (lines.insertByIndex if kind[0] == "i" else lines.removeByIndex)(int(words[0]), int(words[1]))
        return
    area = sheet.getCellRangeByName(words[0])
    if kind in ("copy", "move"):
        target = sheet.getCellRangeByName(words[1]).getCellByPosition(0, 0).CellAddress
        (sheet.copyRange if kind == "copy" else sheet.moveRange)(target, area.RangeAddress)
    elif kind == "sort":
        fields = []
        for column, direction in zip(words[1::2], words[2::2]):
            field = TableSortField()
            field.Field, field.IsAscending = int(column), direction == "up"
            fields.append(field)
        fields = uno.Any("[]com.sun.star.table.TableSortField", tuple(fields))
        area.sort((option("SortFields", fields), option("ContainsHeader", False)))
    elif kind == "fill":
        a, down, count = area.RangeAddress, words[1] == "down", int(words[2])
        whole = sheet.getCellRangeByPosition(a.StartColumn, a.StartRow, a.EndColumn + (0 if down else count), a.EndRow + (count if down else 0))
        whole.fillAuto(TO_BOTTOM if down else TO_RIGHT, a.EndRow - a.StartRow + 1 if down else a.EndColumn - a.StartColumn + 1)
    else:
        raise SystemExit(f"unknown change {kind}")


def cells(book):
    book.calculateAll()
    result = {}
    for number in (0, 1):
        sheet = book.Sheets.getByIndex(number)
        cursor = sheet.createCursor()
        cursor.gotoEndOfUsedArea(False)
        end = cursor.RangeAddress
        area = sheet.getCellRangeByPosition(0, 0, end.EndColumn, end.EndRow)
        for y, (formulas, values) in enumerate(zip(area.FormulaArray, area.DataArray)):
            for x, (formula, value) in enumerate(zip(formulas, values)):
                if formula == "":
                    continue
                if sheet.getCellByPosition(x, y).getError():
                    value = "error"
                elif isinstance(value, float):
                    value = f"n{value!r}"
                else:
                    value = f"t{value}"
                result[f"{number}\t{chr(65 + x)}{y + 1}"] = f"{from_office(formula) if formula.startswith('=') else ''}\t{value}"
    result["name\tAmounts"] = from_office(book.NamedRanges.getByName("Amounts").Content) + "\t"
    return result


def main():
    data = [line.split("\t") for line in (HERE / "data.tsv").read_text().splitlines()]
    out, before = [], {}
    with tempfile.TemporaryDirectory() as home:
        pipe = f"moves{os.getpid()}"
        office = subprocess.Popen(
            ["soffice", f"-env:UserInstallation=file://{home}/profile", "--headless", "--norestore", f"--accept=pipe,name={pipe};urp;"],
            env=dict(os.environ, HOME=home, LC_ALL="en_US.UTF-8"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            local = uno.getComponentContext()
            resolver = local.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", local)
            for attempt in range(150):
                try:
                    context = resolver.resolve(f"uno:pipe,name={pipe};urp;StarOffice.ComponentContext")
                    break
                except Exception:
                    if attempt == 149:
                        raise
                    time.sleep(.2)
            desktop = context.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", context)
            for line in ["none", *(HERE / "changes.txt").read_text().splitlines()]:
                book = workbook(desktop, data)
                if line != "none":
                    change(book, line.split())
                now = cells(book)
                book.close(True)
                out.append(f"## {line}")
                out += [f"{place}\t{text}" for place, text in now.items() if before.get(place) != text]
                out += [f"{place}\tgone" for place in before if place not in now]
                before = before or now
            try:
                desktop.terminate()
            except Exception:
                pass
            office.wait(10)
        finally:
            if office.poll() is None:
                office.terminate()
                office.wait(10)
    (HERE / "expected.txt").write_text("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
