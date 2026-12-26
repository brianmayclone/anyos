#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build-pe-webservices.sh SOURCE.c PE32+.exe [PE32.exe]
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
source=$1
build() {
    local target=$1 machine=$2 arch=$3 out=$4 names
    shift 4
    imports() {
        names=("${@:2}")
        # Every argument has four bytes on PE32.
        [[ $arch == x86 ]] || names=("${names[@]%@*}")
        printf '%s\n' "LIBRARY $1.dll" EXPORTS "${names[@]}" >"$work/$1.def"
        llvm-dlltool -k -m "$machine" -d "$work/$1.def" -l "$work/$1.lib"
    }
    imports kernel32 ExitProcess@4 CreateEventW@16 SetEvent@4 WaitForSingleObject@8
    # shellcheck disable=SC2046
    imports webservices $(sed -nE 's/^IMPORT [a-z]+ (Ws[A-Za-z0-9]+)\((.*)\);.*/\1 \2/p' "$source" |
        awk '{ name = $1; print name "@" 4 * (gsub(/,/, ",") + 1) }' | sort -u)
    clang --target="$target-pc-windows-msvc" "$@" -Os -ffreestanding -fno-builtin -fno-stack-protector \
        -mno-stack-arg-probe -Wall -Wextra -Werror -c "$source" -o "$work/test.obj"
    lld-link /machine:"$arch" /nodefaultlib /entry:start /subsystem:console /timestamp:0 \
        /out:"$out" "$work/test.obj" "$work"/{kernel32,webservices}.lib
}
build x86_64 i386:x86-64 x64 "$2"
[[ -z ${3:-} ]] || build i686 i386 x86 "$3" -mrtd
