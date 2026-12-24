#!/usr/bin/env bash
# Build the probe for written resources: OUT32 OUT64
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
{ printf a; head -c 4998 /dev/zero | tr '\0' m; printf z; } > "$work/data.bin"
echo '5 RCDATA "data.bin"' > "$work/test.rc"
(cd "$work" && llvm-rc /fo test.res test.rc)
build() {
    local out=$1 target=$2 machine=$3 arch=$4 names=(ExitProcess@4 FindResourceA@12 LoadResource@8 LockResource@4 SetUnhandledExceptionFilter@4 VirtualProtect@16)
    if [[ $machine == x64 ]]; then names=("${names[@]%@*}"); fi
    { printf 'LIBRARY kernel32.dll\nEXPORTS\n'; printf ' %s\n' "${names[@]}"; } > "$work/kernel32.def"
    llvm-dlltool -m "$arch" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$target-pc-windows-msvc" -O1 -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
        -c "$here/windows_resource_write.c" -o "$work/test.obj"
    lld-link /machine:$machine /nodefaultlib /safeseh:no /entry:mainCRTStartup /subsystem:console /out:"$out" \
        "$work/test.obj" "$work/test.res" "$work/kernel32.lib"
}
build "$1" i686 x86 i386
build "$2" x86_64 x64 i386:x86-64
