# libopc: packages of office files

DOCX, XLSX, ODT and ODS files are ZIP files with XML parts. `libs/libopc` reads
and writes these packages and their XML. It knows nothing about text or tables;
the libraries of the formats are built on it.

## Reading

```rust
let package = Package::open(bytes, &Limits::default())?;
let main = package.related("", "officeDocument")?.ok_or(Error::Missing)?;
let part = package.read(&main)?;
let text = xml::decode(&part)?;
let mut reader = xml::Reader::new(&text, NAMES);
```

- `Limits` holds the largest part, the largest sum and the number of parts. Stated
  sizes are checked in `open`; a part that unpacks to more than it stated is refused.
- `related` and `relationships` follow the links of Office Open XML. `kind` is the
  last word of the type and the same for the Transitional and the Strict variant.
- `mimetype`, `version` and `content_type("/")` describe an OpenDocument file.
- `Error::NotAPackage` for a DOCX or XLSX file often means a password: Office puts
  such files into an old container.

## XML

`xml::Reader` returns one event after the other and never builds a tree, so a sheet
with 100 MB of XML needs no more than its text. The caller lists the namespaces with
short names. `tag.key()` is `("w", "p")` whatever prefix the file uses.

`skip`, `text` and `capture` work on the element that was just started. `capture`
returns XML that a program does not understand, with all namespaces it needs;
`xml::Writer::raw` puts it back when the file is saved. Entities of a DTD are not
followed, elements may be 512 deep.

## Writing

`Builder::opc()` or `Builder::odf(mimetype, version)`, then `add` for new parts and
`relate` for links between them. `keep` takes over a part of the old file unchanged
together with everything it links to, for example macros, which anyOS never runs but
must not lose. For OpenDocument, `version` must equal `office:version` of the parts.

## Tests

`cargo test --target x86_64-unknown-linux-gnu -p libopc` includes broken files. The
example `parts` lists a real file and writes it once more:
`cargo run --target x86_64-unknown-linux-gnu -p libopc --example parts -- FILE COPY`
