#!/usr/bin/env bash
# Build NVIDIA's open resource manager and display core as an anyOS module.
#
#   scripts/build_nvidia_module.sh [OUTPUT_DIRECTORY]
#
# Needs clang, gcc, g++, make and binutils on x86-64 Linux. The unmodified
# source (MIT, see third_party/ORIGINS.md) is fetched once and checked. The
# result is OUTPUT_DIRECTORY/nvidia.mod. Cards also need the GSP firmware of
# exactly this version, which is not part of anyOS.
set -euo pipefail

VERSION=595.112.07
SHA256=6bf8f19b9d7fa6ca0029100fe09f8a72d413df67e08ad4428b1b358ec10d28c0
URL=https://github.com/NVIDIA/open-gpu-kernel-modules/archive/refs/tags/$VERSION.tar.gz

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
out=$(mkdir -p "${1:-$root/build/nvidia}" && cd "${1:-$root/build/nvidia}" && pwd)
glue=$root/drivers/gpu/nvidia/rm
archive=$out/$VERSION.tar.gz
source=$out/open-gpu-kernel-modules-$VERSION

if ! echo "$SHA256  $archive" | sha256sum --check --status 2>/dev/null; then
  curl --silent --show-error --fail --location --max-time 300 --output "$archive.part" "$URL"
  echo "$SHA256  $archive.part" | sha256sum --check --quiet
  mv "$archive.part" "$archive"
fi
if [ ! -f "$source/.unpacked" ]; then
  tar xzf "$archive" -C "$out"
  touch "$source/.unpacked"
fi

# Two independent builds. No user, host or date gets into the result.
jobs=${JOBS:-$(($(nproc) / 2 + 1))}
core() {
  nice make -C "$source/src/$1" -j"$jobs" TARGET_OS=Linux TARGET_ARCH=x86_64 \
    NV_BUILD_USER=anyos NV_BUILD_HOST=anyos DATE="echo" > "$out/$1.log" 2>&1 ||
    { tail -n 30 "$out/$1.log" >&2; return 1; }
}
core nvidia & rm_build=$!
core nvidia-modeset & display_build=$!
wait "$rm_build"
wait "$display_build"
rm_core=$source/src/nvidia/_out/Linux_x86_64/nv-kernel.o
display_core=$source/src/nvidia-modeset/_out/Linux_x86_64/nv-modeset-kernel.o

flags=(--target=x86_64-unknown-none -std=gnu11 -O2 -ffreestanding -fno-pic -fno-common
       -mno-red-zone -mgeneral-regs-only -mcmodel=kernel -fno-stack-protector
       -Wall -Wextra -Werror -Wno-unused-parameter "-I$root/drivers/module/include"
       -include "$source/src/common/sdk/nvidia/inc/cpuopsys.h"
       -DNVRM -DNV_KERNEL_INTERFACE_LAYER -D_LANGUAGE_C -D__NO_CTYPE)
for path in nvidia/arch/nvalloc/unix/include common/sdk/nvidia/inc common/shared/inc common/inc \
            nvidia/inc nvidia/generated nvidia/arch/nvalloc/common/inc nvidia/interface \
            nvidia/inc/kernel nvidia-modeset/os-interface/include nvidia-modeset/kapi/interface \
            nvidia-modeset/interface common/unix/common/utils/interface common/unix/common/inc \
            common/modeset; do
  flags+=(-isystem "$source/src/$path")
done
objects=()
for name in port os gpu modeset picture; do
  clang "${flags[@]}" -c "$glue/$name.c" -o "$out/$name.o"
  objects+=("$out/$name.o")
done
nm -u "$rm_core" "$display_core" |
  awk '$1 == "U" && $2 ~ /^libspdm_/ { print "\tabsent 0x56, " $2 }' | sort -u > "$out/absent-spdm.h"
clang --target=x86_64-unknown-none "-I$out" -c "$glue/absent.S" -o "$out/absent.o"
# Both cores carry this helper.
objcopy --localize-symbol=nvstatusToString "$display_core" "$out/display.o"
ld -r -d "${objects[@]}" "$out/absent.o" "$rm_core" "$out/display.o" -o "$out/nvidia.mod.part"
strip --strip-unneeded -K anyos_module_init "$out/nvidia.mod.part"

missing=$(nm -u "$out/nvidia.mod.part" | awk '$2 !~ /^ak_/ { print $2 }')
if [ -n "$missing" ]; then
  echo "Functions without an implementation:" $missing >&2
  exit 1
fi
mv "$out/nvidia.mod.part" "$out/nvidia.mod"
echo "$out/nvidia.mod"
