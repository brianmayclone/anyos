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
MsiDoActionA@8 @33 NONAME
MsiGetPropertyA@16 @73 NONAME
MsiGetTargetPathA@16 @79 NONAME
MsiGetTargetPathW@16 @80 NONAME
MsiOpenPackageA@8 @93 NONAME
MsiSetPropertyA@12 @144 NONAME
MsiSetTargetPathA@12 @146 NONAME
MsiSetTargetPathW@12 @147 NONAME
DEF
for dll in kernel32 msi; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
source_file=$(dirname "$0")/windows_msi_dirs.c
flags=
if [ "${2:-}" = --directory-keys ]; then
    flags=-DWXE_DIRECTORY_KEYS
    src=$(dirname "$source_file")
    cp "$src/windows_msi_payload.wxs" "$work/probe.wxs"
    (
        cd "$work"
        printf 'first\n' >hello.txt
        printf 'second\n' >second.txt
        wixl -o Session.msi probe.wxs
        msiinfo export Session.msi Directory >Directory.idt
        printf 'Child@Key\tLocale@Variant\tmessages\r\nLocale@Variant\tTARGETDIR\tlang@variant\r\n' >>Directory.idt
        msibuild Session.msi -i Directory.idt
    )
    cp "$work/Session.msi" "$(dirname "$out")/"
fi
clang $flags --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$source_file" -o "$work/msi.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/msi.obj" "$work/kernel32.lib" "$work/msi.lib"
