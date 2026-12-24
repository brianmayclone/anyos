#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-large-environment.sh OUT.exe [32]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if [[ ${2:-64} == 32 ]]; then
    machine=i386 target=i386-pc-windows-msvc link=x86 entry=mainCRTStartup
    names=(GetCommandLineW@0 GetEnvironmentStringsW@0 FreeEnvironmentStringsW@4 GetEnvironmentVariableW@12
        SetEnvironmentVariableW@8 GetModuleFileNameW@12 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8 ExitProcess@4)
else
    machine=i386:x86-64 target=x86_64-pc-windows-msvc link=x64 entry=mainCRTStartup
    names=(GetCommandLineW GetEnvironmentStringsW FreeEnvironmentStringsW GetEnvironmentVariableW
        SetEnvironmentVariableW GetModuleFileNameW CreateProcessW WaitForSingleObject GetExitCodeProcess ExitProcess)
fi
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${names[@]}" >"$work/kernel32.def"
printf '%s\n' 'LIBRARY api-ms-win-crt-runtime-l1-1-0.dll' EXPORTS _initialize_narrow_environment \
    _initialize_wide_environment __p__environ __p__wenviron >"$work/ucrt.def"
llvm-dlltool -k -m $machine -d "$work/kernel32.def" -l "$work/kernel32.lib"
llvm-dlltool -m $machine -d "$work/ucrt.def" -l "$work/ucrt.lib"
clang --target=$target -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_large_environment.c" -o "$work/test.obj"
lld-link /machine:$link /nodefaultlib /entry:$entry /subsystem:console /safeseh:no /out:"$1" "$work/test.obj" "$work/kernel32.lib" "$work/ucrt.lib"
