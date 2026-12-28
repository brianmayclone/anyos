# uisys.dlib and the shared display settings

`uisys.dlib` contains the controls of the first anyOS versions. No program in
this repository draws with them any more, and the crate for calling them is
gone. New programs use [libanyui](libanyui/anyui-api.md).

The library stays in the system and is loaded at start:

- Its first page holds the display settings below. All programs share this page.
- Programs that were built for an older anyOS may still call its functions. The
  order of the function pointers in `libs/uisys/src/exports.rs` therefore must
  not change.

## Display settings

The page starts at `0x04000000`. Programs can only read it, which costs no
system call. The compositor changes a value with the system call `set_dll_u32`;
the kernel accepts only the five offsets from `0x0C` on.

| Offset | Content |
|---|---|
| `0x00` | Four letters that identify the library |
| `0x04` | Version |
| `0x08` | Number of functions |
| `0x0C` | Theme: 0 dark, 1 light |
| `0x10` | Font smoothing: 0 none, 1 greyscale, 2 subpixels |
| `0x14` | Scale of the display in percent, 100 to 300 |
| `0x18` | Space that menu bar and Dock take from the desktop, packed |
| `0x1C` | Bits 0 and 1: glass effect. Bit 2: reduced motion. Bits 16 to 31: time for a double click in milliseconds, 0 for the default |

Windows programs do not have this page. The kernel keeps copies of theme, scale
and insets for them, see `kernel/src/task/dll.rs`.
