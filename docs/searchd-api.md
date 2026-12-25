# Search for files

[Back to the documentation](README.md)

The quick search (Alt+R) finds programs and the files of the user, by name and by
content. `searchd` keeps the index for it.

| Part | Place |
| --- | --- |
| Program that keeps the index | `system/daemons/searchd`, `/System/bin/searchd` |
| Format, words and search | `libs/libsearch` |
| Quick search | `system/utilities/runner` |
| Index | `.search` in the home of the user |

## Who sees what

- `searchd` starts with the desktop, runs as the user who signed in and ends with the
  session. It reads what this user may read and nothing else.
- Root passes every check of the rights of a file. `searchd` therefore first gives up the
  rights of an administrator for good (`process::give_up_administrator`). The kernel then
  refuses it the folders of other users. If the kernel cannot do that, there is no index.
- The index is a private file. The folder `.search` has the mode `0700`. There is no
  service that answers questions, so nobody can ask for the files of others.
- A search opens the index of the user it runs as. It cannot name another user.
- Links are found by name, but never followed. Other drives and network folders are left
  out.
- The log has numbers only, no names of files.

The home of root is the whole drive. Of it only `Desktop`, `Documents`, `Downloads`,
`Movies`, `Music`, `Pictures`, `Public` and `Videos` are searched.

## What is found

| Files | Name | Content |
| --- | --- | --- |
| Text, source code, settings, CSV, mail (`.eml`), calendars | yes | yes |
| HTML, XML, SVG | yes | text between the tags |
| Word, Excel, PowerPoint, OpenDocument | yes | yes, up to 16 MB |
| PDF and older office files | yes | no |
| Pictures, music, films, all others | yes | no |

Of long texts the first 512 KB count. Names that start with a dot are left out, and so are
the inside of programs (`.app`), `node_modules`, `target`, `__pycache__`, `AppData` and
`drive_c`.

A folder with a file named `.noindex` or `CACHEDIR.TAG` is left out with all it holds.

Names come first: those that start with the text, then those that have all its words.
After them come files with words that start with the words of the text. Content needs at
least one word of three letters. Newer files come before older ones.

## Little work

- Lowest priority. After at most a few milliseconds of work comes a break five times as
  long. When the computer is busy, the work takes longer and the breaks grow with it.
- The first look comes 45 seconds after signing in, the next ones every five minutes or
  later: a look takes at most a twentieth of the time.
- A look compares size and time. Only new and changed files are read. If nothing has
  changed, nothing is written.
- New words take up to about 6 MB of memory, then they are written and the next part
  follows. Between two looks nothing is kept in memory.
- On battery with less than 40 percent it rests.

A new file is therefore found after a few minutes, not at once.

## Files in `.search`

| Name | Meaning |
| --- | --- |
| `index-N` | Finished index, the largest number counts. The one before stays for programs that still read it. |
| `new` | Index that is being written |
| `lock` | Only one session of a user writes |
| `reading` | Office file that is being read |
| `skipped` | Files that stopped the program once. Only their names are found. |

Deleting the folder is safe. The index is made again after the next sign-in.

## Format

An index has records of the files, their paths, the words with the numbers of their files
in blocks of 64 words, the first word of each block and a footer with checksums, see
`libs/libsearch/src/format.rs`. A search loads records, paths and first words and reads
only the blocks it needs. Every offset is checked, so a damaged file finds less but does
not stop a program.

`Builder` makes a new index out of the old one and the words of the changed files. The
words of the others are copied over block by block.

## Tests

```sh
cd libs/libsearch && cargo +stable test --target x86_64-unknown-linux-gnu
```
