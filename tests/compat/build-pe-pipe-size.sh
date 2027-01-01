#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Usage: build-pe-pipe-size.sh 32|64 OUTPUT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
case $1 in
    32) target=i686 machine=x86 kind=i386 entry=mainCRTStartup names='CreatePipe@16 ReadFile@20 WriteFile@20 CloseHandle@4 ExitProcess@4' ;;
    64) target=x86_64 machine=x64 kind=i386:x86-64 entry=mainCRTStartup names='CreatePipe ReadFile WriteFile CloseHandle ExitProcess' ;;
    *) exit 2 ;;
esac
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS $names >"$work/kernel32.def"
llvm-dlltool -k -m "$kind" -d "$work/kernel32.def" -l "$work/kernel32.lib"
clang --target=$target-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -mno-sse -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_pipe_size.c" -o "$work/test.obj"
lld-link "/machine:$machine" /nodefaultlib /safeseh:no "/entry:$entry" /subsystem:console \
    "/out:$2" "$work/test.obj" "$work/kernel32.lib"
