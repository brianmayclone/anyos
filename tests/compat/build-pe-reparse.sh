#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:?expected output EXE path}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess GetLastError CreateFileW WriteFile ReadFile CloseHandle \
    DeleteFileW CreateSymbolicLinkW GetFileInformationByHandleEx SetFileInformationByHandle GetFileInformationByHandle DeviceIoControl \
    FindFirstFileW FindClose >"$work/kernel32.def"
lld-link /lib /machine:x64 "/def:$work/kernel32.def" "/out:$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fshort-wchar -fno-stack-protector -fno-builtin \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_reparse.c" -o "$work/probe.obj"
lld-link /machine:x64 /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$out" \
    "$work/probe.obj" "$work/kernel32.lib"
