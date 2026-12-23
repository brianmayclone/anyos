#!/usr/bin/env bash
# Runs nvidia_picture.c on the host, with the headers of the unpacked source.
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
source=$(ls -d "${1:-$root/build/nvidia}"/open-gpu-kernel-modules-*/src | tail -n 1)
flags=(-U__linux__ -Ulinux -std=gnu11 -g -fsanitize=address,undefined -Wall -Wno-unused-parameter "-I$root/drivers/module/include"
       -include "$source/common/sdk/nvidia/inc/cpuopsys.h" -DNVRM -DNV_KERNEL_INTERFACE_LAYER -D_LANGUAGE_C)
for path in nvidia/arch/nvalloc/unix/include common/sdk/nvidia/inc common/shared/inc common/inc \
            nvidia/inc nvidia/generated nvidia/arch/nvalloc/common/inc nvidia/interface \
            nvidia/inc/kernel nvidia-modeset/os-interface/include nvidia-modeset/kapi/interface \
            nvidia-modeset/interface common/unix/common/utils/interface common/unix/common/inc \
            common/modeset; do
  flags+=(-isystem "$source/$path")
done
program=$(mktemp)
trap 'rm -f "$program"' EXIT
"${CC:-gcc}" "${flags[@]}" "$root/tests/graphics/nvidia_picture.c" -o "$program"
"$program"
