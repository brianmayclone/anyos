# anyMail parser regression tests

Run production mail parsers on the host without anyOS libraries:

```sh
cargo +stable test --manifest-path apps/anymail/tests/host/Cargo.toml
```

The suite covers RFC 2047 whitespace, UTF-8 headers, MIME multipart bodies,
quoted-printable text, binary base64 attachments and truncated malformed input.
Sources are included directly from the application; no parser copies are used.
