#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-console-copies.sh 32|64 OUTPUT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
case $1 in
    32) target=i686 machine=x86 dll=i386 decorate=(-k); at=('@4' '@4' '@28' '@4' '@8' '@8' '@8' '@4') ;;
    64) target=x86_64 machine=x64 dll=i386:x86-64 decorate=(); at=('' '' '' '' '' '' '' '') ;;
    *) exit 2 ;;
esac
names=(GetStdHandle GetFileType DuplicateHandle CloseHandle GetConsoleMode GetConsoleScreenBufferInfo GetNumberOfConsoleInputEvents ExitProcess)
{
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS
    for i in "${!names[@]}"; do printf '%s%s\n' "${names[i]}" "${at[i]}"; done
} >"$work/kernel32.def"
llvm-dlltool -m "$dll" "${decorate[@]}" -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_console_copies.c" -o "$work/test.obj"
lld-link "/machine:$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:windows \
    "/out:$2" "$work/test.obj" "$work/kernel32.lib"
