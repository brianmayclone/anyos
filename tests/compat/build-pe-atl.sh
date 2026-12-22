#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess GetModuleHandleA GetProcAddress >"$work/kernel32.def"
cat > "$work/atl.def" <<'DEF'
LIBRARY atl.dll
EXPORTS
    AtlModuleInit @16 NONAME
    AtlModuleTerm @21 NONAME
    AtlComPtrAssign @30 NONAME
    AtlInternalQueryInterface @32 NONAME
    AtlModuleAddTermFunc @58 NONAME
DEF
for dll in kernel32 atl; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_atl.c" -o "$work/client.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work/kernel32.lib" "$work/atl.lib"
