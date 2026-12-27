#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-thread-child.sh PE32+.exe
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
kernel="CreateThread|WaitForSingleObject|GetExitCodeThread|GetTickCount|GetCurrentThreadId|Sleep|ExitProcess"
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_thread_child.c" -o "$work/test.obj"
names() { llvm-nm --undefined-only "$work/test.obj" | sed -n 's/.*__imp_//p'; }
{ printf '%s\n' "LIBRARY kernel32.dll" EXPORTS; names | grep -xE "$kernel"; } >"$work/kernel32.def"
{ printf '%s\n' "LIBRARY user32.dll" EXPORTS; names | grep -vxE "$kernel"; } >"$work/user32.def"
for dll in kernel32 user32; do llvm-dlltool -k -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"; done
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console /timestamp:0 \
    /out:"$1" "$work/test.obj" "$work/kernel32.lib" "$work/user32.lib"
