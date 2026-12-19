#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Preserve the original PE32 invocation. An optional second output builds
# the identical event-provider lifecycle probe for PE32+.
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS SetEnvironmentVariableW@8 ExitProcess@4 \
    CompareStringA@24 lstrcmpiA@8 lstrcmpiW@8 lstrcmpA@8 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS RegisterTraceGuidsA@32 RegisterTraceGuidsW@32 UnregisterTraceGuids@8 \
    RegisterEventSourceW@8 DeregisterEventSource@4 ReportEventW@36 EventRegister@16 EventUnregister@8 EventSetInformation@20 EventEnabled@12 EventWrite@20 EventWriteTransfer@28 >"$work/advapi32.def"
build_probe() {
    local target=$1 machine=$2 arch=$3 output=$4
    for module in kernel32 advapi32; do
        if [[ $machine == x64 ]]; then
            sed -E 's/@[0-9]+$//' "$work/$module.def" >"$work/$module-64.def"
            llvm-dlltool -m "$arch" -d "$work/$module-64.def" -l "$work/$module.lib"
        else
            llvm-dlltool -m "$arch" -k -d "$work/$module.def" -l "$work/$module.lib"
        fi
    done
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_trace32.c" -o "$work/trace.obj"
    lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$output" \
        "$work/trace.obj" "$work/kernel32.lib" "$work/advapi32.lib"
}
build_probe i686 x86 i386 "$1"
if [[ -n ${2:-} ]]; then
    build_probe x86_64 x64 i386:x86-64 "$2"
fi
