#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Output the PE64 probe and its own MSI in a caller-supplied directory.
set -euo pipefail
mkdir -p "$1"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
bash "$src/build-pe-msi-database.sh" "$out/action.exe" --action
cd "$work"
arch=${2:-x64}
case $arch in
    x64) target=x86_64; machine=i386:x86-64; options=(); suffix=''; get='' ;;
    x86) target=i686; machine=i386; suffix=@12; get=@16
         options=('/export:SetFlag=_SetFlag@4' '/export:CancelAction=_CancelAction@4' '/export:RequireFlag=_RequireFlag@4') ;;
    *) exit 2 ;;
esac
printf '%s\n' 'LIBRARY msi.dll' EXPORTS "MsiSetPropertyW$suffix @145 NONAME" \
    "MsiGetPropertyW$get @74 NONAME" > msi.def
llvm-dlltool -m "$machine" -k -d msi.def -l msi.lib
clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$src/windows_msi_action_dll.c" -o probe.obj
lld-link /machine:"$arch" /nodefaultlib /dll /noentry /out:probe.dll "${options[@]}" probe.obj msi.lib
cp "$src/windows_msi_action.wxs" probe.wxs
wixl -a x64 -o "$out/probe.msi" probe.wxs

if [[ ${3:-} == --scheduled ]]; then
    printf 'core\n' >hello.txt
    printf 'optional\n' >second.txt
    printf 'shared\n' >shared.txt
    for last in RequireFlag CancelAction; do
        sed '/<Media /a\
    <Property Id="Seed" Value="3"/>\
    <Binary Id="Probe" SourceFile="probe.dll"/>\
    <CustomAction Id="SetFlag" BinaryKey="Probe" DllEntry="SetFlag"/>\
    <CustomAction Id="Verify" BinaryKey="Probe" DllEntry="'"$last"'"/>
' "$src/windows_msi_features.wxs" >scheduled.wxs
        wixl -o "$out/$last.msi" scheduled.wxs
        msiinfo export "$out/$last.msi" InstallExecuteSequence >InstallExecuteSequence.idt
        printf 'SetFlag\t1\t31\r\nVerify\t\t32\r\n' >>InstallExecuteSequence.idt
        msibuild "$out/$last.msi" -i InstallExecuteSequence.idt
    done
    bash "$src/build-pe-msi-database.sh" "$out/scheduled.exe" --features -DWXE_SCHEDULED
fi
