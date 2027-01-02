# PowerPoint presentations

`libpptx` converts PresentationML packages to and from `libslides::Deck`.
It uses `libopc` for part names, relationships, ZIP limits and XML. No file
outside the package is read. It does not execute macros.

## Saving

Keep the `Origin` returned by `read(&bytes)` with its deck. If
`origin.unchanged(&deck)`, `write(&deck, Some(&origin))` returns the exact
original bytes, including unknown parts. Check `origin.has_macros()` before
choosing the extension. Never rename a macro-enabled file to PPTX.

For edits and for exports without an origin, show `losses(&deck)` **before**
writing. Give the user a way to cancel or save a separate copy. The writer
rebuilds the package. Imported decks carry a conservative warning about
formatting and embedded objects, except files that come out byte for byte the same
when they are written again, such as our own. A rebuilt file omits macros,
text-run links, unsupported animations, custom extensions and unsupported objects such as
tables and charts. Unsupported fields keep their visible text. Arc commands
and custom geometry formulas can cause an entire subpath to be omitted.
Picture bullets, marker sizes, custom numbering, complex effects, paragraph formatting and
some theme transforms can change. Keep the original file on any write error.
The writer checks that the reader accepts the new bytes before returning them.

## Scope

- Slide sequence follows the presentation relationships. Shapes retain their
  order, positions in EMU, rotation, flips, named outlines and adjustments.
- Multiple masters, layouts, theme colours and fonts, inherited placeholders,
  paragraph levels, text runs, speaker notes, hidden slides, lines, solid fills,
  gradients, pictures and image backgrounds are represented.
- Paragraphs and levels retain character bullets, decimal numbering, upper
  and lower case letters and Roman numerals, marker fonts and colours. Explicit
  indents override the list defaults. An explicit no-bullet overrides inheritance.
- Groups preserve child coordinates, nesting up to 16 groups deep, slide-local
  shape IDs unique across the tree, picture relationships and external shape
  hyperlinks. Links are stored as data and never followed by the library.
- Outer shadows and explicit shadow suppression, dash patterns, end markers,
  line and cubic paths, slide numbers and date fields round-trip. Quadratic
  paths convert to cubic curves. Gradient strokes use the first stop.
- Slide transitions include fade through black or directly, push, wipe,
  cover, pull and outward zoom. Click and timed advance are independent.
  The exact duration in milliseconds accompanies a legacy speed class.
  Without an exact duration, fast, medium and slow map to 500, 1000 and
  2000 milliseconds respectively.
- Entrance and exit effects include appear/disappear, fade, fly, wipe and
  zoom. Builds retain order, start mode, delay and duration. Targets follow
  renumbered shapes. Unsupported effects and triggers produce warnings.
- Embedded PNG, JPEG, GIF, BMP, EMF and WMF data pass through without rendering.
  The output only includes referenced media. An unsupported image format in
  use fails the export.
- Limits include 32 MiB per part, 256 MiB for the package and unpacked contents
  separately, 20,000 parts, 10,000 slides and 10,000 shapes per sheet. Each slide can
  have up to 10,000 builds.

## Host checks

Run `cargo +stable test --offline --target x86_64-unknown-linux-gnu -p libpptx`.
The optional `interoperability` test reads a synthetic file from `PPTX_INPUT`
and writes a new package to a distinct scratch path in `PPTX_OUTPUT`. Select it
with `interoperability -- --ignored`. It deliberately omits the origin so the
writer must reconstruct the presentation. Open the output in a second reader.
Two synthetic Impress presentations with opposite slide order retained Unicode
text, notes, slide size, shape colour and PNG pixels. Positions and dimensions
were within 0.01 mm. These checks cover file exchange on the host. A guest
editor session and Microsoft PowerPoint rendering need separate checks.


Use `tools/slides-sample` to compare the rendered templates before and after
a rebuild. The six template sheets matched byte for byte in the host renderer.
The separate shape gallery had no channel differences above the sample
threshold of 24. This compares the two renders within the same engine.
