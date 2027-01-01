#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-setup-calls-more.sh DIRECTORY
# Programs for what setup programs need: dibcolors32/64.exe, derived32/64.exe,
# sysnative32/64.exe, resources32/64.exe, sizes32/64.exe, lines32/64.exe, measure32/64.exe,
# filehook32/64.exe (confirm its save dialog three times), ownbutton64.exe (look at it), lowlibrary64.exe. The last one
# wants its three libraries low-moves.dll, low-fixed.dll and low-uneven.dll in C:\.
set -euo pipefail
here=$(dirname "$0")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
declare -A names=(
    [kernel32]='ExitProcess@4 OutputDebugStringA@4 GetModuleHandleW@4 CreateFileW@28 ReadFile@20 WriteFile@20 CloseHandle@4 DeleteFileW@4
        GetFileAttributesW@4 GetFullPathNameW@16 lstrcmpW@8 LoadLibraryW@4 FreeLibrary@4 GetProcAddress@8 SetLastError@4 GetLastError@0
        GetModuleFileNameW@12 CopyFileW@12 SetFilePointer@16 GetFileSize@8 BeginUpdateResourceW@8 UpdateResourceW@24
        UpdateResourceA@24 EndUpdateResourceW@8 LoadLibraryExW@12 FindResourceExW@16 SizeofResource@8 LoadResource@8
        LockResource@4 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 GetCommandLineW@0 Sleep@4 GlobalAlloc@8 GlobalReAlloc@12 GlobalSize@4 GlobalFree@4'
    [user32]='ReleaseDC@8 GetDC@4 GetClassInfoW@12 GetClassInfoA@12 GetClassInfoExW@12 RegisterClassW@4 RegisterClassA@4 CreateWindowExW@48
        CreateWindowExA@48 SendMessageW@16 SendMessageA@16 CallWindowProcW@20 CallWindowProcA@20 DefWindowProcW@16
        GetClassNameW@12 DestroyWindow@4 IsWindow@4 UpdateWindow@4 InvalidateRect@12 ValidateRect@8 GetParent@4 SetWindowPos@28 LoadBitmapW@8 DispatchMessageW@4 PeekMessageW@20 ShowWindow@8 GetClientRect@8 SetWindowTextW@8 DrawTextW@20 DrawTextExW@24 GetDlgItem@8'
    [gdi32]='CreateFontW@56 GetTextExtentPoint32W@16
        CreateCompatibleDC@4 CreateCompatibleBitmap@12 CreateDIBSection@24 SelectObject@8 CreateSolidBrush@4 DeleteObject@4 GetPixel@12
        SetPixel@16 GdiFlush@0 GetDIBColorTable@16 SetDIBColorTable@16 SetDIBits@28
        PatBlt@24 BitBlt@36 StretchBlt@44 GetDIBits@28 DeleteDC@4'
    [msimg32]='AlphaBlend@44'
    [comdlg32]='GetSaveFileNameW@4'
)
flags=(-O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar -mno-stack-arg-probe -Wall -Wextra -Wno-missing-field-initializers -Werror)
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86; else machine=i386:x86-64 target=x86_64 link=x64; fi
    for dll in "${!names[@]}"; do
        list=${names[$dll]}
        if [[ $dll == user32 ]]; then
            if [[ $bits == 32 ]]; then list+=' SetWindowLongW@12 GetWindowLongW@8'; else list+=' SetWindowLongPtrW GetWindowLongPtrW'; fi
        fi
        if [[ $bits == 64 ]]; then list=$(sed 's/@[0-9]*//g' <<<"$list"); fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list >"$tmp/$dll.def"
        llvm-dlltool -m $machine -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done
    for test in dib_colors:dibcolors derived_controls:derived sysnative:sysnative low_library:lowlibrary resource_update:resources size_at_once:sizes edit_lines:lines measure_text:measure file_hook:filehook own_button:ownbutton; do
        if [[ $bits$test == 32low* || $bits$test == 32own* ]]; then continue; fi
        clang --target=$target-pc-windows-msvc "${flags[@]}" -c "$here/windows_${test%:*}.c" -o "$tmp/main.obj"
        lld-link /machine:$link /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1/${test#*:}$bits.exe" "$tmp/main.obj" "$tmp"/*.lib
    done
done
clang --target=x86_64-pc-windows-msvc "${flags[@]}" -DLIBRARY -c "$here/windows_low_library.c" -o "$tmp/low.obj"
library=(lld-link /machine:x64 /dll /nodefaultlib /entry:start /base:0x800000 "$tmp/low.obj")
"${library[@]}" /out:"$1/low-moves.dll"
"${library[@]}" /fixed /dynamicbase:no /out:"$1/low-fixed.dll"
python3 - "$1/low-moves.dll" "$1/low-uneven.dll" <<'P'
import struct, sys
data = bytearray(open(sys.argv[1], "rb").read())
optional = struct.unpack_from("<I", data, 0x3C)[0] + 24
struct.pack_into("<Q", data, optional + 24, 0x801000)
open(sys.argv[2], "wb").write(data)
P
