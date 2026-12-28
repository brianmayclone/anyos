#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-service-recovery.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
k=(ExitProcess@4 GetLastError@0 Sleep@4 GetTickCount@0 GetCommandLineW@0 CreateProcessW@40)
a=(OpenSCManagerW@12 OpenServiceW@12 CreateServiceW@52 ChangeServiceConfig2W@12 QueryServiceConfig2W@20 StartServiceW@12
    QueryServiceStatus@8 DeleteService@4 ControlService@12 RegisterServiceCtrlHandlerW@8 SetServiceStatus@8 StartServiceCtrlDispatcherW@4
    RegCreateKeyExW@36 RegQueryValueExW@24 RegSetValueExW@24 RegDeleteKeyW@8 RegCloseKey@4)
library() { # machine arch dll names...
    local machine=$1 arch=$2 dll=$3
    shift 3
    local list=("$@")
    [[ $machine == x64 ]] && list=("${list[@]%@*}")
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
    llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build() { # machine target arch out
    library "$1" "$3" kernel32 "${k[@]}"
    library "$1" "$3" advapi32 "${a[@]}"
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        -fshort-wchar -Wall -Wextra -Werror -c "$(dirname "$0")/windows_service_recovery.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:start /subsystem:console /timestamp:0 /out:"$4" \
        "$work"/{test.obj,kernel32.lib,advapi32.lib}
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
