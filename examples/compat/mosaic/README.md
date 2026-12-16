# Mosaic

A pixel editor with a shared software renderer and two platform entry points.
The Linux binary uses XCB. The Windows binary is a PE32+ GUI application
using USER32, GDI32 and KERNEL32.

Build with `bash examples/compat/mosaic/build.sh`. This requires a C compiler,
static XCB, Xau and Xdmcp libraries, Clang, LLD and llvm-dlltool. The two
artifacts land in `build/mosaic/`. The integration test in
[tests/compat](../../../tests/compat/run.py) places them in the guest.

| Guest command | Saved file |
| --- | --- |
| `lxe gui /opt/mosaic` | `/tmp/mosaic.bmp` in the LXE rootfs |
| `wxe run /system/bin/mosaic.exe` | `C:\mosaic.bmp` in WXE |

Click a palette color or press Space to advance. Draw with the mouse.
P selects the pen, L a line, B a box, F flood fill and E the eraser.
U undoes the last edit, C clears the canvas and G toggles the grid.
S saves the BMP and Escape closes the window.
