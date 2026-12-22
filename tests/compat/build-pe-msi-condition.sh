#!/bin/sh
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 >"$work/kernel32.def"
cat > "$work/msi.def" <<'DEF'
LIBRARY msi.dll
EXPORTS
MsiCloseHandle@4 @8 NONAME
MsiEvaluateConditionA@8 @46 NONAME
MsiEvaluateConditionW@8 @47 NONAME
MsiOpenPackageA@8 @93 NONAME
MsiSetPropertyA@12 @144 NONAME
DEF
for dll in kernel32 msi; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
source_file=$(dirname "$0")/windows_msi_condition.c
cc -std=c11 -fshort-wchar -Wall -Wextra -Werror "$source_file" -o "$work/native"
"$work/native"
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$source_file" -o "$work/msi.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/msi.obj" "$work/kernel32.lib" "$work/msi.lib"
