# anyCal: plan

anyCal is the spreadsheet of anyOffice, next to [anyPage](https://github.com/brianmayclone/anyos/issues/3108).
It calculates, sorts, filters and draws charts. It looks calm: the sheet in the middle, one
bar on top, an inspector on the right that follows the selection, the sheets below.

This plan says what is built and in which order. What works is listed in
`docs/anycal.md` as soon as there is something to list. Nothing here is a promise.

**A wrong number is worse than a missing function.** That decides every doubt below.

## Libraries

Each one is `no_std` with `alloc`, has no unsafe code and is tested on the host.

| Library | Task | Knows |
| --- | --- | --- |
| `libnumfmt` | Number formats such as `#,##0.00`, dates, input as people type it, by language | nothing |
| `libsheet` | Workbook, cells, formulas, recalculation, changes with undo | `libnumfmt`, `libm`; no file format, no window |
| `libchart` | Charts as a model, drawn as commands | the commands of `libpdfwrite` |
| `libopc` | ZIP packages and XML with limits, shared with anyPage | `libzip` |
| `libxlsx` | XLSX and XLTX, read and write | `libsheet`, `libopc` |
| `libcsv` | CSV and TSV, read and write | `libsheet` |
| `libods` | ODS, read and write | `libsheet`, `libopc` |
| `libole` | Containers of old Office files, shared with anyPage | nothing |
| `libxls` | XLS and XLT, read only | `libsheet`, `libole` |
| `libiwork` | Packages of Numbers and Pages, shared with anyPage | `libzip` |

`apps/anycal` connects them: menus, inspector, files. The view of a sheet is a control of
libanyui, because anyPage shows the same view when a table in a document is edited.

### Decisions in `libsheet`

- **Cells** are kept by row, only those that hold something. An empty sheet has 1,048,576
  rows and 16,384 columns and needs no memory for them.
- **Formulas** are kept as a tree and written in the language of the user. Files always get the
  English form. References know whether they are fixed (`$A$1`) and follow inserted and deleted
  rows.
- **Recalculation** touches only what depends on a change. A cell that needs another one waits for
  it on a list, not on the stack, so a chain of a million cells works. A circle is an error.
- **Numbers** are 64 bit floating point like in Excel, shown with at most 15 digits. A sum whose
  result is nothing but rounding noise becomes 0, as in Excel and LibreOffice.
- **Dates** are days since 1899-12-30, with the 1904 system of old Mac files. The 29 February
  1900 that Excel invents is accepted from files and named as a difference.
- **What we do not know** stays. An unknown function shows the stored value with a mark, is not
  calculated and goes back into the file. Parts of a file that anyCal cannot show are kept, macros
  as well. They are never run. If the chosen format cannot hold something, anyCal says so
  before saving.

## Tests of the results

- Each function has a list of formulas. A script lets LibreOffice calculate the same list and
  writes the results into a file of the repository, so tests need no LibreOffice.
- Where LibreOffice and Excel differ, Excel decides, if it can be checked in the local test
  machine. Each known difference goes into `docs/anycal.md`.
- Files made by anyCal are opened in LibreOffice and compared cell by cell, and the other way.

## Stages

Each is finished, reviewed and on `main` before the next one begins.

1. **Calculate.** The core, German and English input, a view for very large sheets, several
   sheets, formats, undo, XLSX, CSV.
2. **Evaluate.** Sorting, filters, frozen rows, conditional formats, named ranges, validation,
   about 200 functions, charts, ODS, printing, PDF.
3. **Everyday files.** Pivot tables, XLS, templates, array formulas, comments, sheet protection.
4. **Free sheets.** Numbers files, several tables on one sheet.

### Order within stage 1

1. `libnumfmt`: formats, dates, input
2. `libsheet`: cells, formulas, recalculation, the first functions with their comparison
3. Changes with undo, inserting and deleting rows and columns, copying with references
4. `libcsv`, then `libxlsx` on top of `libopc`
5. The view in libanyui, then `apps/anycal` with bar and inspector

## Files of others

- Every reader has limits for size, depth and count, and an own test with damaged files.
- Nothing is loaded from the network, also not by functions such as `WEBSERVICE`.
- The code follows ECMA-376, OASIS OpenDocument with OpenFormula and MS-XLS. No code of
  GPL or LGPL programs. LibreOffice is only run to compare results.
- For Numbers files there is no official description. The program says what it left out.
- Examples for tests are made by us. No foreign documents in the repository.
