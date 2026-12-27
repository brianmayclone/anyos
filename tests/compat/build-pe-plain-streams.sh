#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-plain-streams.sh PE32.exe PE32+.exe
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
declare -A names=(
    [kernel32]='ExitProcess@4 GetStdHandle@4 GetFileType@4 GetConsoleMode@8 ReadFile@20 WriteFile@20 GetLastError@0'
)
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86 out=$1; else machine=i386:x86-64 target=x86_64 link=x64 out=$2; fi
    for dll in "${!names[@]}"; do
        list=${names[$dll]}
        if [[ $bits == 64 ]]; then list=$(sed 's/@[0-9]*//g' <<<"$list"); fi
        printf '%s\n' "LIBRARY $dll.dll" EXPORTS $list >"$tmp/$dll.def"
        llvm-dlltool -m $machine -k -d "$tmp/$dll.def" -l "$tmp/$dll.lib"
    done
    clang --target=$target-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -fno-builtin -fshort-wchar -mno-stack-arg-probe \
        -Wall -Wextra -Wno-missing-field-initializers -Wno-missing-braces -Wno-int-conversion -Werror -c "$(dirname "$0")/windows_plain_streams.c" -o "$tmp/main.obj"
    lld-link /machine:$link /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$out" "$tmp/main.obj" "$tmp"/*.lib
done
