# libole: the container of DOC and XLS

`libs/libole` reads compound files after MS-CFB, a small file system in one file.
DOC, XLS and MSI use it, and Office puts DOCX and XLSX files with a password there
(then it has a stream `EncryptedPackage`).

```rust
let container = libole::Container::open(bytes)?;
for (path, size) in container.streams() { /* "WordDocument", "ObjectPool/_1/\u{1}Ole" */ }
let text = container.read("WordDocument")?;
```

It only reads. Chains that run in a circle, entries with two parents and streams
larger than the file are refused. Names do not differ by case.

`cargo test --target x86_64-unknown-linux-gnu -p libole` includes broken files. The
example `streams` lists a real file.
