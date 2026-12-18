#!/bin/sh
# SPDX-License-Identifier: MIT
# Build the LXE test with real offline compiler output, no GPU access.
set -eu
out=${1:?output path for the LXE executable}
case "$out" in /*) ;; *) out="$PWD/$out" ;; esac
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -r -- "$work"' EXIT
test=tests/compat/linux_grid_il
src=bin/lxe/linux
for bits in 32 64; do
    "${CLANG:-clang}" -target spirv$bits -cl-std=CL1.2 -O2 -c "$test.cl" -o "$work/kernel$bits.spv"
    spirv-val "$work/kernel$bits.spv"
done
glslangValidator -G "$test.comp" -o "$work/shader.spv"
spirv-val --target-env opengl4.5 "$work/shader.spv"
python3 - "$work" >"$work/il.h" <<'PY'
from pathlib import Path
import struct
import sys
for name in ("kernel32", "kernel64", "shader"):
    binary = (Path(sys.argv[1]) / (name + ".spv")).read_bytes()
    print("static const uint32_t", name, "[] = {")
    for w, in struct.iter_unpack("<I", binary):
        print(hex(w) + ",")
    print("};")
PY
"${CC:-cc}" -std=c11 -O2 -Wall -Wextra -Werror -I"$work" -I"$src/compute" \
    "$test.c" "$src/compute/opencl.c" "$src/vulkan/compute.c" -o "$out"
"$out" --compile-only
