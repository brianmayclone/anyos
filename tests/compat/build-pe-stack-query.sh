#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for arch in x86 x64; do
    if [[ $arch == x86 ]]; then
        target=i686; machine=i386
        imports=(VirtualQuery@12 GetCurrentThreadStackLimits@8 CreateThread@24 ResumeThread@4 SetLastError@4 GetLastError@0 WaitForSingleObject@8 GetExitCodeThread@8 CloseHandle@4 ExitProcess@4)
    else
        target=x86_64; machine=i386:x86-64
        imports=(VirtualQuery GetCurrentThreadStackLimits CreateThread ResumeThread SetLastError GetLastError WaitForSingleObject GetExitCodeThread CloseHandle ExitProcess TlsAlloc TlsFree TlsSetValue TlsGetValue)
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${imports[@]}" >"$work/kernel32.def"
    llvm-dlltool -m "$machine" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$target"-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_stack_query.c" -o "$work/query.obj"
    lld-link /machine:"$arch" /nodefaultlib /entry:mainCRTStartup /subsystem:console /out:"$1/query$arch.exe" \
        "$work/query.obj" "$work/kernel32.lib"
done
