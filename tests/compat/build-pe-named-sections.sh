#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:-.}
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
exports=(CreateThread@24 SetEvent@4 CreateFileMappingW@24 CreateFileMappingA@24 OpenFileMappingA@12 OpenFileMappingW@12
    VirtualQuery@12 VirtualAllocEx@20 VirtualAlloc@16 VirtualFree@12 MapViewOfFile@20 UnmapViewOfFile@4 GetLastError@0 CreateEventW@16 CreateEventA@16 OpenEventW@12 CloseHandle@4
    GetCommandLineW@0 GetModuleFileNameW@12 CreateProcessW@40 WaitForSingleObject@8
    GetExitCodeProcess@8 ExitProcess@4)
for bits in 32 64; do
    if [[ $bits == 32 ]]; then
        target=i686; machine=x86; arch=i386
    else
        target=x86_64; machine=x64; arch=i386:x86-64
        exports=("${exports[@]%@*}" DuplicateHandle CreateFileW ReadFile WriteFile DeleteFileW CreateNamedPipeW CreateIoCompletionPort)
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${exports[@]}" >"$work/kernel32.def"
    llvm-dlltool -m "$arch" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    for probe in named_sections child_owner; do
        binary=named
        if [[ "$probe" == child_owner ]]; then binary=owner; fi
        clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
            -c "$(dirname "$0")/windows_${probe}.c" -o "$work/section.obj"
        lld-link "/machine:$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
            /out:"$out/$binary$bits.exe" "$work/section.obj" "$work/kernel32.lib"
    done
done
