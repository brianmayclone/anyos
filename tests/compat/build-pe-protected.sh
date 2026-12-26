#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-protected.sh OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY KERNEL32.dll' EXPORTS ExitProcess GetLastError GetModuleFileNameW CreateProcessW ReadProcessMemory \
    WriteProcessMemory VirtualAllocEx CreateRemoteThread OpenProcess OpenThread DuplicateHandle GetThreadContext \
    TerminateProcess WaitForSingleObject GetExitCodeProcess CloseHandle CopyFileW DeleteFileW CreateFileW \
    SetFilePointerEx ReadFile WriteFile GetTempPathW >"$tmp/kernel.def"
llvm-dlltool -m i386:x86-64 -d "$tmp/kernel.def" -l "$tmp/kernel.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -fshort-wchar -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_protected.c" -o "$tmp/test.obj"
lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" "$tmp/test.obj" "$tmp/kernel.lib"
