#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# OUT_ARGUMENTS [OUT_LEAD_BYTE] builds independent Win64 probes.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS GetCommandLineA GetModuleFileNameW GetModuleHandleA GetProcAddress \
    CreateProcessW WaitForSingleObject GetExitCodeProcess ExitProcess >"$work/kernel32.def"
printf '%s\n' 'LIBRARY api-ms-win-crt-runtime-l1-1-0.dll' EXPORTS _configure_narrow_argv _configure_wide_argv \
    __p___argc __p___argv __p___wargv __p__acmdln >"$work/ucrt.def"
printf '%s\n' 'LIBRARY api-ms-win-crt-multibyte-l1-1-0.dll' EXPORTS _ismbblead _setmbcp _getmbcp >"$work/mb.def"
for lib in kernel32 ucrt mb; do llvm-dlltool -m i386:x86-64 -d "$work/$lib.def" -l "$work/$lib.lib"; done
build() {
    clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/$1.c" -o "$work/test.obj"
    lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$2" \
        "$work/test.obj" "$work/kernel32.lib" "$work/$3.lib"
}
build windows_ucrt_arguments "$1" ucrt
if [[ -n ${2:-} ]]; then build windows_ucrt_lead_byte "$2" mb; fi
