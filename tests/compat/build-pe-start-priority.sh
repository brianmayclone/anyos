#!/bin/sh
# SPDX-License-Identifier: MIT
# Build the priority class test for 32 and 64 bits. Expect exit 0 from both.
set -eu
out=${1:?output directory}
source=$(dirname "$0")/windows_start_priority.c
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names='ExitProcess:4 GetCommandLineW:0 GetModuleFileNameW:12 CreateProcessW:40 WaitForSingleObject:8 GetExitCodeProcess:8 CloseHandle:4 GetPriorityClass:4 GetLastError:0'
{ echo 'LIBRARY kernel32.dll'; echo EXPORTS; for n in $names; do echo "${n%:*}"; done; } >"$work/64.def"
{ echo 'LIBRARY kernel32.dll'; echo EXPORTS; for n in $names; do echo "${n%:*}@${n#*:}"; done; } >"$work/32.def"
llvm-dlltool -m i386:x86-64 -d "$work/64.def" -l "$work/64.lib"
llvm-dlltool -m i386 -k -d "$work/32.def" -l "$work/32.lib"
for bits in 32 64; do
    [ $bits = 32 ] && cpu=i686 machine=x86 || { cpu=x86_64; machine=x64; }
    clang --target=$cpu-pc-windows-msvc -Os -ffreestanding -fno-builtin -fno-stack-protector -fshort-wchar \
        -Wall -Wextra -Werror -c "$source" -o "$work/$bits.obj"
    lld-link /machine:$machine /nodefaultlib /entry:mainCRTStartup /subsystem:console \
        /out:"$out/startprio$bits.exe" "$work/$bits.obj" "$work/$bits.lib"
done
