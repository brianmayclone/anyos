#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-exit-after-output.sh OUT32 OUT64
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names='ExitProcess@4 GetCommandLineA@0 GetModuleFileNameA@12 CreatePipe@16 SetHandleInformation@12 CreateProcessA@40
ReadFile@20 WriteFile@20 GetStdHandle@4 CloseHandle@4 GetExitCodeProcess@8 WaitForSingleObject@8'
build() { # target, machine, output
    list=$names
    [[ $2 == i386 ]] || list=$(sed 's/@[0-9]*//g' <<<"$list")
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS $list >"$work/kernel32.def"
    llvm-dlltool -k -m "$2" -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$1-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
        -c "$here/windows_exit_after_output.c" -o "$work/test.obj"
    lld-link /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console "/out:$3" "$work/test.obj" "$work/kernel32.lib"
}
build i686 i386 "$1"
build x86_64 i386:x86-64 "$2"
