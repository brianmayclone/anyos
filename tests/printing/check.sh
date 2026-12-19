#!/bin/sh
# Offline host tests. No network or printer access.
set -eu
cd "$(dirname "$0")/../.."
work=$(mktemp -d build/printing.XXXXXX)
trap 'rm -rf "$work"' EXIT
rustc --edition 2021 --crate-name libgpu_abi --crate-type rlib libs/libgpu_abi/src/lib.rs -o "$work/libgpu_abi.rlib"
rustc --edition 2021 --test tests/printing/transport.rs --extern libgpu_abi="$work/libgpu_abi.rlib" -o "$work/transport"
rustc --edition 2021 --test tests/printing/spooler.rs -o "$work/spooler"
"$work/transport"
TEST_PS_PATH="$work/output.ps" "$work/spooler"
if command -v gs >/dev/null; then
    gs -q -dSAFER -dBATCH -dNOPAUSE -sDEVICE=nullpage "$work/output.ps"
fi
