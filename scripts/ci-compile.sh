#!/usr/bin/env bash
# Checks that the kernel, all programs, libraries and drivers compile, without
# making an image. It also compiles the C parts, so it finds code that only a
# newer Clang accepts. After the first run, Cargo only looks at what changed and
# at everything that uses it, so this takes seconds.
# Run from the repository root after scripts/setup_toolchain.sh --install --basic.
set -euo pipefail
. scripts/toolchain_env.sh
# The real version is another one after each commit, and with it many programs.
export ANYOS_VERSION=0.5.0 RUSTFLAGS=-Awarnings
out=$PWD/build/ci-compile
mkdir -p "$out"
# Checking does not look at the start code of the other processor cores.
[[ -e $out/none ]] || : >"$out/none"
export ANYOS_AP_TRAMPOLINE=$out/none
failed=()
check() {  # NAME TARGET FOLDER ARGUMENTS...
    if cargo check --release --quiet --locked --target "$2" --target-dir "$out/$3" "${@:4}" \
        -Zbuild-std=core,alloc -Zbuild-std-features=compiler-builtins-mem; then
        return
    fi
    failed+=("$1")
}

check kernel x86_64-anyos.json kernel --manifest-path kernel/Cargo.toml
check programs x86_64-anyos-user.json programs --workspace --exclude anyos_kernel
# Everything with a workspace of its own: shared libraries, the parts of the
# desktop and graphics drivers. Tests for this computer have the feature `host`.
while read -r manifest; do
    case $manifest in
        *_tests/* | */tests/* | libs/core/* | libs/alloc/* | system/mxe/*) continue ;;
        system/*) target=x86_64-anyos.json ;;
        *) target=x86_64-anyos-user.json ;;
    esac
    # Source for other builds only
    git ls-files --error-unmatch "${manifest%toml}lock" >/dev/null 2>&1 || continue
    check "${manifest%/Cargo.toml}" "$target" parts --manifest-path "$manifest"
done < <(git grep -l '^\[workspace\]' -- 'libs/*/Cargo.toml' 'system/*/Cargo.toml' 'drivers/*/Cargo.toml')
check bootloader x86_64-unknown-uefi uefi --manifest-path bootloader/uefi/Cargo.toml

if [[ ${#failed[@]} -ne 0 ]]; then
    printf 'Does not compile: %s\n' "${failed[@]}" >&2
    exit 1
fi
echo "Everything compiles"
