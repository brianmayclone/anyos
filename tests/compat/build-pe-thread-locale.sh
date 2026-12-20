#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-.}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
exports=(GetThreadLocale@0 SetThreadLocale@4 GetUserDefaultLCID@0 GetUserDefaultUILanguage@0
    GetLastError@0 CreateThread@24 WaitForSingleObject@8 GetExitCodeThread@8 CloseHandle@4 ExitProcess@4)
for bits in 32 64; do
    if [[ $bits == 32 ]]; then
        target=i686; machine=x86; arch=i386
    else
        target=x86_64; machine=x64; arch=i386:x86-64
        exports=("${exports[@]%@*}")
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${exports[@]}" >"$work/kernel32.def"
    llvm-dlltool -m "$arch" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_thread_locale.c" -o "$work/locale.obj"
    lld-link "/machine:$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out/locale$bits.exe" "$work/locale.obj" "$work/kernel32.lib"
done
