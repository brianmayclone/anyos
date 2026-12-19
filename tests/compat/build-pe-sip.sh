#!/usr/bin/env bash
# Build the SIP registry probes for both PE architectures without a Windows SDK.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
make_imports() {
    local dll=$1
    shift
    {
        printf 'LIBRARY %s.dll\nEXPORTS\n' "$dll"
        if [[ $machine == x86 ]]; then
            printf ' %s\n' "$@"
        else
            printf ' %s\n' "${@%@*}"
        fi
    } > "$work/$dll.def"
    llvm-dlltool -m "$arch" -k -d "$work/$dll.def" -l "$work/$dll.lib"
}
build_sip() {
    local prefix=$1 target=$2 machine=$3 arch=$4
    make_imports kernel32 GetLastError@0 ExitProcess@4
    make_imports crypt32 CryptSIPAddProvider@4 CryptSIPRemoveProvider@4
    make_imports advapi32 RegOpenKeyExW@20 RegQueryValueExW@24 RegCloseKey@4
    for mode in add read; do
        clang --target="$target-pc-windows-msvc" -O2 -ffreestanding -fno-stack-protector \
            -Wall -Wextra -Werror -D"SIP_$mode" -c "$(dirname "$0")/windows_sip.c" -o "$work/sip.obj"
        lld-link /machine:"$machine" /nodefaultlib /entry:mainCRTStartup /subsystem:console \
            /out:"$prefix$mode.exe" "$work/sip.obj" "$work"/*.lib
    done
}
build_sip "$1/sip64" x86_64 x64 i386:x86-64
build_sip "$1/sip32" i686 x86 i386
