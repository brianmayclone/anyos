#!/bin/sh
# SPDX-License-Identifier: MIT
# Build the 32-bit probe for the system directory of setup programs. Expect exit 0.
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetSystemDirectoryA@8 GetSystemDirectoryW@8 GetSystemWow64DirectoryA@8 \
    Wow64DisableWow64FsRedirection@4 Wow64RevertWow64FsRedirection@4 lstrcmpiA@8 lstrcmpiW@8 ExitProcess@4 >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fshort-wchar -fno-stack-protector -mno-sse \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_system_folder32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$work/client.obj" "$work/kernel32.lib"
