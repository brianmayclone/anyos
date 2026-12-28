#!/bin/sh
# Host tests of everything Forger's picture depends on, four at a time.
cd "$(dirname "$0")/../.." || exit 1
d=$PWD/build/check/tests
mkdir -p "$d"
export d
{
    ls tests/graphics/forger.rs tests/graphics/forger_access.rs tests/graphics/forger_rules.rs tests/graphics/forger_orders.rs tests/graphics/forger_retry.rs tests/graphics/forger_saver.rs tests/graphics/forger_physics.rs tests/graphics/forger_life.rs tests/graphics/forger_fireworks.rs tests/graphics/forger_flood.rs tests/graphics/forger_gait.rs tests/graphics/forger_ice.rs tests/graphics/forger_rest.rs tests/graphics/forger_lines.rs tests/graphics/forger_learn.rs tests/graphics/forger_lessons.rs tests/graphics/forger_places.rs tests/graphics/forger_market.rs tests/graphics/forger_finds.rs tests/graphics/forger_land.rs tests/graphics/forger_line.rs tests/graphics/forger_portal.rs tests/graphics/forger_net.rs tests/graphics/forger_crew.rs tests/graphics/forger_saves.rs tests/graphics/forger_bag.rs tests/graphics/forger_circuit.rs tests/graphics/forger_machines.rs tests/graphics/forger_chase.rs tests/graphics/forger_focus.rs tests/graphics/forger_gale.rs tests/graphics/forger_waters.rs tests/graphics/forger_reactor.rs tests/graphics/forger_plant.rs tests/graphics/forger_steam.rs tests/graphics/forger_tokamak.rs tests/graphics/forger_ring.rs tests/graphics/forger_way.rs tests/graphics/forger_distant.rs tests/graphics/forger_craft.rs tests/graphics/forger_home.rs tests/graphics/forger_farm.rs tests/graphics/forger_angling.rs tests/graphics/forger_fire.rs tests/graphics/forger_torches.rs tests/graphics/forger_hunt.rs tests/graphics/forger_lab.rs tests/graphics/forger_diving.rs tests/graphics/forger_plants.rs tests/graphics/forger_relief.rs tests/graphics/forger_shade.rs tests/graphics/forger_homes.rs tests/graphics/forger_story.rs tests/graphics/forger_skin.rs tests/graphics/forger_train.rs tests/graphics/forger_express.rs tests/graphics/forger_visuals.rs tests/graphics/gpu_shaders.rs \
        tests/graphics/shader_execution.rs tests/graphics/shader_jit.rs tests/graphics/gl_framebuffer.rs tests/graphics/gl_targets.rs tests/graphics/gl_shadow_size.rs \
        tests/graphics/virgl_commands.rs tests/graphics/gpu_surface.rs \
        tests/graphics/gpu_subimages.rs tests/graphics/gpu_contexts.rs \
        tests/graphics/glassy_native.rs
    echo libgpu
} | xargs -P 4 -I{} sh -c '
    n=$(basename "{}" .rs)
    if [ "$n" = libgpu ]; then
        (cd /tmp && nice cargo +stable test --release -j2 --target-dir "$d/libgpu" --manifest-path "$OLDPWD/libs/libgpu/Cargo.toml" --lib)
    else
        nice rustc +stable --edition 2021 -O --test "{}" -o "$d/$n" -Awarnings && "$d/$n"
    fi > "$d/$n.log" 2>&1 && r=ok || r=FAILED
    echo "$r $n: $(grep "^test result" "$d/$n.log" | cut -d. -f2 | head -1)"
' | sort
