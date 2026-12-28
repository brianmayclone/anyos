#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-auth-identity.sh PE32.exe PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
library() { # machine arch dll names...
    local machine=$1 arch=$2 dll=$3
    shift 3
    local list=("$@")
    [[ $machine == x64 ]] && list=("${list[@]%@*}")
    printf '%s\n' "LIBRARY $dll.dll" EXPORTS "${list[@]}" >"$work/$dll.def"
    llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build() { # machine target arch out
    library "$1" "$3" kernel32 ExitProcess@4 GetLastError@0
    library "$1" "$3" secur32 SspiEncodeStringsAsAuthIdentity@16 SspiEncodeAuthIdentityAsStrings@16 \
        SspiCopyAuthIdentity@8 SspiPrepareForCredWrite@28 SspiZeroAuthIdentity@4 SspiFreeAuthIdentity@4 \
        SspiLocalFree@4 GetUserNameExA@12
    library "$1" "$3" setupapi SetupDiGetClassDevsW@16 SetupDiGetDeviceRegistryPropertyW@28 \
        SetupDiDestroyDeviceInfoList@4
    clang --target="$2-pc-windows-msvc" -Os -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe \
        $([[ $1 == x86 ]] && echo -mrtd) -fshort-wchar -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_auth_identity.c" -o "$work/test.obj"
    lld-link /machine:"$1" /safeseh:no /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 /out:"$4" \
        "$work"/{test.obj,kernel32.lib,secur32.lib,setupapi.lib}
}
build x86 i686 i386 "$1"
build x64 x86_64 i386:x86-64 "$2"
