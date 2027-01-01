# anyCal

anyCal calculates with tables. It opens and saves workbooks of other programs, draws charts and
prints. Together with anyPage it is anyOffice.

## Files

| File | Opens | Saves |
| --- | --- | --- |
| XLSX, XLTX, XLSM | yes | yes |
| ODS, OTS | yes | yes |
| CSV, TSV | yes | yes, one sheet with its results |
| XLS, XLT (Excel 97 to 2003), XLTM | yes, as a new workbook | no, save as XLSX or ODS |
| Numbers (since 2013) | yes, as a new workbook | no, save as XLSX or ODS |

[Spreadsheet files](spreadsheet-formats.md) lists what is taken over from each kind of file.

- What a file cannot hold is named before saving. You can cancel and choose another kind.
- Macros stay in an XLSM file, but never run. Nothing is loaded from the network.
- A CSV file can have numbers such as `1.234`, which mean different things in different countries.
  If nothing in the file shows which sign stands before the decimals, anyCal asks.
- In a CSV file, `(7)` is read as -7 and `10.11.12` as a date. CSV files are saved as UTF-8 with the
  separator of the language, also if the file had others before.
- Files with a password, files of Excel 95 or older and files above 256 MB are refused.

## Use

| Keys | What they do |
| --- | --- |
| Enter, Tab, arrows | Finish the cell and go on. With Shift, Enter and Tab go back |
| F2 | Change the cell. While you type, arrow keys then move in the text |
| F4 | In a formula, change `A1` to `$A$1`, `A$1`, `$A1` and back |
| Ctrl+arrow, Ctrl+Home, Ctrl+End | Go to the edge of the data, the first or the last cell |
| Ctrl+Page Up, Ctrl+Page Down | Another sheet |
| Ctrl+F | Find and replace on this sheet |
| Ctrl+Shift+V | Paste only the values |
| Ctrl+Z, Ctrl+Y | Undo and redo |
| Ctrl+P | Print, or save as a PDF |

A formula begins with `=`. In German the functions have German names, such as `SUMME`, in all other
languages English ones. Arguments are separated with `,` in English and with `;` in all other languages.

- **Filter:** select the table and click the filter button. The arrow in each heading opens a list
  of values to choose and to sort. Hidden rows are also missing in charts and on paper.
- **Charts:** select the cells with their headings and click the chart button. Columns, bars,
  lines, areas, circles, rings, points and nets are possible. Click a chart to move it, change its size or
  choose its options at the right.
- **Colors by value:** select the cells and choose Format > Colors by Value. Cells can get a look
  when they meet a condition, a color scale or bars. The newest rule counts first. The same menu
  then lists the rules of the sheet, to change or delete them.
- **Pictures:** choose Insert > Picture. Click a picture to move it, or pull a corner to change its
  size. They follow inserted and deleted rows and columns, and are printed.
- **Pivot tables:** select the cells with their titles and choose Insert > Pivot Table. The result
  comes on a new sheet. Click into it and choose the same menu to change or delete it. When the
  source changes, the line at the bottom says so, and Insert > Update Pivot Tables calculates again.
- **Copy:** other programs get cells as a table with its looks, and a chart as a picture.
- **Print:** File has a switch that puts all columns on one page.

## Results

`moves.rs` compares where formulas point after rows, columns and cells were inserted, deleted,
moved, copied, sorted or filled in.

More than 1200 formulas are compared with LibreOffice by `compare.rs` and `more.rs` in
`libs/libsheet/tests`. Where anyCal intentionally gives another result, the formula and the reason
are in [`compare/differences.tsv`](../libs/libsheet/tests/compare/differences.tsv) and
[`more/differences.tsv`](../libs/libsheet/tests/more/differences.tsv). Excel itself was not
available for a comparison. The most important differences:

- `TRUE` is no number, so `SUM` over an area leaves it out
- `COUNTIF` and `SUMIF` also find texts that are the number, such as `007` for 7. Texts with more
  than 15 digits must be the same text
- Times are rounded to the second before the hour or minute is taken

A formula that anyCal does not know keeps the result of the file. A small corner in the cell
shows that this result was not calculated here. The formula goes back into a file of the same kind.
If rows or columns are inserted or deleted, such a formula cannot follow. Then its last result
stays as a value, and anyCal says so. Undo brings the formula back.

Some workbooks have formulas that depend on themselves and are repeated until the result hardly
changes. anyCal does not repeat them: they keep their last result, with the same mark after a
change. Saving keeps the setting, and Excel calculates an XLSX file again when it opens it. In all
other workbooks such a formula shows `#REF!`.

A workbook can ask to calculate with the numbers as they are shown. Then anyCal rounds results and
typed numbers to the digits of their format, also when the format changes. Dates and numbers
without a fixed count of digits are not rounded.

## Not there yet

- Pivot tables with filters, groups of dates, calculated fields or another order cannot be changed.
  Their last results are shown, and an XLSX file keeps them. ODS files get only the results. They
  also get only the results when a column of the source has no title, or a field shares its title
- Pictures cannot be turned or cut here. Turned and mirrored ones are shown upright, and
  those in groups or of the kinds EMF, WMF and SVG are not shown. An XLSX file keeps all of
  this. When a picture is cut and you save as ODS, all of it is seen again, and anyCal says so
- Color scales and bars of a file can be deleted, but not changed
- Texts that are turned in a file are shown straight. The file keeps the angle
- XLS and Numbers files are only read. XLSB files cannot be opened
- Formulas of Numbers files become their last results, and their charts are not shown
- Functions of your own and macros

## Source

| Part | Content |
| --- | --- |
| `apps/anycal` | Windows, menus, keys, files |
| `libs/libsheet` | Workbook, formulas, changes with undo |
| `libs/libnumfmt` | Number formats |
| `libs/libsheetview` | Paints sheets on the screen and on paper |
| `libs/libchart` | Draws charts |
| `libs/libxlsx`, `libods`, `libcsv`, `libxls`, `libnumbers` | Files |

The libraries are tested on the host, for example `cargo +stable test -p libsheet`.

## Tables in documents

Another program can keep a workbook inside its document and let anyCal edit it:

1. It writes the workbook to `NAME.xlsx` in a folder of its own. Without this file anyCal begins an
   empty table. `NAME.view` can hold the cells that the document shows, such as `Sheet 1!A1:C5`.
2. It starts `anyCal --embedded NAME.xlsx`. New, Open and Save As are switched off in this window.
3. With each Save anyCal writes `NAME.xlsx`, then `NAME.png` with the cells at 192 dpi, and at last
   `NAME.part`. Its first line names the cells, its second line has width and height in EMU.
4. The program takes over the files when `NAME.part` appears, and deletes it. If anyCal ends
   without it, nothing has changed.

If the document showed the whole table, new rows and columns appear in it too. Otherwise it keeps
the cells of `NAME.view`. The picture shows at most 15 inches in each direction.
