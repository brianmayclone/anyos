#!/usr/bin/env bash
# Build the Win64 toolbar probe without a Windows SDK.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
imports() {
    local dll=$1
    shift
    {
        printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
        printf ' %s\n' "$@"
    } > "$work/$dll.def"
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
}
imports kernel32 GetModuleHandleA ExitProcess
imports user32 PeekMessageW SendMessageW CreateWindowExW CreateDialogIndirectParamW DestroyWindow
imports gdi32 CreateBitmap DeleteObject
imports comctl32 CreateStatusWindowW CreateToolbarEx ImageList_AddMasked ImageList_GetImageCount InitCommonControlsEx ImageList_Create ImageList_Destroy
# Two 1x1 BGR frames. No external codec or binary fixture.
python3 - "$work/sample.avi" <<'PYAVI'
import struct
import sys
from pathlib import Path

def chunk(tag, data):
    return tag + struct.pack("<I", len(data)) + data

header = struct.pack("<14I", 100000, 40, 0, 0, 2, 0, 1, 4, 1, 1, 0, 0, 0, 0)
stream = struct.pack("<4s4sIHH8I4h", b"vids", b"DIB ", 0, 0, 0, 0, 1, 10, 0, 2, 4, 0, 0, 0, 0, 1, 1)
bitmap = struct.pack("<IiiHH6I", 40, 1, 1, 1, 24, 0, 4, 0, 0, 0, 0)
frames = chunk(b"00db", bytes([0, 0, 255, 0])) + chunk(b"00db", bytes([0, 255, 0, 0]))
video = chunk(b"LIST", b"strl" + chunk(b"strh", stream) + chunk(b"strf", bitmap))
hdrl = chunk(b"LIST", b"hdrl" + chunk(b"avih", header) + video)
Path(sys.argv[1]).write_bytes(chunk(b"RIFF", b"AVI " + hdrl + chunk(b"LIST", b"movi" + frames)))
PYAVI
printf '37 AVI "%s/sample.avi"\n' "$work" > "$work/clip.rc"
llvm-rc /fo "$work/clip.res" "$work/clip.rc"
clang --target=x86_64-pc-windows-msvc -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_toolbar.c" -o "$work/test.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/test.obj" "$work/clip.res" "$work"/*.lib
