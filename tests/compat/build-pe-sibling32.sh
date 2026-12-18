#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
out=$1
mkdir -p "$out"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetCurrentProcessId@0 DisableThreadLibraryCalls@4 CreateThread@24 WaitForSingleObject@8 CloseHandle@4 \
    GetModuleHandleA@4 GetProcAddress@8 ExitProcess@4 >"$work/kernel32.def"
llvm-dlltool -m i386 -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
for module in leaf middle sibling; do
    clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        "-D${module^^}" -c "$(dirname "$0")/windows_sibling32.c" -o "$work/$module.obj"
    case "$module" in
        leaf) flags=(/dll /include:__tls_used /entry:DllMain@12 /export:_ReadPid@0,@7,NONAME /out:"$out/leaf.dll") ;;
        middle) flags=(/dll /entry:DllMain@12 /export:_Query@0 "$work/leaf.lib" /out:"$out/middle.dll") ;;
        sibling) flags=(/entry:mainCRTStartup "$work/middle.lib" /out:"$out/sibling.exe") ;;
    esac
    lld-link /machine:x86 /nodefaultlib /subsystem:console /implib:"$work/$module.lib" \
        "${flags[@]}" "$work/$module.obj" "$work/kernel32.lib"
done
