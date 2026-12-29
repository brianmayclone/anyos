#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-module-path.sh DIRECTORY [retry|dll|ansi]
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
name=path
flags=()
extra=''
case ${2:-} in
    '') ;;
    retry) name=retry; flags=(-DRETRY_PATH) ;;
    dll) name=dllpath; flags=(-DDLL_PATH) ;;
    ansi)
        name=ansi
        flags=(-DANSI_PATH)
        extra='GetCommandLineW@0 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 CloseHandle@4 GetACP@0' ;;
    *) exit 2 ;;
esac
for bits in 32 64; do
    if [[ $bits == 32 ]]; then machine=i386 target=i686 link=x86; else machine=i386:x86-64 target=x86_64 link=x64; fi
    names='ExitProcess@4 GetLastError@0 SetLastError@4 GetModuleHandleW@4 GetModuleFileNameA@12 GetModuleFileNameW@12'
    names+=" $extra"
    if [[ $bits == 64 ]]; then names=$(sed 's/@[0-9]*//g' <<<"$names"); fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS $names >"$tmp/kernel32.def"
    llvm-dlltool -m "$machine" -k -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
    clang --target=$target-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        "${flags[@]}" -c "$(dirname "$0")/windows_module_path.c" -o "$tmp/main.obj"
    lld-link /machine:$link /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1/$name$bits.exe" \
        "$tmp/main.obj" "$tmp/kernel32.lib"
done
