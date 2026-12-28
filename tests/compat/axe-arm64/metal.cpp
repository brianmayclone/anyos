// SPDX-License-Identifier: MIT
// Test the Metal host ABI with AIR and optionally the local MSL compiler.
#include "metal.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <vulkan/vulkan.h>

// These probes use buffers owned by Metal.
// No MXE process mappings or separate Venus ICD.
extern "C" bool mi_is_in_heap_region(const void *) { abort(); }
extern "C" bool mxe_memory_of_file(const void *, uint64_t) { abort(); }
extern "C" bool mxe_memory_around(uintptr_t, uint64_t, uintptr_t *, uint64_t *) { abort(); }
#ifndef TEST_MSL
extern "C" void mxe_msl_compile(const MXESource *, MXECompiled *) { abort(); }
extern "C" void mxe_msl_free(MXECompiled *) { abort(); }
#endif
extern "C" PFN_vkVoidFunction mxe_venus_proc(VkInstance, const char *) { return nullptr; }

#define CHECK(c) do { if (!(c)) { fprintf(stderr, "Metal failure at %d: %s\n", __LINE__, #c); exit(__LINE__); } } while (0)
static uint64_t call(unsigned op, uint64_t a = 0, uint64_t b = 0, uint64_t c = 0) {
    return mxe_metal(op, a, b, c, 0, 0);
}

static void submit(uint64_t commands) {
    CHECK(call(MXE_METAL_COMMIT, commands));
    CHECK(call(MXE_METAL_WAIT, commands, 30000000000ull) == 1);
    CHECK(call(MXE_METAL_FREE, commands));
}

static uint64_t pipeline(const MXEMetalPipeline &spec) {
    char error[512] = {};
    auto handle = call(MXE_METAL_PIPELINE, uintptr_t(&spec), uintptr_t(error), sizeof error);
    if (!handle) fprintf(stderr, "%s\n", error);
    CHECK(handle);
    return handle;
}

static void compute(const void *code, size_t bytes, const char *label) {
    MXEMetalPipeline spec{};
    spec.first = {code, bytes, "group_sum"};
    MXEMetalState state{};
    state.pipeline = pipeline(spec);
    constexpr unsigned groups = 16, lanes = 32;
    MXEMetalBuffer buffer = {groups * sizeof(uint32_t)};
    auto &output = state.stages[0].buffers[0];
    output.object = call(MXE_METAL_BUFFER, uintptr_t(&buffer));
    CHECK(output.object && buffer.address && buffer.contents);
    state.group_memory[2] = lanes * sizeof(uint32_t);
    MXEMetalDispatch grid = {{groups * lanes, 1, 1}, {lanes, 1, 1}};
    uint64_t commands = call(MXE_METAL_COMMANDS);
    CHECK(commands && call(MXE_METAL_DISPATCH, commands, uintptr_t(&state), uintptr_t(&grid)));
    submit(commands);
    for (unsigned i = 0; i < groups; ++i)
        CHECK(static_cast<uint32_t *>(buffer.contents)[i] == i * lanes * lanes + lanes * (lanes - 1) / 2);
    CHECK(call(MXE_METAL_FREE, output.object) && call(MXE_METAL_FREE, state.pipeline));
    puts(label);
}

