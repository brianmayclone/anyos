#!/bin/sh
# SPDX-License-Identifier: MIT
# Linux x86-64. Requires Vulkan development files and glslangValidator.
set -eu
cd "$(dirname "$0")/../.."
work=$(mktemp -d /tmp/lxe-vk-icd.XXXXXXXX)
trap 'rm -r -- "$work"' EXIT
src=bin/lxe/linux/vulkan
test=tests/compat/lxe_vk_icd.c
cc=${CC:-cc}
glslangValidator -V tests/compat/linux_vulkan.comp --vn shader -o "$work/linux_vulkan_spv.h"
glslangValidator -V tests/compat/lxe_vk_icd.comp --vn params -o "$work/params.h"
"$cc" -std=c11 -O2 -Wall -Wextra -Werror -fPIC -fvisibility=hidden \
    -Dsyscall=test_gpu_syscall -c "$src/compute.c" -o "$work/compute.o"
"$cc" -std=c11 -O2 -Wall -Wextra -Werror -fPIC -shared -fvisibility=hidden \
    -Wl,-Bsymbolic -Wl,-z,defs -DTEST_TRANSPORT "$src/icd.c" "$work/compute.o" "$test" \
    -o "$work/libanyos_vk.so"
"$cc" -std=c11 -O2 -Wall -Wextra -Werror -I"$work" "$test" -lvulkan -o "$work/client"
sed "s|/usr/local/lib/libanyos_vk.so|$work/libanyos_vk.so|" "$src/anyos.json" > "$work/anyos.json"
# Scope discovery to this process and this manifest. No hardware ICD is used.
export VK_DRIVER_FILES="$work/anyos.json" VK_ICD_FILENAMES="$work/anyos.json"
export VK_LOADER_LAYERS_DISABLE='~implicit~' NODEVICE_SELECT=1 XDG_RUNTIME_DIR="$work"
unset VK_INSTANCE_LAYERS LXE_TEST_NO_DEVICE LXE_TEST_LEGACY
"$work/client"
LXE_TEST_LEGACY=1 "$work/client"
LXE_TEST_NO_DEVICE=1 "$work/client"
