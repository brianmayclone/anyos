# Packages for anyOS (`.anypkg`)

A package is one file with one application, signed by its publisher. Opening it
in the Finder shows who made it and installs it into `/Applications`.

Status: the format, the installer `anypkg` and the tool `anypkg-make` exist.
The system does not contain a list of publishers yet, so it refuses every
package. The App Store and `apkg` still use their own archives.

## What a package can do

- It installs one application, `/Applications/NAME.app`. Nothing else.
- It has no scripts. Services, drivers and shared libraries are not possible.
- It holds files and folders, no links. Paths stay inside the application, and
  two names that differ only in upper and lower case are refused.
- Limits: 20,000 files, 8 GB unpacked, 150 bytes per path.

## Making one

```sh
cd libs/libanypkg
cargo +stable build --release --features host --target x86_64-unknown-linux-gnu --bin anypkg-make
anypkg-make key my.key
anypkg-make build Paint.app my.key Paint.anypkg --publisher Example --system 0.5
anypkg-make show Paint.anypkg
```

ID, name, version and rights come from `Info.conf` (see
[applications.md](applications.md)). The ID has small letters, digits, hyphens
and at least one dot. A version has up to four numbers. `--publisher` is the
name in the list of publishers, `--system` the oldest version of anyOS that the
application runs on. The same folder and key always give the same file. Keep the
key file secret and out of the repository.

## Who may publish

`/System/etc/packages/roots` has the public root keys, one per line.
`/System/etc/packages/publishers` is the list they sign:

```text
anypkg-publishers 1
serial 7
publisher KEY org.example.*,org.example-tools.paint - Example
blocked KEY
minimum org.example.paint 1.3
```

| Line | Meaning |
|---|---|
| `publisher` | Key, IDs it may use, special rights or `-`, and the name |
| `blocked` | Packages with this key are refused |
| `minimum` | Older versions of this application are refused |

A publisher can have several lines, so a new key works beside the old one.
`anypkg-make publishers LIST ROOTKEY OUT` signs the list. The rights `all`,
`device`, `system`, `compositor`, `debug`, `hypervisor` and `manage_perms` need
an entry in the list. Users are asked for all other rights when they open the
application, as usual.

`scripts/package_keys.sh FOLDER...` makes the keys of the anyOS project once: two
root keys, the key for its packages and the first list. The secret part is saved
only in encrypted form, in every folder that is named. Only the two public files
belong into the repository.

## Installing

1. The whole package is read and checked: signature, publisher, processor,
   version of anyOS, every file, and that `Info.conf` says the same as the
   signed description. Nothing was written so far.
2. After the approval of an administrator, the application is written under a
   hidden name and read back.
3. The old version steps aside and the new one takes its place. If anything
   fails, the old version stays.

After a power failure `init` removes what is incomplete and brings the old
version back if the new one was not in place yet. An application is replaced
only by a package with the same ID and publisher, and never by an older version.
The signed description stays in the application as `.package`.

```text
anypkg install FILE
anypkg info FILE
anypkg remove APPLICATION
```

## Format

All numbers are little-endian.

| Bytes | Content |
|---|---|
| 8 | `ANYPKG1\n` |
| 4 | Length of the description |
| 8 | Length of the content |
| … | Description as text, see `libs/libanypkg/src/manifest.rs` |
| 32 | Public key of the publisher |
| 64 | Ed25519 signature of everything before the key |
| … | Content |

The description lists every folder and file with size and SHA-256. The content
is all files one after another, cut into blocks of 1 MiB. Before each block
stands its length in 4 bytes, with the highest bit set if the block is not
compressed. Compression is DEFLATE.

## Tests

```sh
cd libs/libanypkg
cargo +stable test --release --features host --target x86_64-unknown-linux-gnu
```

They change every byte of a package, try harmful paths and descriptions, and
interrupt an installation at every step.
