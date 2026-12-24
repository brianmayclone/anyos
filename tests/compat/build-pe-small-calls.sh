#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-small-calls.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# A bitmap of two by one pixels, blue and red
printf 'BM\x3e\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\2\0\0\0\1\0\0\0\1\0\x18\0\0\0\0\0\x8\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\xff\0\0\0\0\xff\0\0' >"$work/two.bmp"
printf '5 BITMAP "%s"\n' "$work/two.bmp" >"$work/test.rc"
llvm-rc /fo "$work/test.res" "$work/test.rc"
build() { # machine target arch out
    local libs=()
    while read -r dll names; do
        [[ $1 == x64 ]] && names=$(sed 's/@[0-9]*//g' <<<"$names")
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $names >"$work/$dll.def"
        llvm-dlltool -m "$3" -k -d "$work/$dll.def" -l "$work/$dll.lib"
        libs+=("$work/$dll.lib")
    done <<'L'
kernel32 ExitProcess@4 GetLastError@0 GetProcessHeap@0 HeapAlloc@12 HeapFree@12 HeapLock@4 HeapUnlock@4 CreateThread@24 WaitForSingleObject@8 GetModuleHandleW@4 GetProcAddress@8 LoadLibraryW@4
ole32 CoInitializeEx@8 CreateStreamOnHGlobal@12 CoMarshalInterThreadInterfaceInStream@12 CoGetInterfaceAndReleaseStream@12 CoMarshalInterface@24 CoReleaseMarshalData@4
shlwapi StrToIntExW@12 StrToInt64ExW@12 PathRenameExtensionW@8
user32 GetScrollBarInfo@12 CreateWindowExW@48 SetScrollInfo@16 DestroyWindow@4 RegisterClassW@4 DefWindowProcW@16
gdiplus GdiplusStartup@12 GdipCreateBitmapFromScan0@24 GdipGetImageGraphicsContext@8 GdipGraphicsClear@8 GdipCreatePen1@16 GdipDeletePen@4 GdipDrawLineI@24 GdipBitmapGetPixel@16 GdipCreateBitmapFromResource@12 GdipGetImageWidth@8
ucrtbase wcsspn _strlwr_s _swab wcstof lgamma
L
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_small_calls.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$4" \
        "$work/test.obj" "$work/test.res" "${libs[@]}"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
