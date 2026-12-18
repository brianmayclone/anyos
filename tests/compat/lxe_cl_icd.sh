#!/bin/sh
# SPDX-License-Identifier: MIT
# Build an isolated driver directory for the x86-64 Linux guest.
# No system loader configuration or OpenCL implementation is replaced.
set -eu
out=${1:?new output directory}
mkdir "$out"
out=$(cd "$out" && pwd)
cd "$(dirname "$0")/../.."
src=bin/lxe/linux
cc=${CC:-cc}
glflags=
if [ "${GRID_GLX:-0}" = 1 ]; then
    glflags="-DGRID_GLX -lGL"
fi
"${CLANG:-clang}" -target spirv64 -cl-std=CL1.2 -O2 -c tests/compat/linux_grid_il.cl -o "$out/kernel.spv"
spirv-val "$out/kernel.spv"
python3 - "$out/kernel.spv" >"$out/kernel_il.h" <<'PY'
from pathlib import Path
import sys
print("static const unsigned char kernel_il[] = {")
print(",".join(str(b) for b in Path(sys.argv[1]).read_bytes()))
print("};")
PY
"$cc" -std=c11 -O2 -Wall -Wextra -Werror -fPIC -shared -pthread -Wl,-Bsymbolic,-z,defs \
    -fvisibility=hidden "$src/compute/queue/icd.c" "$src/compute/opencl.c" \
    "$src/vulkan/compute.c" $glflags -o "$out/libanyos_cl.so"
"$cc" -std=c11 -O2 -Wall -Wextra -Werror -I"$out" -DTEST_GRID_IL \
    tests/compat/linux_opencl.c -lOpenCL -o "$out/loaderprobe"
"$cc" -std=c11 -O2 -Wall -Wextra -Werror -pthread tests/compat/lxe_cl_objects.c \
    "$src/compute/opencl.c" "$src/vulkan/compute.c" $glflags -o "$out/check-objects"
"$out/check-objects"
if [ -n "$glflags" ]; then
    "$cc" -std=c11 -O2 -Wall -Wextra -Werror -I"$out" tests/compat/lxe_cl_glx.c \
        -lOpenCL -lGL -lX11 -o "$out/glxprobe"
fi
mkdir "$out/vendors"
printf '%s\n' /opt/anyos-cl/libanyos_cl.so > "$out/vendors/anyos.icd"
