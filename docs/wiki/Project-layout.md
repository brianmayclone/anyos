# Project layout

| Folder | What is in it |
| --- | --- |
| [`kernel`](../../kernel) | The kernel, in Rust and some assembly |
| [`drivers`](../../drivers) | Device drivers |
| [`bootloader`](../../bootloader) | Start by BIOS and UEFI |
| [`system`](../../system) | Desktop, Finder, Settings, services, `init` |
| [`apps`](../../apps) | Programs with windows |
| [`bin`](../../bin) | Programs for the command line |
| [`libs`](../../libs) | Shared libraries |
| [`sysroot`](../../sysroot) | Files copied into the system as they are |
| [`tests`](../../tests) | Tests on the build computer and in virtual machines |
| [`tools`](../../tools) | Programs for the build computer |
| [`scripts`](../../scripts) | Building, starting, testing |
| [`cmake`](../../cmake) | Rules of the build. New programs are registered in `UserPrograms.cmake`. |
| [`examples`](../../examples) | Small examples |
| [`docs`](..) | Guides and reference |
| [`third_party`](../../third_party) | Code of others, with its licenses |

## Where does new code go?

- Two programs need it: `libs`.
- It belongs to one device: `drivers`.
- It has a window: `apps`. It is a command: `bin`.
- Only the kernel can do it: `kernel`.

[The rules in detail](../architecture.md#where-does-new-code-go) ·
[Where the layers for Linux, Windows, Android and macOS are](../architecture.md#where-is-what)

## Where things end up in anyOS

| Path | Content |
| --- | --- |
| `/Applications` | Programs with windows, each a folder `Name.app` |
| `/System/bin` | Commands |
| `/System/etc` | Configuration |
| `/System/logs` | Logs |
| `/Users` | Files of the users |

## Which language?

Almost everything is Rust without the standard library. The crate `anyos_std` takes its
place. Parts of the layers for programs from other systems are written in C.

Next: [How anyOS works](How-anyOS-works.md)
