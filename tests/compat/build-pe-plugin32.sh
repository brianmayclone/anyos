#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS LoadLibraryExW@12 LoadLibraryW@4 LoadLibraryA@4 FreeLibrary@4 \
    CreateThread@24 WaitForSingleObject@8 CloseHandle@4 SetEvent@4 CreateEventW@16 DisableThreadLibraryCalls@4 \
    SetDefaultDllDirectories@4 CreateSymbolicLinkW@12 DeleteFileW@4 GetProcAddress@8 GetModuleHandleW@4 GetModuleHandleExW@12 GetLastError@0 ExitProcess@4 GetCurrentThreadId@0 >"$tmp/kernel32.def"
llvm-dlltool -m i386 -k -d "$tmp/kernel32.def" -l "$tmp/kernel32.lib"
extra=()
if [[ ${2:-} == --sibling ]]; then extra=(-DSIBLING); fi
if [[ ${2:-} == --many ]]; then extra=(-DMANY); fi
for mode in PROBE PLUGIN REJECT STATIC; do
    clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -D"$mode" "${extra[@]}" -c "$(dirname "$0")/windows_plugin32.c" -o "$tmp/$mode.obj"
done
for mode in PLUGIN REJECT STATIC; do
    flags=()
    if [[ $mode == STATIC ]]; then flags=(/include:__tls_used); fi
    lld-link /machine:x86 /nodefaultlib /dll /entry:DllMain@12 /out:"$1/${mode,,}32.dll" \
        "${flags[@]}" /export:Attached=_Attached@0 /export:Report=_Report@4 "$tmp/$mode.obj" "$tmp/kernel32.lib"
done
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1/plugin32.exe" \
    "$tmp/PROBE.obj" "$tmp/kernel32.lib"
if [[ ${2:-} == --many ]]; then
    mkdir -p "$1/many"
    for i in {000..199}; do cp "$1/static32.dll" "$1/many/$i.dll"; done
fi
