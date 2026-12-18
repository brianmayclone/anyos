// SPDX-License-Identifier: MIT
// Compile OpenCL Kernel and OpenGL GLCompute IL in the guest. The
// --compile-only mode exercises the frontend without touching any device.
#include "opencl.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "il.h"

#define CHECK(test) do { if (!(test)) { fprintf(stderr, "failed: %s\n", #test); exit(1); } } while (0)

enum { WORDS = 4096, LOCAL = 64 };

static void check_cl(const uint32_t *s, size_t bytes, struct anyos_vk_program *out) {
    struct anyos_vk_program p;
    CHECK(anyos_cl_compile(out, s, bytes, "transform", LOCAL));
    CHECK(!anyos_cl_compile(&p, s, bytes, "other", LOCAL) && !p.count);
    CHECK(!anyos_cl_compile(&p, s, bytes, "transform", 0) && !p.count);
    CHECK(!anyos_cl_compile(&p, s, bytes, "transform", 257) && !p.count);
    CHECK(!anyos_cl_compile(&p, s, bytes - 4, "transform", LOCAL) && !p.count);
    // Misdirect the access chain to the buffer pointer instead of the lane.
    uint32_t *copy = malloc(bytes);
    CHECK(copy);
    memcpy(copy, s, bytes);
    size_t i = 5;
    while (i < bytes / 4 && (s[i] & 65535) != 70) i += s[i] >> 16;
    CHECK(i + 4 < bytes / 4);
    copy[i + 4] = s[i + 3];
    CHECK(!anyos_cl_compile(&p, copy, bytes, "transform", LOCAL) && !p.count);
    copy[i + 4] = UINT32_MAX;
    CHECK(!anyos_cl_compile(&p, copy, bytes, "transform", LOCAL) && !p.count);
    free(copy);
}

static void dispatch(const struct anyos_vk_program *p) {
    uint32_t data[WORDS + 1], ref[WORDS + 1];
    CHECK(p->words[1] == LOCAL);
    for (unsigned i = 0; i <= WORDS; ++i) {
        data[i] = 0x80000007u + i * 0x1234567u;
        ref[i] = i == WORDS ? data[i] : (data[i] * 17u + i) ^ 0x81008001u;
    }
    CHECK(anyos_vk_dispatch(p, data, sizeof(data), WORDS / LOCAL));
    CHECK(!memcmp(data, ref, sizeof(data)));
}

int main(int argc, char **argv) {
    struct anyos_vk_program cl32, cl64;
    struct anyos_vk_module gl;
    check_cl(kernel32, sizeof(kernel32), &cl32);
    check_cl(kernel64, sizeof(kernel64), &cl64);
    CHECK(anyos_vk_compile(&gl, shader, sizeof(shader)));
    CHECK(!memcmp(&cl32, &cl64, sizeof(cl32)));
    CHECK(!memcmp(&cl64, &gl.program, sizeof(cl64)));
    puts("LXE_GRID_IL_COMPILED Kernel32 Kernel64 GLCompute");
    if (argc == 2 && !strcmp(argv[1], "--compile-only")) return 0;
    CHECK(argc == 1);
    struct anyos_vk_adapter adapter;
    CHECK(anyos_vk_available(&adapter));
    dispatch(&cl32);
    dispatch(&cl64);
    dispatch(&gl.program);
    printf("LXE_GRID_IL_OK vendor=%04x device=%04x virtual=%u words=%u guard=ok\n",
           adapter.vendor, adapter.device, adapter.is_virtual, WORDS);
    return 0;
}
