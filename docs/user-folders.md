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

The account of the administrator lives in `/`, and the settings of its programs stay
there. Its six folders are in `/Users/root`. Its Linux programs run as user 59999, who
owns these six folders. `/Users/root` itself belongs to root, and others can only pass
through (0711). MXE keeps the settings of macOS programs of the administrator there, too.
