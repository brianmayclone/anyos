#!/bin/sh
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 CreateThread@24 \
    WaitForSingleObject@8 CloseHandle@4 >"$work/kernel32.def"
cat > "$work/msi.def" <<'DEF'
LIBRARY msi.dll
EXPORTS
MsiCloseAllHandles@0 @7 NONAME
MsiCloseHandle@4 @8 NONAME
MsiCreateRecord@4 @17 NONAME
MsiDatabaseOpenViewA@12 @31 NONAME
MsiGetPropertyA@16 @73 NONAME
MsiOpenDatabaseA@12 @91 NONAME
MsiOpenPackageA@8 @93 NONAME
MsiRecordGetStringA@16 @117 NONAME
MsiRecordReadStream@16 @120 NONAME
MsiSetPropertyA@12 @144 NONAME
MsiViewExecute@8 @159 NONAME
MsiViewFetch@8 @160 NONAME
DEF
for dll in kernel32 msi; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_msi_ansi.c" -o "$work/msi.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/msi.obj" "$work/kernel32.lib" "$work/msi.lib"
