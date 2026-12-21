# Everyday Debian applications in LXE

[App compatibility](../app-compatibility.md) · [LXE setup](README.md) · [Run a desktop app](cli.md#desktop-applications-in-finder)

Tested on 21 December 2026 using the x86-64 LXE image at `56a54035ddea`,
Debian 12 Bookworm, two KVM vCPUs, 6 GiB RAM and standard VGA at 1024 × 768.
Each group used a separate writable overlay. The tests installed packages
through LXE APT, restarted anyOS and launched apps with `lxe gui` as the
unprivileged Linux user. No account or real user files were required.

We selected applications from the [Debian Popularity Contest](https://popcon.debian.org/)
that lacked a workflow in our compatibility table. Votes are reports of
regular use in the [package ranking](https://popcon.debian.org/by_vote)
retrieved on the test date. They help prioritize tests and do not measure
usage on anyOS.

## Verified runs

Each package counts once. ✓ means the named check passed, ✗ records a
reproduced failure and ? means that check is still inconclusive. The task
column applies only to the workflow described. A separate exit warning
does not invalidate a verified save or extraction.

| No. | Application package | Votes | Debian version | Install | Window | Task | Evidence and limitations |
| ---: | --- | ---: | --- | :---: | :---: | :---: | --- |
| 1 | mousepad | 5,336 | 0.5.10-2 | ✓ | ✓ | ✓ | Created a 20-byte file and reopened the edited copy with both lines visible. On one of two exits the client returned 0 but the launcher reported a closed display and returned 1. |
| 2 | geany | 2,033 | 1.38-1+b1 | ✓ | ✓ | ✓ | Read the Mousepad file, appended a line, saved and exited. Toolbar icons, tab and status messages were visible. |
| 3 | xarchiver | 4,583 | 1:0.5.4.20-2 | ✓ | ✓ | ✓ | Extracted a 32-byte TAR member using Ctrl+E. Its SHA-256 matched the input. The date column extended beyond the initial window. |
| 4 | evince | 23,003 | 43.1-2+deb12u1 | ✓ | ✓ | ✓ | Used Page Down and Page Up. Saw red, blue and red markers with the expected page numbers. |
| 5 | atril | 10,433 | 1.26.0-2+deb12u4 | ✓ | ✓ | ✓ | Ctrl+End and Ctrl+Home showed the correct PDF page labels and markers. |
| 6 | eog | 6,382 | 43.2-1 | ✓ | ✓ | ✓ | Right and Left switched blue → red → blue with 57,344 marker pixels per frame. The launcher reported a closed display on exit. |
| 7 | ristretto | 3,747 | 0.12.4-1 | ✓ | ✓ | ✓ | After dismissing two missing thumbnail service prompts, Left and Right switched red → blue → red. Main images rendered, thumbnails were missing. |
| 8 | file-roller | 20,061 | 43.0-1 | ✓ | ✓ | ✓ | Opened a read-only TAR, chose Ctrl+E and extracted four files to /tmp. All sizes matched and three unchanged files matched host SHA-256. The Dock showed a placeholder icon. |
| 9 | gedit | 5,483 | 44.2-1 | ✓ | ✓ | ✓ | Saved and reopened übung, confirmed by cat. Another input sequence triggered an unsupported X11 Bell request and closed the app. The Dock overlapped the bottom status bar. |

## Candidates awaiting verification

A package in this queue has no verified workflow yet. APT may already
have downloaded it during a group install.

| No. | Application package | Votes | Planned check |
| ---: | --- | ---: | --- |
| 10 | pluma | 2,178 | Save and reopen a text document |
| 11 | featherpad | 1,077 | Save and reopen a text document |
| 12 | scite | 145 | Save and reopen a text document |
| 13 | lxterminal | 1,689 | Run a command and verify its output |
| 14 | xterm | 10,405 | Run a command and verify its output |
| 15 | sakura | 188 | Run a command and verify its output |
| 16 | xfce4-terminal | 12,428 | Run a command and verify its output |
| 17 | galculator | 1,081 | Evaluate an expression and verify the result |
| 18 | mate-calc | 1,287 | Evaluate an expression and verify the result |
| 19 | speedcrunch | 198 | Evaluate an expression and verify the result |
| 20 | qalculate-gtk | 412 | Evaluate an expression and verify the result |
| 21 | gpicview | 764 | Switch between two marked images |
| 22 | viewnior | 144 | Switch between two marked images |
| 23 | gthumb | 941 | Switch between two marked images |
| 24 | mupdf | 345 | Navigate a two-page PDF |
| 25 | xpdf | 637 | Navigate a two-page PDF |
| 26 | thunar | 20,373 | Browse and rename a test file |
| 27 | pcmanfm | 2,848 | Browse and rename a test file |
| 28 | caja | 5,637 | Browse and rename a test file |
| 29 | xfe | 116 | Browse and rename a test file |
| 30 | engrampa | 5,107 | Extract and verify a local archive |
| 31 | nedit | 123 | Save and reopen a text document |
| 32 | sxiv | 148 | Switch between two marked images |
| 33 | qiv | 143 | Switch between two marked images |
| 34 | geeqie | 879 | Switch between two marked images |
| 35 | lximage-qt | 621 | Switch between two marked images |
| 36 | qpdfview | 792 | Navigate a two-page PDF |
| 37 | zathura | 731 | Navigate a two-page PDF |
| 38 | qterminal | 2,197 | Run a command and verify its output |
| 39 | rxvt-unicode | 723 | Run a command and verify its output |
| 40 | mate-terminal | 3,475 | Run a command and verify its output |
| 41 | kcalc | 6,105 | Evaluate an expression and verify the result |
| 42 | meld | 1,546 | Compare two files and locate the changed line |
| 43 | diffuse | 79 | Compare two files and locate the changed line |
| 44 | gucharmap | 609 | Find and select a Unicode character |
| 45 | putty | 491 | Save and reopen a local connection profile |
| 46 | filezilla | 2,092 | Save and reopen a local connection profile |
| 47 | gnome-2048 | 747 | Make a move and verify the board changes |
| 48 | gnome-mines | 828 | Make a move and verify the board changes |
| 49 | gnome-sudoku | 802 | Make a move and verify the board changes |
| 50 | ghex | 207 | Inspect a file and find a byte sequence |

## Editors and archives

Install the three packages together. APT reported 117 new packages including
dependencies. The command took about 73 seconds including typing and the
package index download. This is a single observation for the entire group.

```sh
lxe apt install -y mousepad geany xarchiver
lxe ldconfig
```

1. On a fresh test system, run `lxe gui mousepad /tmp/sample.txt`. Type
   `hello from mousepad`, press Enter, Ctrl+S and Ctrl+Q.
2. Run `lxe gui geany /tmp/sample.txt`. Press Ctrl+End, type `geany saved`,
   press Enter, save and quit. Reopen in Mousepad to inspect both lines.
3. Close the editor. Create and open the archive with the commands below.
   In Xarchiver press Ctrl+E, leave the destination at `/tmp` and retain the
   full path. Confirm extraction and quit. The second `tmp` in the output
   path is the directory stored inside the archive.

```sh
lxe run --user /bin/tar -cf /tmp/test.tar /tmp/sample.txt
lxe gui xarchiver /tmp/test.tar
lxe run --user /usr/bin/sha256sum /tmp/sample.txt /tmp/tmp/sample.txt
```

Both files and an independently generated reference with LF endings had
SHA-256 `db5c117428c9eb88e0f9e39ec41745f80a5b6557de616a1cf8be9bf228106148`.

## Documents and images

The second installation loaded 327 new packages in about 151 seconds
including the command and index download. The guest used the two-page
[PDF fixture](../../tests/compat/windows_pdf.py) and the red and blue
[PPM fixtures](../../tests/compat/linux_gui.py). The TAR contained those
three files and a seven-byte text document used for the gedit check.

```sh
lxe apt install -y evince eog ristretto atril file-roller gedit
lxe ldconfig
```

Evince rendered 35,518 red pixels on page one, 35,534 blue pixels on
page two and the original red count after returning. Atril displayed
both full page labels and updated its page count. In Ristretto the image
area changed between 44,748 red and 44,748 blue pixels after dismissing
the thumbnail prompts.
