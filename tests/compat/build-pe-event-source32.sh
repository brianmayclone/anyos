#!/bin/sh
# SPDX-License-Identifier: MIT
set -eu
out=${1:?output executable}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess@4 GetLastError@0 SetLastError@4 >"$work/kernel32.def"
printf '%s\n' 'LIBRARY advapi32.dll' EXPORTS RegisterEventSourceA@8 RegisterEventSourceW@8 \
    ReportEventA@36 ReportEventW@36 DeregisterEventSource@4 >"$work/advapi32.def"
for dll in kernel32 advapi32; do
    llvm-dlltool -m i386 -k -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=i686-pc-windows-msvc -Os -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -c "$(dirname "$0")/windows_event_source32.c" -o "$work/client.obj"
lld-link /machine:x86 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$out" "$work/client.obj" "$work"/*.lib
