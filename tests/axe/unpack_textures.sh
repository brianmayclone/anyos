#!/bin/sh
# unpack_textures.sh MESA GENERATED: compare the shaders of Venus for AXE with
# Mesa's own decoders. MESA is the patched source of Mesa, GENERATED its build
# folder. Runs on the processor (lavapipe), never on the graphics card.
set -e
here=$(cd "$(dirname "$0")/../.." && pwd)
mesa=$(cd "$1" && pwd); made=$(cd "$2" && pwd)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
glsl="${GLSLANG:-glslangValidator} -V --target-env spirv1.3 -S comp"
$glsl -o "$work/etc2.spv" "$here/bin/axe/runtime/venus/unpack_etc2.comp"
$glsl -DAXE_BUFFERS -o "$work/astc.spv" "$mesa/src/compiler/glsl/astc_decoder.glsl"
flags="-O2 -w -ffunction-sections -fdata-sections -DHAVE_PTHREAD -DHAVE_ENDIAN_H -DHAVE_STRUCT_TIMESPEC \
 -I$mesa/include -I$mesa/src -I$mesa/src/mesa -I$mesa/src/mapi -I$mesa/src/gallium/include -I$mesa/src/gallium/auxiliary \
 -I$made/src -I$made/src/mesa -I$made/src/util/format"
cd "$work"
cc -std=gnu11 $flags -c "$here/tests/axe/unpack_textures.c" "$mesa/src/mesa/main/texcompress_etc.c" "$mesa/src/util/half_float.c"
c++ -std=c++17 $flags -c "$mesa/src/mesa/main/texcompress_astc.cpp" \
   "$mesa/src/util/texcompress_astc_luts.cpp" "$mesa/src/util/texcompress_astc_luts_wrap.cpp"
c++ -Wl,--gc-sections -o test ./*.o -l:libvulkan.so.1 -lm
VK_ICD_FILENAMES=${ICD:-/usr/share/vulkan/icd.d/lvp_icd.json} VK_DRIVER_FILES=${ICD:-/usr/share/vulkan/icd.d/lvp_icd.json} ./test etc2.spv astc.spv
