#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-hardware.sh OUT64.exe OUT32.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
here=$(cd "$(dirname "$0")" && pwd)
build() { # machine, target, out, suffix sizes on/off
    local names=(RegOpenKeyExW:20 RegQueryValueExW:24 RegQueryInfoKeyW:48 RegEnumKeyExW:32 RegEnumValueW:32 RegCreateKeyExW:36 RegCloseKey:4
        GetActiveProcessorCount:4 ExitProcess:4 CallNtPowerInformation:20) n dll
    for dll in advapi32 kernel32 powrprof; do
        printf 'LIBRARY %s.dll\nEXPORTS\n' $dll >"$work/$dll.def"
        for n in "${names[@]}"; do
            case $dll:$n in advapi32:Reg* | kernel32:GetActive* | kernel32:Exit* | powrprof:Call*) ;; *) continue ;; esac
            [ "$4" = 1 ] && echo "${n%:*}@${n#*:}" >>"$work/$dll.def" || echo "${n%:*}" >>"$work/$dll.def"
        done
        llvm-dlltool -k -m "$1" -d "$work/$dll.def" -l "$work/$dll.lib"
    done
    clang --target="$2" -Os -ffreestanding -fno-stack-protector -mno-stack-arg-probe -Wall -Wextra -Werror \
        -c "$here/windows_hardware.c" -o "$work/hardware.obj"
    lld-link /nodefaultlib /entry:mainCRTStartup /subsystem:console /safeseh:no /out:"$3" "$work"/hardware.obj "$work"/{advapi32,kernel32,powrprof}.lib
}
build i386:x86-64 x86_64-pc-windows-msvc "$1" 0
build i386 i686-pc-windows-msvc "$2" 1
