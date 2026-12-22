#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Copy the output directory to C:\game in a disposable guest. Run async32.exe.
# Expect exit 0 and exactly two async32 messages, in order:
# "handshake and cleanup passed", then "cancel action passed".
set -euo pipefail
mkdir -p "${1:?output directory}"
out=$(cd "$1" && pwd)
src=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetCurrentThreadId@0 GetTickCount@0 \
    Sleep@4 OutputDebugStringA@4 LoadLibraryA@4 GetProcAddress@8 FreeLibrary@4 > kernel32.def
printf '%s\n' 'LIBRARY msi.dll' EXPORTS 'MsiGetPropertyW@16 @74 NONAME' \
    'MsiInstallProductW@8 @88 NONAME' 'MsiSetPropertyW@12 @145 NONAME' > msi.def
for lib in kernel32 msi; do
    llvm-dlltool -m i386 -k -d "$lib.def" -l "$lib.lib"
done
flags=(--target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror)
clang "${flags[@]}" -c "$src/windows_msi_async32.c" -o main.obj
clang "${flags[@]}" -DACTION_DLL -c "$src/windows_msi_async32.c" -o actions.obj
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out/async32.exe" main.obj kernel32.lib msi.lib
lld-link /machine:x86 /nodefaultlib /dll /noentry /out:actions.dll \
    '/export:Server=_Server@4' '/export:Client=_Client@4' '/export:Finish=_Finish@4' \
    '/export:Cancel=_Cancel@4' '/export:UnexpectedSuccess=_UnexpectedSuccess@4' \
    '/export:UnexpectedFailure=_UnexpectedFailure@4' '/export:UnexpectedSuspend=_UnexpectedSuspend@4' \
    actions.obj kernel32.lib msi.lib
printf 'first\n' >hello.txt
printf 'second\n' >second.txt
sed '/<Media /a\
    <Binary Id="SharedActions" SourceFile="actions.dll"/>
' "$src/windows_msi_payload.wxs" >async.wxs
wixl -o async.msi async.wxs
msiinfo export async.msi InstallExecuteSequence >InstallExecuteSequence.idt
printf 'StartServer\t\t1\r\nRunClient\t\t2\r\nCheckResult\tNot Installed\t3\r\n' >>InstallExecuteSequence.idt
printf 'Action\tType\tSource\tTarget\tExtendedType\r\ns72\ti2\tS72\tS255\tI4\r\nCustomAction\tAction\r\n' >CustomAction.idt
printf 'StartServer\t193\tSharedActions\tServer\t\r\nRunClient\t1\tSharedActions\tClient\t\r\nCheckResult\t257\tSharedActions\tFinish\t\r\n' >>CustomAction.idt
for row in 'UnexpectedSuccess -1' 'Cancel -2' 'UnexpectedFailure -3' 'UnexpectedSuspend -4'; do
    read -r entry sequence <<<"$row"
    printf 'On%s\t\t%s\r\n' "$entry" "$sequence" >>InstallExecuteSequence.idt
    printf 'On%s\t1\tSharedActions\t%s\t\r\n' "$entry" "$entry" >>CustomAction.idt
done
msibuild async.msi -i CustomAction.idt -i InstallExecuteSequence.idt
cp async.msi "$out/"
