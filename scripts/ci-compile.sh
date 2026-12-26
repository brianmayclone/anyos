#!/usr/bin/env bash
# Checks that the kernel and all programs compile with the tools of this
# computer, without making an image. It also compiles the C parts, so it finds
# code that only a newer Clang accepts.
# Run from the repository root after scripts/setup_toolchain.sh --install --basic.
set -euo pipefail
. scripts/toolchain_env.sh
ANYOS_VERSION=$(python3 scripts/version.py)
export ANYOS_VERSION RUSTFLAGS=-Awarnings
std=(-Zbuild-std=core,alloc -Zbuild-std-features=compiler-builtins-mem)
mkdir -p build/ci-compile
# Checking does not look at the start code of the other processor cores.
: >build/ci-compile/none
ANYOS_AP_TRAMPOLINE=$PWD/build/ci-compile/none cargo check --release --quiet --locked \
    --manifest-path kernel/Cargo.toml --target x86_64-anyos.json --target-dir build/ci-compile/kernel "${std[@]}"
echo "kernel: ok"
cargo check --workspace --exclude anyos_kernel --release --quiet --locked \
    --target x86_64-anyos-user.json --target-dir build/ci-compile/programs "${std[@]}"
echo "programs: ok"
