#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# usage: build-pe-attributes.sh OUT64 [OUT32]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names=(ExitProcess:4 TerminateProcess:8 Sleep:4 CloseHandle:4 GetLastError:0 GetProcessId:4 CreatePipe:16
    CreateFileMappingW:24 GetHandleInformation:8 SetHandleInformation:12 GetCommandLineW:0 CreateProcessW:40
    WaitForSingleObject:8 GetExitCodeProcess:8 InitializeProcThreadAttributeList:16 UpdateProcThreadAttribute:28
    DeleteProcThreadAttributeList:4)
build() { # target, machine, output
    local item
    {
        printf 'LIBRARY kernel32.dll\nEXPORTS\n'
        for item in "${names[@]}"; do
            if [ "$2" = i386 ]; then echo "${item%:*}@${item#*:}"; else echo "${item%:*}"; fi
        done
    } >"$work/kernel32.def"
    llvm-dlltool -k -m "$2" -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$1-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_attributes.c" -o "$work/attributes.obj"
    lld-link /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console "/out:$3" "$work/attributes.obj" "$work/kernel32.lib"
}
build x86_64 i386:x86-64 "$1"
if [ -n "${2:-}" ]; then build i686 i386 "$2"; fi
