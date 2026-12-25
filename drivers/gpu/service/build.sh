#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build the graphics service: build.sh DIR, the result is DIR/graphics_service.
# Needs meson, ninja and the development files of libdrm, epoxy and Vulkan.
# It is a Linux program and loads the Vulkan loader, which finds the drivers.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(realpath -m "${1:-build/graphics-service}")
mkdir -p "$work" && cd "$work"
rm -rf virglrenderer out
git -c advice.detachedHead=false clone -q --depth 1 --branch 1.2.0 https://gitlab.freedesktop.org/virgl/virglrenderer.git
# Since version 2.43 the C library has these two names itself.
sed -i '0,/^#include <pthread.h>/s//&\n#define once_flag mesa_once_flag\n#define call_once mesa_call_once/' \
    virglrenderer/src/mesa/compat/c11/threads_posix.h
git -C virglrenderer apply "$here/virglrenderer.patch"
cat >>virglrenderer/src/meson.build <<EOF
executable('graphics_service', files('$here/main.c'), link_with : libvirgl,
   dependencies : virgl_depends, include_directories : [inc_configuration, 'venus'])
EOF
meson setup out virglrenderer --buildtype=release -Dvenus=true -Dplatforms= >build.log
ninja -C out -j "${JOBS:-6}" src/graphics_service >>build.log
install -s out/src/graphics_service graphics_service
echo "ready: $work/graphics_service"
