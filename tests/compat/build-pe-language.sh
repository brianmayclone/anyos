#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the PE32 and PE32+ language probes without a Windows SDK.
set -euo pipefail
out=${1:-.}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
llvm-rc /no-preprocess /fo "$work/language.res" "$(dirname "$0")/windows_language.rc"
exports=(GetLastError@0 SetLastError@4 GetUserDefaultLCID@0 GetUserDefaultLangID@0 GetUserDefaultUILanguage@0 GetLocaleInfoW@16 CompareStringW@24
    FormatMessageW@28 FindResourceW@12 LoadResource@8 LockResource@4 GetCommandLineW@0 GetModuleFileNameW@12
    CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 ExitProcess@4)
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
        -c "$(dirname "$0")/windows_language.c" -o "$work/language.obj"
    lld-link "/machine:$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out/language$bits.exe" "$work/language.obj" "$work/language.res" "$work/kernel32.lib"
done
