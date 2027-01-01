#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
source_dir=$(dirname "$0")
import_flags=(-m i386:x86-64)
imports() {
    local dll=$1
    shift
    printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll" > "$tmp/$dll.def"
    if [[ ${import_flags[1]} == i386:x86-64 ]]; then
        set -- "${@%@*}"
    fi
    printf ' %s\n' "$@" >> "$tmp/$dll.def"
    llvm-dlltool "${import_flags[@]}" -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
}
imports kernel32 ExitProcess GetModuleHandleW GetStdHandle WriteFile Sleep CreateThread GetCurrentThreadId CloseHandle
imports user32 RegisterClassExW CreateWindowExW DefWindowProcW DestroyWindow ShowWindow \
    GetDC ReleaseDC GetDpiForWindow SetProcessDPIAware FillRect DrawTextW \
    SendMessageW PeekMessageW DispatchMessageW GetWindowTextW SetWindowTextW GetFocus
imports gdi32 CreateSolidBrush DeleteObject CreateFontW SelectObject SetBkMode \
    SetTextColor TextOutW GetTextExtentPoint32W GetTextMetricsW GetDeviceCaps
clang --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -Wall -Werror \
    -c "$source_dir/windows_visual.c" -o "$tmp/visual.obj"
lld-link /entry:mainCRTStartup /subsystem:console /nodefaultlib /out:"${1:-visual.exe}" \
    "$tmp/visual.obj" "$tmp/"*.lib

# Optionally stage the same owner-draw application for both Windows ABIs.
if [[ -n ${2:-} ]]; then
    for target in i686 x86_64; do
        if [[ $target == i686 ]]; then
            machine=x86
            class_fields=()
            import_flags=(-m i386 -k)
        else
            machine=x64
            class_fields=(GetClassLongPtrW SetClassLongPtrA GetWindowLongW SetWindowLongW)
            import_flags=(-m i386:x86-64)
        fi
        imports kernel32 GetLastError@0 ExitProcess@4 GetModuleHandleW@4 GetStdHandle@4 WriteFile@20 Sleep@4
        imports user32 "${class_fields[@]}" GetClassLongA@8 SetClassLongW@12 GetPointerDevices@8 \
            GetClassInfoA@12 GetClassInfoW@12 GetClassInfoExA@12 GetClassInfoExW@12 GetClassNameA@12 GetClassNameW@12 GetDC@4 ReleaseDC@8 RegisterClassExW@4 UnregisterClassW@8 FindWindowExW@16 FindWindowExA@16 CreateWindowExW@48 DefWindowProcW@16 \
            DestroyWindow@4 ShowWindow@8 MoveWindow@24 GetWindowRect@8 SetWindowPos@28 UpdateWindow@4 InvalidateRect@12 \
            GetWindowTextW@12 DrawTextExW@24 PeekMessageW@20 DispatchMessageW@4
        imports gdi32 GetTextMetricsA@8 GetTextMetricsW@8 GetTextExtentPoint32W@16 CreateSolidBrush@4 DeleteObject@4 \
            SelectObject@8 Rectangle@20
        clang --target="$target-pc-windows-msvc" -O2 -ffreestanding -fno-stack-protector \
            -Wall -Werror -c "$source_dir/windows_owner_draw.c" -o "$tmp/owner.obj"
        lld-link /machine:"$machine" /entry:mainCRTStartup /subsystem:console /nodefaultlib \
            /out:"$2/owner$machine.exe" "$tmp/owner.obj" "$tmp/"*.lib
        # Optional noninteractive class and metrics test for the compatibility runner.
        if [[ -n ${3:-} ]]; then
            clang --target="$target-pc-windows-msvc" -ffreestanding -fno-stack-protector \
                -Wall -Werror -O2 -DCLASS_PROBE -c "$source_dir/windows_owner_draw.c" -o "$tmp/class.obj"
            lld-link /machine:"$machine" /entry:mainCRTStartup /subsystem:console /nodefaultlib \
                /out:"$3/class$machine.exe" "$tmp/class.obj" "$tmp/"*.lib
        fi
    done
fi
