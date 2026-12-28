# Clipboard probes for WXE

Run `bash tests/compat/build-clipboard-data.sh OUTPUT` after building the host
tool `anyelf` (or set `ANYELF` to the tool on the shared base). Put the three
outputs in `/System/bin` on a disposable offline VM overlay. These probes
**replace the clipboard**. Use a fresh guest without shared clipboard access,
real files or accounts. Record the base commit and guest version.

Run each command as a separate process. Use `wxe run /System/bin/clip32.exe MODE`
or `wxe run /System/bin/clip64.exe MODE` for Windows and `clipnative MODE` for
anyOS. A writer (`p`) reads its item back before exiting. A reader (`g`) never
sets the clipboard. Exit 0 means the requested check matched. Check the writer
first and discard any run where a control failed.

| Case | Preparation | Writer | Reader |
|---|---|---|---|
| Native text to Windows | Native pfiles | Native ptext | Windows gtext |
| Windows text to native | Native pfiles | Windows ptext | Native gtext |
| Native URI list to Windows | Native ptext | Native pfiles | Windows gfiles |
| Windows file list to native | Native ptext | Windows pfiles | Native gfiles |
| Windows file list between processes | Native ptext | Windows pfiles | Windows gfiles |
| Windows bitmap between processes | Native ptext | Windows pdib | Windows gdib |

Repeat for both Windows widths, including 32 → 64 and 64 → 32. After each
preparation, check the earlier format is unavailable to the reader before
publishing it again, so stale data cannot pass. For the bitmap, also run
`clipnative gtext` after the writer exits. A match means the previous text
is still present. A mismatch alone does not demonstrate image transfer.
There is no native image format specified by these probes.

The bitmap is a 2 × 2 uncompressed 24-bit DIB with padded rows. The file
list contains two synthetic paths, including a space and a non-ASCII letter.
The native comparison uses the corresponding percent-encoded file URIs on
the default WXE drive C with CRLF endings. It checks this exact representation,
not file access. No files need to exist.

Windows exits 1–2 indicate bad arguments or window creation failure, 10–13
a publication error, 20 an unavailable format, 21–24 an open, handle, size
or lock error, 25 different bytes and 26 a close error. Native exits 1–2
indicate bad arguments or connection failure, 20 no data or timeout, 21
another format and 25 different bytes. Neither peer prints clipboard contents.
