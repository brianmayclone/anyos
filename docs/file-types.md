# File types and the programs that open them

Every double click in anyOS takes the same way: the library `libs/libopen`.
The Finder, the desktop, the search, Surf and the command `open` use it. The
associations are stored in [confd](confd.md). No application has a table of
its own.

## What a program can open

A program names its types in the `Info.conf` of its own bundle, in one line:

```
opens=.bmp=image/bmp .dib=image/bmp .png=image/png image/x-portable-pixmap
```

The entries are separated by spaces. Each one is an ending, a MIME type, or an
ending with its MIME type. Case does not matter. Unknown or broken entries are
skipped. Two forms are special:

- `.rtfd/` or `.rtfd/=text/rtfd` names a document that is a folder. Without the
  slash a folder stays a folder.
- `*` stands for a program that takes every file. It is offered behind the
  programs that name the type and never opens a file without a question.

A browser names `x-scheme-handler/http` and `x-scheme-handler/https`, another
program its own scheme, such as `x-scheme-handler/claude`. See
[Web addresses](#web-addresses).

The list may have up to 16 KiB, the whole `Info.conf` up to 32 KiB.

| Layer | Source of the entries |
|---|---|
| WXE | extensions, ProgIDs and `RegisteredApplications` of the Windows registry |
| MXE | `CFBundleDocumentTypes` and UTIs of `Info.plist` |
| LXE | `MimeType=` of the `.desktop` file and shared-mime-info |
| AXE | intent filters of the manifest |
| own programs | written by hand in `Info.conf` |

After an installation, after a change and after a removal, the installer calls

```rust
libopen::registry::refresh("/Users/anna/Applications/Paint.app");
```

or runs `/System/bin/open --refresh BUNDLE`. confd then reads the bundle itself and stores or removes the record. A program
therefore cannot name another program: only who may write a bundle decides what
that bundle opens. The call shows nothing and takes a few milliseconds, also from a
running program. A bundle in `/Applications` counts for everybody, a bundle in
`/Users/NAME/Applications` only for this user, and only this user can have it
read. Links and paths with `..` are refused. The folder `/Applications` is read at
every start of the computer, the `Applications` folder of a user after signing
in. The path of a whole `Applications` folder reads everything in it again, at
most every five seconds for each user.

## Records in confd

| Path | Value | Written by |
|---|---|---|
| `system/files/programs/<key>/app` | full path of the bundle | confd |
| `system/files/programs/<key>/name` | name for people | confd |
| `system/files/programs/<key>/opens` | the entries from `Info.conf` | confd |
| `user/files/programs/<key>/…` | the same for programs of one user | confd |
| `system/files/defaults/ext/<ending>` | path of the program that opens the type | confd at first, then administrators |
| `system/files/defaults/mime/<type>/<subtype>` | the same for a MIME type | administrators |
| `user/files/defaults/ext/<ending>` | the choice of the user | the user, in the Finder or in Settings |
| `user/files/defaults/mime/<type>/<subtype>` | the same for a MIME type | the user |

A `+` is allowed in paths, for types such as `image/svg+xml`. `<key>` is computed from the path of the bundle. confd refuses all other writes
to `files/programs`, also those of administrators. A default that an
administrator set is never replaced by confd.

## Which program opens a file

1. the choice of the user for the ending, then for the MIME type
2. the default of the system for the ending, then for the MIME type
3. the only program that names the type
4. otherwise the user is asked, programs that can open the type come first

A program that no longer exists is skipped. An installation only adds a program
to the list. It never changes a default.

Installers and programs of other systems go to their layer by default: `.exe`,
`.msi`, `.msix`, `.appx` and `.lnk` to WXE, `.dmg`, `.pkg` and macOS bundles to MXE,
`.deb`, `.rpm`, AppImage and Linux programs without an ending to LXE, `.apk`,
`.apks`, `.apkm` and `.xapk` to AXE. These defaults are fixed, also for users. So
no program can put itself between a download and its installation.

The ending of the name decides before a MIME type that came with the file. The
type `application/octet-stream` says nothing and is ignored.

## How a program gets the file

The bundle is started with one argument, the full path of the file, exactly as
it is. Spaces and umlauts are neither quoted nor escaped:

```
"/Applications/Paint.app" /Users/anna/Downloads/Mein Bild für Oma.bmp
```

`process::args` returns what follows the first word, so everything from the
first `/` to the end is the path. The starter of a layer hands it on to the
program in the notation of that system. The layers take installers the same
way: `/System/bin/wxe`, `mxe`, `lxe` and `axe` with one full path.

The starter of a Linux program writes the path like an address
(`anyos-file:/Users/anna/Mein%20Bild.png`), because the arguments of Linux programs are
divided at their spaces. `lxe-user` turns it back into the real name and puts it where the
`.desktop` file has `%f`, `%F`, `%u` or `%U`. An entry without such a place opens no files. A
browser that already runs gets the file in its window. Linux programs see the files below
`/Users` of their own account and their own system. For a file elsewhere, such as on a USB
drive, a window asks the user to copy it.

## Web addresses

Links from programs open in the browser that the user chose under **Settings →
File Types → Web browser**. Without a choice this is Surf. The choice is stored
as `user/files/defaults/mime/x-scheme-handler/https`.

```rust
libopen::web::open(url) -> Opened           // the browser of the user, or the program for another scheme
libopen::web::open_in(app, url) -> Opened   // this browser
libopen::web::browsers()                    // Surf first
libopen::web::default_browser()
libopen::web::set_default_browser(app)
```

In Terminal, `open https://example.org` is enough.
Programs that are not written in Rust run `/System/bin/open --address URL`. An
address may have 3000 characters. Characters that could end an argument are
written as `%XX`, control characters are refused, and `open` never prints it.

Linux programs reach the browser through `xdg-open` and through the default
applications of the desktop. Both end in `/usr/local/bin/xdg-open` of anyOS, which
asks `lxegui` over the display of the program. Only `http` and `https` go this
way, at most one page per second. A Linux program that already runs gets the
address on its own display. So Firefox opens a tab instead of refusing to start twice.

Known limit: there is no choice for other schemes such as `claude://`. If several
programs name the same scheme, the first one found gets the address.

## The library

```rust
libopen::open(path) -> Opened            // without windows
libopen::open_as(path, "image/png")      // with a MIME type
libopen::ui::open(path) -> Opened        // with questions and messages
libopen::registry::programs_for(ending, mime)  // for "Open With"
libopen::registry::set_default(ending, app)  // "Always open with"
libopen::registry::reset_default(ending)     // back to the default of the system
libopen::registry::file_types()              // for Settings, "File Types"
libopen::registry::refresh(bundle)       // after installing or removing
```

`Opened` says what is left to do: nothing, show a folder, or let the user choose
a program. All other programs run

```
/System/bin/open --choose --type image/png /Users/anna/Downloads/Bild 1
```

It shows messages and questions in the Finder. `--type` is optional and passes on
the MIME type that a server sent. The path is the rest of the line as it is. The
caller detaches the process with `process::detach`, because it would end together
with the caller otherwise.

## The folders of a user

`anyos_std::user_dirs::ensure()` creates Desktop, Documents, Downloads, Music, Pictures
and Videos in the folder of the current user if they are missing. All layers share
them, see [The folders of a user](user-folders.md). Only the user can read them. The desktop
calls it after signing in and about every 18 seconds, the Finder at its start and
the file dialog when it opens. Existing folders stay as they are.
