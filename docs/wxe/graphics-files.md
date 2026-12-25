# GDI+, metafiles and embedded fonts

[WXE Win32 UI](ui.md) · [DLL surface](dlls.md)

Office writes PDF files itself. Word records a page as an enhanced metafile
through GDI+, reads its records back and turns them into PDF. Everything on
this path is a general Windows interface, nothing here knows about Office.

## GDI+

The sources are in [win32/gdiplus](../../libs/libwxecore/win32/gdiplus), one
file for each area. They are built for PE32 and PE32+ unless noted.

| Area | Files |
|---|---|
| Paths, their outlines and iterators | `path.c`, `path_api.c`, `path_iterator.c`, `stroke.c` |
| Matrices and regions | `matrix.c`, `region.c`, `region_api.c`, `region_data.c` |
| Brushes and pens | `brush.c`, `gradient.c`, `blend.c`, `pen.c` |
| State, clip and containers | `state.c` |
| Images: drawing, formats, palettes, attributes | `image_draw.c`, `image_format.c`, `image_palette.c`, `attributes.c` |
| Metafiles, PE32+ only | `metafile.c`, `emfplus_record.c`, `emfplus_objects.c` |

Drawing goes to pixels in memory. While a metafile is recorded, the same calls
write EMF+ records, plain GDI records, or both, as the program asked for.

Not available: `GdipPlayMetafileRecord`, `GdipConvertToEmfPlus`, conversion to
WMF, drawing a metafile as an image, effects, and text as a path.

## Enhanced metafiles in GDI32

[win32/metafile](../../libs/libwxecore/win32/metafile) records, stores, plays
and enumerates EMF files for PE32+. A device context of a metafile answers
questions about its state like any other. Playback follows the mapping of the
target. Rotated or sheared transforms and WMF files are not supported.

## Embedded fonts

`t2embed.dll` writes the format of
[Embedded OpenType](https://www.w3.org/submissions/EOT/) with a whole font or
the characters that a program names, and reports the rights that the font
grants. `fontsub.dll` makes subsets of TrueType fonts. Loading an embedded font
is not supported and returns an error.

## Tests

```bash
tests/compat/build-pe-gdip-shapes.sh shapes64.exe shapes32.exe
CC=x86_64-w64-mingw32-gcc tests/compat/build-pe-metafile.sh metafile64.exe
CC=x86_64-w64-mingw32-gcc tests/compat/build-pe-gdi-drawing.sh drawing64.exe gdip64.exe
```

Run the programs with `wxe run` in the guest. They print each failed check and
exit with 0 if there is none.
