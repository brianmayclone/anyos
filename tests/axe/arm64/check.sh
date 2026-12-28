#!/bin/sh
# check.sh LIBRARY WORK QEMU OBJDUMP TABLE [CXX [FLAGS]]
# LIBRARY is the output of scripts/build_a64.py, TABLE dynarmic's a64.inc.
# Tests the interface, atomics, conversions, threads, random instructions and programs, and kept code.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
lib=$1 work=$2 qemu=$3 objdump=$4 table=$5
mkdir -p "$work"
shift 5
[ $# -gt 0 ] || set -- "${CXX:-c++}" -fPIE -pie
"$@" -std=c++20 -O2 "-I$lib" "$here/run.cpp" "$lib/liba64.a" -pthread -o "$work/run"
build() {
    name=$1 output=$2
    shift 2
    clang --target=aarch64-linux-gnu -march=armv8.1-a+rcpc -O2 -ffreestanding -fno-builtin -nostdlib -static -fuse-ld=lld -fno-pic "$@" "$here/$name.c" -o "$work/$output"
}
for program in atomics convert signed threads; do build $program $program; done
build signed signed-qemu '-DPHYSICAL="cntvct_el0"'
"$work/run" self
"$@" -std=c++20 -O2 "$here/blake2b.cpp" -o "$work/blake2b"
python3 "$here/blake2b.py" "$work/blake2b"
for name in atomics convert signed-qemu; do
    "$qemu" -cpu max "$work/$name" > "$work/expected"
    "$work/run" "$work/$name" | cmp - "$work/expected"
    echo "$name ok"
done
[ "$("$work/run" "$work/signed")" = good ]
echo "signed ok"
n=0
while [ $n -lt 10 ]; do
    [ "$("$work/run" "$work/threads" 4 | tr '\n' ' ')" = "4000000 4000000 4000000 2000000 2000000 4000000 4000000 " ]
    n=$((n + 1))
done
echo "threads ok"
python3 "$here/instructions.py" "$work" "$table" "${SEED:-1}" "${COUNT:-200}" "$objdump" "$qemu -cpu max" "$work/run"
python3 "$here/blocks.py" "$work" "${SEED:-1}" "${BLOCKS:-2000}" "$qemu -cpu max" "$work/run"
python3 "$here/flags.py" "$work" "$qemu -cpu max" "$work/run"
python3 "$here/cache.py" "$work"
