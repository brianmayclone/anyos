#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-rename-handle.sh OUT32 OUT64. MINGW_INCLUDE is the folder of windows.h.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess@4 GetLastError@0 SetLastError@4 CreateFileW@28 WriteFile@20 ReadFile@20 GetFileSize@8 \
    SetFilePointer@16 FlushFileBuffers@4 CloseHandle@4 DuplicateHandle@28 GetCurrentProcess@0 GetFileAttributesW@4 SetFileAttributesW@8 \
    SetFileInformationByHandle@16 DeleteFileW@4 CreateDirectoryW@8 RemoveDirectoryW@4 MoveFileExW@12 FindFirstFileW@8 FindClose@4 CreateEventW@16 SetEvent@4 \
    WaitForSingleObject@8 CreateThread@24 GetStdHandle@4 >"$tmp/kernel32.def"
for target in i686 x86_64; do
    arch=i386 output=$1 flags=(/safeseh:no /entry:start)
    if [[ $target == x86_64 ]]; then
        arch=i386:x86-64 output=$2 flags=(/entry:start)
        sed -i -E 's/@[0-9]+$//' "$tmp/kernel32.def"
    fi
    llvm-dlltool -m "$arch" -k -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
    clang --target="$target-w64-windows-gnu" -isystem "${MINGW_INCLUDE:-/usr/share/mingw-w64/include}" -Os -ffreestanding -fno-builtin \
        -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror -c "$(dirname "$0")/windows_rename_handle.c" -o "$tmp/test.obj"
    lld-link /nodefaultlib /subsystem:console "${flags[@]}" /out:"$output" "$tmp/test.obj" "$tmp/kernel32.lib"
done
