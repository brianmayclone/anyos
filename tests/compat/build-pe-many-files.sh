#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the probe for many open files: build-pe-many-files.sh PE32+.exe PE32.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names=(ExitProcess@4 CreateDirectoryA@8 RemoveDirectoryA@4 CreateFileA@28 ReadFile@20 WriteFile@20 SetFilePointer@16
    DuplicateHandle@28 GetCurrentProcess@0 CloseHandle@4 DeleteFileA@4)
printf '%s\n' "LIBRARY kernel32.dll" EXPORTS "${names[@]}" >"$work/kernel32.def"
llvm-dlltool -k -m i386 -d "$work/kernel32.def" -l "$work/32.lib"
sed -i 's/@.*//' "$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/64.lib"
build() { # OUT WIDTH TRIPLE MACHINE [LINKER OPTION]
    clang --target="$3-pc-windows-msvc" -O2 -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_many_files.c" -o "$work/test$2.obj"
    lld-link "/machine:$4" /nodefaultlib /entry:mainCRTStartup /subsystem:console "${@:5}" /out:"$1" \
        "$work/test$2.obj" "$work/$2.lib"
}
build "$1" 64 x86_64 x64
build "$2" 32 i686 x86 /safeseh:no
