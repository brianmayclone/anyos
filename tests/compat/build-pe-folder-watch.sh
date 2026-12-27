#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-folder-watch.sh [OUT64 [OUT32]]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel32=(ExitProcess:4 GetLastError:0 Sleep:4 CreateDirectoryA:8 RemoveDirectoryA:4 DeleteFileA:4 CreateFileA:28 WriteFile:20
    CloseHandle:4 FindClose:4 WaitForSingleObject:8 FindFirstChangeNotificationA:12 FindNextChangeNotification:4
    FindCloseChangeNotification:4 FindFirstStreamW:16 FindNextStreamW:8 GetCompressedFileSizeW:8 GetCompressedFileSizeA:8)
user32=(RegisterClassA:4 CreateWindowExA:48 DefWindowProcA:16 SetWindowPlacement:8 GetWindowPlacement:8 IsWindowVisible:4 DestroyWindow:4
    PeekMessageA:20 DispatchMessageA:4)
build() {
    local triple=$1 machine=$2 link=$3 entry=$4 out=$5 dll item
    for dll in kernel32 user32; do
        local -n list=$dll
        {
            printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
            for item in "${list[@]}"; do
                if [ "$link" = x86 ]; then printf '%s@%s\n' "${item%:*}" "${item#*:}"; else printf '%s\n' "${item%:*}"; fi
            done
        } >"$work/$dll.def"
        llvm-dlltool -m "$machine" -k -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$triple" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -fno-builtin -fshort-wchar -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_folder_watch.c" -o "$work/test.obj"
    lld-link /machine:"$link" /nodefaultlib /safeseh:no /entry:"$entry" /subsystem:console /out:"$out" "$work/test.obj" \
        "$work/kernel32.lib" "$work/user32.lib"
}
build x86_64-pc-windows-msvc i386:x86-64 x64 mainCRTStartup "${1:-folderwatch64.exe}"
build i686-pc-windows-msvc i386 x86 mainCRTStartup "${2:-folderwatch32.exe}"
