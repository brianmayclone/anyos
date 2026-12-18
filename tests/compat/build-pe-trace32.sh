#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS SetEnvironmentVariableW@8 ExitProcess@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS RegisterTraceGuidsA@32 RegisterTraceGuidsW@32 UnregisterTraceGuids@8 \
    RegisterEventSourceW@8 DeregisterEventSource@4 ReportEventW@36 EventRegister@16 EventUnregister@8 EventSetInformation@20 EventEnabled@12 EventWrite@20 EventWriteTransfer@28 >"$work/advapi32.def"
for module in kernel32 advapi32; do
    llvm-dlltool -m i386 -k -d "$work/$module.def" -l "$work/$module.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_trace32.c" -o "$work/trace.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1" \
    "$work/trace.obj" "$work/kernel32.lib" "$work/advapi32.lib"
