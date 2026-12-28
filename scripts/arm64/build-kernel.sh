#!/bin/bash
# Builds only the kernel, without programs and without an image.
#   scripts/arm64/build-kernel.sh arm64|x86|x86-compare [cargo options]
# "x86-compare" leaves out source locations, for compare-kernel.py.
# Output: build/<kind>/kernel.elf and build/<kind>/kernel.log
set -u
cd "$(dirname "$0")/../.." || exit 1
kind=${1:-}
[ $# -gt 0 ] && shift
out=$PWD/build/$kind
export TMPDIR=$PWD/build/tmp ANYOS_VERSION=dev
flags="-C force-frame-pointers=yes -Awarnings"
case $kind in
    arm64) target=aarch64-anyos; set -- --features debug_verbose "$@"
        # No folder of the computer that builds belongs into the kernel.
        flags="-Awarnings --remap-path-prefix=$HOME=/home --remap-path-prefix=$PWD=/src" ;;
    x86) target=x86_64-anyos ;;
    x86-compare) target=x86_64-anyos; flags="$flags -Zlocation-detail=none"
        # In several parts, a small change moves the borders between them and
        # with them what is inlined in thousands of other functions.
        export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 ;;
    *) sed -n '2,5s/^# //p' "$0"; exit 2 ;;
esac
mkdir -p "$out" "$TMPDIR" || exit 1

# Keeps the old file if nothing changed, so that cargo does not build again.
put() { if cmp -s "$1.new" "$1"; then rm "$1.new"; else mv "$1.new" "$1"; fi; }

objects=
if [ "$kind" = arm64 ]; then
    for s in kernel/asm/aarch64/*.S; do
        o=$out/$(basename "$s" .S).o
        clang --target=aarch64-none-elf -c "$s" -o "$o.new" || exit 1
        put "$o"; objects=$objects,$o
    done
else
    for n in boot interrupts context_switch syscall_fast; do
        o=$out/$n.o
        nasm -w-all -f elf64 -o "$o.new" "kernel/asm/x86/$n.asm" || exit 1
        put "$o"; objects=$objects,$o
    done
    nasm -w-all -f bin -o "$out/ap_trampoline.bin.new" kernel/asm/x86/ap_trampoline.asm || exit 1
    put "$out/ap_trampoline.bin"
    export ANYOS_AP_TRAMPOLINE=$out/ap_trampoline.bin
fi

rm -f "$out/kernel.elf"
ANYOS_ASM_OBJECTS=${objects#,} RUSTFLAGS=$flags nice -n 15 cargo build -j"${JOBS:-8}" --release \
    --manifest-path kernel/Cargo.toml --target $target.json --target-dir "$out/kernel" \
    -Zbuild-std=core,alloc -Zbuild-std-features=compiler-builtins-mem "$@" >"$out/kernel.log" 2>&1
rc=$?
if [ $rc -eq 0 ]; then
    cp "$out/kernel/$target/release/anyos_kernel.elf" "$out/kernel.elf" || exit 1
    echo "$kind: built, build/$kind/kernel.elf"
else
    echo "$kind: failed with $(grep -c '^error' "$out/kernel.log") error lines, build/$kind/kernel.log"
fi
exit $rc
