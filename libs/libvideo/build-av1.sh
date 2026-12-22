#!/bin/sh
# SPDX-License-Identifier: MIT
# Build the decoder only. No host threading/affinity, no AVX state or runtime CPU probe.
set -eu
src=$1
out=$2
cmake -G Ninja -S "$src" -B "$out/aom-build" \
    -DCMAKE_C_COMPILER=clang -DCMAKE_BUILD_TYPE=Release -DCMAKE_POSITION_INDEPENDENT_CODE=ON \
    -DCMAKE_C_FLAGS='-ffreestanding -fno-stack-protector -ffunction-sections -fdata-sections -mno-red-zone -fno-asynchronous-unwind-tables' \
    -DCMAKE_INSTALL_PREFIX="$out/aom" -DCMAKE_INSTALL_LIBDIR=lib \
    -DENABLE_TESTS=0 -DENABLE_TOOLS=0 -DENABLE_DOCS=0 -DENABLE_EXAMPLES=0 \
    -DCONFIG_MULTITHREAD=0 -DCONFIG_AV1_ENCODER=0 -DCONFIG_LIBYUV=0 \
    -DDECODE_WIDTH_LIMIT=4096 -DDECODE_HEIGHT_LIMIT=2304 \
    -DCONFIG_RUNTIME_CPU_DETECT=0 -DENABLE_AVX2=0 -DENABLE_AVX=0 \
    -DENABLE_SSE3=0 -DENABLE_SSE4_1=0 -DENABLE_SSE4_2=0 -DENABLE_SSSE3=0
cmake --build "$out/aom-build" --target install --parallel "${JOBS:-8}"
