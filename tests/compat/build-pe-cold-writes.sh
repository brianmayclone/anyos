#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-cold-writes.sh OUTPUT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS CreatePipe CreateNamedPipeW CreateMailslotW CreateFileW ReadFile \
    WriteFile CloseHandle ExitProcess >"$work/kernel32.def"
llvm-dlltool -m i386:x86-64 -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror -Wno-unterminated-string-initialization \
    -c "$(dirname "$0")/windows_cold_writes.c" -o "$work/test.obj"
lld-link /machine:x64 /dynamicbase /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    "/out:$1" "$work/test.obj" "$work/kernel32.lib"