static void render(const void *code, size_t bytes) {
    // Triangle in the upper left. No pixel centre lies on its diagonal.
    const float vertices[][8] = {
        {-1,  1, 0, 1, 1, 0, 0, 1},
        { 3,  1, 0, 1, 1, 0, 0, 1},
        {-1, -1, 0, 1, 1, 0, 0, 1},
    };
    constexpr uint32_t side = 64, rgba8 = 70;
    MXEMetalTexture image = {2, rgba8, side, side, 1, 1, 1, 1, 4, 0, 0, {2, 3, 4, 5}};
    MXEMetalPass pass{};
    auto &target = pass.targets[0];
    target.texture = call(MXE_METAL_TEXTURE, uintptr_t(&image));
    CHECK(target.texture);
    target.load = 2;  // clear to opaque blue
    target.store = 1;
    target.clear[2] = target.clear[3] = 1;
    MXEMetalPipeline spec{};
    spec.first = {code, bytes, "corner_from_buffer"};
    spec.fragment = {code, bytes, "plain"};
    spec.draws = 1;
    spec.targets[0].format = rgba8;
    spec.targets[0].mask = 15;
    MXEMetalState state{};
    state.pipeline = pipeline(spec);
    MXEMetalBuffer buffer = {sizeof vertices};
    auto &input = state.stages[0].buffers[0];
    input.object = call(MXE_METAL_BUFFER, uintptr_t(&buffer));
    CHECK(input.object && buffer.contents);
    memcpy(buffer.contents, vertices, sizeof vertices);
    MXEMetalDraw draw{};
    draw.primitive = 3;
    draw.count = 3;
    draw.instances = 1;
    uint64_t commands = call(MXE_METAL_COMMANDS);
    CHECK(commands && call(MXE_METAL_PASS, commands, uintptr_t(&pass)));
    CHECK(call(MXE_METAL_DRAW, commands, uintptr_t(&state), uintptr_t(&draw)));
    CHECK(call(MXE_METAL_PASS_END, commands));
    submit(commands);
    uint32_t pixels[side][side] = {};
    MXEMetalRegion region = {0, 0, 0, side, side, 1, 0, 0, pixels, sizeof pixels[0], sizeof pixels};
    CHECK(call(MXE_METAL_COPY_OUT, target.texture, uintptr_t(&region)));
    for (unsigned y = 0; y < side; ++y)
        for (unsigned x = 0; x < side; ++x) {
            uint32_t expected = x + 2 * y + 1 < 2 * side ? 0xff0000ff : 0xffff0000;
            CHECK(pixels[y][x] == expected);
        }
    CHECK(call(MXE_METAL_FREE, input.object) && call(MXE_METAL_FREE, state.pipeline));
    CHECK(call(MXE_METAL_FREE, target.texture));
    puts("PASS Metal AIR triangle, 4096 pixels");
}

int main(int argc, char **argv) {
    char name[256];
    CHECK(argc == 2);
    CHECK(call(MXE_METAL_OPEN) && call(MXE_METAL_NAME, uintptr_t(name), sizeof name));
    printf("Metal device: %s\n", name);
    CHECK(strstr(name, "llvmpipe"));
    FILE *f = fopen(argv[1], "rb");
    static unsigned char code[65536];
    CHECK(f);
    size_t bytes = fread(code, 1, sizeof code, f);
    CHECK(bytes && feof(f));
    fclose(f);
    compute(code, bytes, "PASS Metal AIR group sums");
#ifdef TEST_MSL
    MXESource source{};
    source.text = R"(
        #include <metal_stdlib>
        using namespace metal;
        kernel void group_sum(device uint *out [[buffer(0)]],
                              threadgroup uint *scratch [[threadgroup(2)]],
                              uint i [[thread_position_in_grid]],
                              uint lane [[thread_index_in_threadgroup]],
                              uint group [[threadgroup_position_in_grid]]) {
            scratch[lane] = i;
            threadgroup_barrier(mem_flags::mem_threadgroup);
            if (lane == 0) {
                uint sum = 0;
                for (uint j = 0; j < 32; ++j) sum += scratch[j];
                out[group] = sum;
            }
        }
    )";
    MXECompiled library{};
    CHECK(call(MXE_METAL_COMPILE, uintptr_t(&source), uintptr_t(&library)));
    if (library.messages) fprintf(stderr, "%s\n", library.messages);
    CHECK(library.code && library.bytes && library.functions && strstr(library.functions, "kernel group_sum"));
    compute(library.code, library.bytes, "PASS Metal MSL group sums");
    CHECK(call(MXE_METAL_COMPILED_FREE, uintptr_t(&library)));
#endif
    render(code, bytes);
}
