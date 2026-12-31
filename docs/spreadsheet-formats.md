# Spreadsheet files

Each format has a library of its own that fills or reads a `Workbook` of `libsheet`. None of them
knows a program, all of them build and are tested on the host: `cargo +stable test -p libxlsx`.

| Library | Files | Reads | Writes |
| --- | --- | --- | --- |
| `libxlsx` | XLSX, XLTX, XLSM, XLTM | yes | XLSX, XLTX, XLSM |
| `libods` | ODS, OTS | yes | yes |
| `libcsv` | CSV, TSV | yes | yes |
| `libxls` | XLS, XLT of Excel 97 to 2003 | yes | no, saving makes an XLSX or ODS file |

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
| Pivot tables, pictures, combined charts | stay in the file | no | no |

A chart that nobody changed goes back into an XLSX file as it was. After a change it has what
`libsheet::chart` knows, the rest is named as a loss.

XLS files of Excel 95 and older and files with a password are refused with their own error. LibreOffice
stores 0 or an empty text in XLS files for results that it has not calculated, so its files are
calculated again when they are opened.

Not supported: XLSB, writing XLS, Numbers.
