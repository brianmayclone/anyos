# Programs from other systems

First look into the [compatibility list](../app-compatibility.md). It has two marks for
each program: whether it can be installed, and whether a real task worked.

## Linux (release candidate)

- Easiest: the page **Debian** in the [App Store](App-Store.md).
- Or double-click a download in Finder. anyOS asks first, then it installs a **.deb**
  package with everything it needs, or starts an **AppImage**.
- In Terminal: `lxe apt install PACKAGE`

**.rpm** packages and programs for other processors cannot be used. A window says why.

Installed programs appear in **Applications**. You can copy text between Linux programs
and anyOS. Pictures and texts over 64 KB stay within Linux. Finder cannot open documents
with Linux programs yet. [More about the clipboard](../lxe/cli.md#clipboard)

[List](../app-compatibility.md#linux-apps) · [Guide](../lxe/README.md)

## Windows (beta)

- Double-click an **.exe** file in Finder to start it. No setup is needed first.
- Double-click an **.msi** file, check the target and choose **Install**.
- Afterwards, the file types of an installed program appear in **Open With**. Your own
  choice for a file type stays.
- In Terminal: `wxe run tool.exe`. It ends with the exit code of the program and works with
  `<` and `>`, so you can use it in scripts. [Commands](../wxe/cli.md#wxe-run)

Get programs only from their makers. You need your own license.
[List](../app-compatibility.md#windows-apps) · [Guide](../wxe/README.md)

## Android (beta)

> **Android apps cannot be installed yet in the published versions of anyOS.** They lack
> the Android system files. Only the game Orbit is included. The steps below work only with an image that
> [you build yourself](../building.md). [Details](../axe/README.md#published-versions)

- Easiest: the page **Android** in the App Store.
- Or double-click an **.apk**, **.apks**, **.apkm** or **.xapk** file in Finder.

Programs that need Google services may not work.
[List](../app-compatibility.md#android-apps) · [Guide](../axe/README.md)

## macOS (beta)

- Easiest: the page **macOS** in the App Store.
- Or double-click a **.dmg** or **.pkg** file, or an unpacked Mac app.
- Afterwards, documents of the app open with a double click too.
- Since anyOS 0.6, a program with translations appears in the language of the desktop.

New in the App Store are Shotcut, LosslessCut, MarkText, Joplin, QOwnNotes, VSCodium,
draw.io and OBS Studio. Their details say what was tested and what does not work.
VSCodium needs 8 GB of memory.

Programs for Apple silicon and for Intel Macs can run. Many programs do not start yet.
[List](../app-compatibility.md#macos-apps) · [Guide](../mxe/README.md)

## Commands of anyOS in these programs

A program for Linux, Windows or macOS can use the commands of anyOS as well: put `aos`
in front, for example `aos sysinfo`. The desktop asks once whether the program may do
that. The command has your rights, never more. [More about aos](../aos.md)

## It does not work?

[Report the result](Report-a-problem.md). Results of programs that fail help, too.
