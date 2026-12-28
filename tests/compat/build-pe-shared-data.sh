#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-shared-data.sh OUT32 OUT64
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
build() {
    local machine=$1 target=$2 arch=$3 out=$4
    local names=(ExitProcess@4 GetLastError@0 SetErrorMode@4 VirtualQuery@12 VirtualAlloc@16 VirtualProtect@16 VirtualFree@12
        ReadProcessMemory@20 WriteProcessMemory@20 GetTickCount64@0 GetSystemTimePreciseAsFileTime@4 Sleep@4
        IsProcessorFeaturePresent@4 GetCommandLineW@0 GetModuleFileNameW@12 CreateProcessW@40
        WaitForSingleObject@8 GetExitCodeProcess@8 TerminateProcess@8 CreateThread@24)
    if [[ $machine == x64 ]]; then names=("${names[@]%@*}"); fi
    printf '%s\n' "LIBRARY kernel32.dll" EXPORTS "${names[@]}" >"$tmp/k.def"
    llvm-dlltool -m "$arch" -k -d "$tmp/k.def" -l "$tmp/k.lib"
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_shared_data.c" -o "$tmp/test.obj"
    lld-link /machine:"$machine" /nodefaultlib /subsystem:console /entry:mainCRTStartup /safeseh:no /out:"$out" \
        "$tmp/test.obj" "$tmp/k.lib"
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
