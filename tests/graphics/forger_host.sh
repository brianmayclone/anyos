#!/bin/sh
# Host tests of Forger and of everything its picture depends on, four at a
# time. forger_gate needs a library and runs in noise_host.sh, forger_building
# and forger_towers are parts of forger_visuals.
cd "$(dirname "$0")/../.." || exit 1
d=$PWD/build/check/tests
mkdir -p "$d"
export d
{
    ls tests/graphics/forger*.rs | grep -v '/forger_\(gate\|building\|towers\)\.rs'
    ls tests/graphics/gpu_shaders.rs tests/graphics/shader_execution.rs \
        tests/graphics/shader_jit.rs tests/graphics/gl_framebuffer.rs tests/graphics/gl_targets.rs \
        tests/graphics/gl_shadow_size.rs tests/graphics/virgl_commands.rs \
        tests/graphics/gpu_surface.rs tests/graphics/gpu_subimages.rs tests/graphics/gpu_contexts.rs \
        tests/graphics/glassy_native.rs
    echo libgpu
} | xargs -P 4 -I{} sh -c '
    n=$(basename "{}" .rs)
    if [ "$n" = libgpu ]; then
        (cd /tmp && nice cargo +stable test --release -j2 --target-dir "$d/libgpu" --manifest-path "$OLDPWD/libs/libgpu/Cargo.toml" --lib)
    elif [ "$n" = forger_player ]; then
        nice rustc +stable --edition 2021 -O -Awarnings --crate-name libphysics --crate-type rlib \
            --cfg "feature=\"host\"" libs/libphysics/src/lib.rs -o "$d/libphysics.rlib" &&
        nice rustc +stable --edition 2021 -O --test "{}" -o "$d/$n" -Awarnings \
            --extern libphysics="$d/libphysics.rlib" && "$d/$n"
    else
        nice rustc +stable --edition 2021 -O --test "{}" -o "$d/$n" -Awarnings && "$d/$n"
    fi > "$d/$n.log" 2>&1 && r=ok || r=FAILED
    echo "$r $n: $(grep "^test result" "$d/$n.log" | cut -d. -f2 | head -1)"
' | sort
