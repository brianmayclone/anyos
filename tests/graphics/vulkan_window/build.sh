#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# build.sh OUTPUT: the program for anyOS. Needs glslangValidator and a finished
# anyOS build, whose tools and compiler settings it uses.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(realpath "$here/../../..") out=$(realpath -m "$1")
work=${WORK:-$root/build/vulkan-window}
mkdir -p "$work"
for shader in vert frag; do
    glslangValidator -V --target-env vulkan1.1 "$here/src/scene.$shader" -o "$work/scene.$shader.spv" >/dev/null
done
cd "$root"
SHADERS=$work cargo build --release --quiet --manifest-path "$here/Cargo.toml" --target "$root/x86_64-anyos-user.json" --target-dir "$work/target" \
    -Zbuild-std=core,alloc -Zbuild-std-features=compiler-builtins-mem --config "target.x86_64-anyos-user.rustflags=['-Clink-arg=-T$root/libs/stdlib/link.ld','-Awarnings']"
build/buildsystem/anyelf bin "$work/target/x86_64-anyos-user/release/vulkanwindow.elf" "$out"
