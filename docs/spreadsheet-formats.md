# Spreadsheet files

Each format has a library of its own that fills or reads a `Workbook` of `libsheet`. None of them
knows a program, all of them build and are tested on the host: `cargo +stable test -p libxlsx`.

| Library | Files | Reads | Writes |
| --- | --- | --- | --- |
| `libxlsx` | XLSX, XLTX, XLSM, XLTM | yes | XLSX, XLTX, XLSM |
| `libods` | ODS, OTS | yes | yes |
| `libcsv` | CSV, TSV | yes | yes |
| `libxls` | XLS, XLT of Excel 97 to 2003 | yes | no, saving makes an XLSX or ODS file |
| `libnumbers` | Numbers since 2013 | yes | no, saving makes an XLSX or ODS file |

## Use

```rust
let read = libxlsx::read(&bytes)?;      // book, losses, template, macros
let losses = libxlsx::losses(&read.book, libxlsx::Kind::Xlsx); // before saving
let (bytes, losses) = libxlsx::write(&read.book, libxlsx::Kind::Xlsx)?;
```

`Loss::key` names what a format cannot hold. The program has the text for it in the language of
the user. CSV has `libcsv::table::load` and `save` with the character set and the separator.

## Rules

- A wrong number is worse than a missing function. A formula that anyCal does not know keeps its
  stored result, is not calculated, and goes back into a file of the same kind
- Macros are never run. XLSM files keep them, all other formats name them as a loss
- Nothing is loaded from outside of the file: no links to other files, no pictures from the network
- Size, depth and number of parts are limited. The tests change bytes of good files at random
- Saving is refused as too large if the file could not be opened again: more than 256 MiB in one part
- In CSV files `007`, `1E5`, `3-4` and numbers with more than 15 digits stay texts. `10.11.12` becomes a date where people write dates like that

## What is taken over

| | XLSX | ODS | XLS |
| --- | --- | --- | --- |
| Values, formulas, array formulas, names | yes | yes | yes |
| Looks, number formats, texts with several fonts | yes | yes | yes, patterns become one colour |
| Merged cells, frozen rows, filters | yes | yes | yes, but not what a filter selects |
| Conditional formats, allowed values | yes | yes | the kinds of Excel 2003 |
| Comments, links, page and print areas | yes | yes | yes |
| Charts | yes | yes | yes, combined ones are named as a loss |
| Pivot tables | yes, unknown ones stay in the file | yes, unknown ones keep their results | no |
| Pictures | yes, unknown ones stay in the file | yes, but not how they are cut | no |
| Combined charts | stay in the file | no | no |

A chart that nobody changed goes back into an XLSX file as it was. After a change it has what
`libsheet::chart` knows, the rest is named as a loss.

XLS files of Excel 95 and older and files with a password are refused with their own error. LibreOffice
stores 0 or an empty text in XLS files for results that it has not calculated, so its files are
calculated again when they are opened.

## Numbers

`libiwork` opens the package and reads the tables, `libnumbers` makes a workbook of them. The format
is not published, so everything that is not understood is named as a loss.

- A sheet of Numbers holds any number of tables. Each becomes a sheet of its own, `Sheet - Table` if
  there are several
- Taken over: values, number formats, fonts, fills, lines, sizes, joined cells, fixed titles, comments, links
- Formulas show the result that the file holds and do not calculate again. Named as `formula`
- Menus show the chosen text. Older files only store its place in the list; if the list is missing the
  cell shows `#VALUE!`, not the place
- Days before March of 1900 become texts, sheets cannot count them
- Not taken over, but named: charts, pictures, text boxes, filters, conditional formats, lengths of time as `1h 5m`
- Files with a password and files of Numbers '09 are refused with their own error

Checked with real files of 2015, 2024 and 2026 against the previews in them.

Not supported: XLSB, writing XLS, writing Numbers.
