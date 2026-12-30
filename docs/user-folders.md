# The folders of a user

Desktop, Documents, Downloads, Music, Pictures and Videos exist once per account,
in `/Users/NAME`. Programs for Linux, Windows, macOS and Android see the same files
under the names they are used to. Nothing is copied or synchronised.

| Programs | Name of the downloads | Settings of programs |
| --- | --- | --- |
| anyOS | `/Users/NAME/Downloads` | `/Users/NAME` |
| Linux (LXE) | `/home/lxe-UID/Downloads` | `/home/lxe-UID` of the Linux base |
| Windows (WXE) | `C:\Users\NAME\Downloads`, also `C:\Users\Default\Downloads` | `C:\Users\NAME` on drive C |
| macOS (MXE) | `/Users/NAME/Downloads`, `~/Movies` is Videos | `/Users/NAME/Library` |
| Android (AXE) | `/sdcard/Download`, `DCIM` is Pictures/DCIM | storage of the app |

## One mapping

[`libs/libuserdirs`](../libs/libuserdirs) turns a name of an environment into the real
path and back. It only works on text and depends on nothing, so the kernel, `anyos_std`
and the layers use the same code. No layer has a table of its own.

A layer asks at its border, before rights are checked and before anything is cached.
The file system only knows the real name. Locks, open files and rights need no
exceptions that way.

In programs of anyOS, `anyos_std::user_dirs` has the functions: `home()` for the folder,
`account()` for the names in the layers, and `ensure()` creates what is missing.

## The administrator

The home folder of the administrator is `/Users/root`. Nothing personal is in `/`.
The six folders belong to user 59999, as whom the Linux programs of the administrator
run. `/Users/root` itself and everything else in it belongs to root, and others can only
pass through (0711). What programs create there without naming rights is for root alone.

Older versions had these folders and the settings directly in `/`. The first start of a
newer version moves them. Programs of the administrator can still use the old names of
the six folders, such as `/Documents/a.txt`: the kernel leads them to the new place as
long as there is no such folder in `/`. The old names appear in no list.

## Linux programs

The kernel changes the names in `kernel/src/syscall/linux/user_folders.rs`, where the
file system gets the name of a file. Programs keep `/home/lxe-UID/Downloads` in their
working directory, in `/proc` and in links, also if they open `/Users/NAME/Downloads`
or live in a sandbox. The rest of `/Users/NAME` keeps its name.

- `/Users` shows only the folder of the own account and `Shared`. Names with a dot in
  front and `Library` are left out, as settings of other programs can hold passwords.
- Programs of root, such as the scripts of packages, do not see `/Users`.
- The six folders cannot be removed or renamed (`EBUSY`).
- `/home/lxe-UID` keeps empty folders with these names, so that lists show them.
- Nothing in these folders goes into the caches of Linux names, because other programs
  change them.
- A Linux program that is started from one of these folders works in it, for example
  `cd Downloads` and `lxe run --user /usr/bin/unzip a.zip` in the terminal.
- `A.txt` and `a.txt` are one file there, as everywhere on the volume.

## Files of older versions

Older versions had separate folders for each kind of program. `init` moves what is in
them before services and login, see [`libs/libusermove`](../libs/libusermove). What lies
at an old place is moved at the next start, also after a power failure or a return to an
older version.

- Nothing is replaced. A taken name becomes `Name (Linux).txt`, or `(Windows)`,
  `(Android)`, `(Mac)`, `(System)`.
- The one Windows profile of all accounts is divided by the owner of each file. The
  folder of a program goes as a whole to the only account that has files in it. What
  setup programs made goes with it, or to the only account besides the administrator.
- Services and setup programs go on using the former profile. What they write there after
  it has been divided stays, `/System/var/windows-profiles-divided` says so.
- Documents of deleted accounts and of setup programs go to
  `/Users/root/From other accounts`.
- Files of an Android app go to a folder with its name. `apps/PACKAGE.files` in the store
  of the account tells the app where they are.
- What cannot be moved stays and is named in `/System/logs/user-files.log`.
  The desktop of an administrator tells about it once; a click opens the folder.
