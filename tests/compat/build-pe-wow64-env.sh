#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
out=${1:?expected output directory}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
exports=(ExitProcess@4 GetEnvironmentVariableW@12 SetEnvironmentVariableW@8 CreateProcessW@40 WaitForSingleObject@8 GetExitCodeProcess@8)
for bits in 32 64; do
    if [[ $bits == 32 ]]; then
        target=i686; machine=x86; arch=i386
    else
        target=x86_64; machine=x64; arch=i386:x86-64
        exports=("${exports[@]%@*}")
    fi
    printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS "${exports[@]}" >"$work/kernel32.def"
    llvm-dlltool -m "$arch" -k -d "$work/kernel32.def" -l "$work/kernel32.lib"
    clang --target="$target-pc-windows-msvc" -Os -ffreestanding -fshort-wchar -fno-stack-protector -Wall -Wextra -Werror \
        -c "$(dirname "$0")/windows_wow64_env.c" -o "$work/env.obj"
    lld-link "/machine:$machine" /nodefaultlib /entry:start /subsystem:console /safeseh:no /timestamp:0 \
        /out:"$out/wow64-env$bits.exe" "$work/env.obj" "$work/kernel32.lib"
done
