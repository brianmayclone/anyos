// SPDX-License-Identifier: MIT
// Run one offline-compiled, one-dimensional, in-place uint program on Grid.
// No graphics context, OpenCL device registration or software fallback.
#include "opencl.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void *read_words(const char *path, long limit, size_t *bytes) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    long n = fseek(f, 0, SEEK_END) == 0 ? ftell(f) : -1;
    void *p = NULL;
    if (n > 0 && n <= limit && n % 4 == 0 && !fseek(f, 0, SEEK_SET)) {
        p = malloc(n);
        if (p && fread(p, 1, n, f) != (size_t)n) {
            free(p);
            p = NULL;
        }
    }
    fclose(f);
    if (p) *bytes = n;
    return p;
}

static unsigned width(const char *s) {
    unsigned n = 0;
    for (; *s; ++s) {
        if (*s < '0' || *s > '9') return 0;
        n = n * 10 + (*s - '0');
        if (n > 256) return 0;
    }
    return n;
}

int main(int argc, char **argv) {
    int cl = argc == 7 && !strcmp(argv[1], "cl");
    if (!cl && !(argc == 5 && !strcmp(argv[1], "gl"))) {
        fputs("Usage: lxe-grid cl kernel.spv input.u32 output.u32 entry local_width\n"
              "       lxe-grid gl shader.spv input.u32 output.u32\n"
              "Grid v1 executes a restricted subset of SPIR-V on one uint buffer.\n", stderr);
        return 2;
    }
    size_t bytes;
    uint32_t *il = read_words(argv[2], 65536, &bytes);
    if (!il) {
        fputs("Cannot read SPIR-V module (maximum 64 KiB, whole words required)\n", stderr);
        return 2;
    }
    struct anyos_vk_module m = {0};
    int ok = cl ? anyos_cl_compile(&m.program, il, bytes, argv[5], width(argv[6]))
                : anyos_vk_compile(&m, il, bytes) && !m.push.mask && !m.spec_count;
    free(il);
    if (!ok) {
        fputs("Unsupported Grid v1 program, entry or local width\n", stderr);
        return 2;
    }
    uint32_t *data = read_words(argv[3], 16 << 20, &bytes);
    unsigned local = m.program.words[1];
    if (!data || !local || bytes % (4u * local) || bytes / (4u * local) > 65535) {
        fputs("Expected 1..65535 complete groups of uint input (maximum 16 MiB)\n", stderr);
        free(data);
        return 2;
    }
    struct anyos_vk_adapter adapter;
    if (!anyos_vk_available(&adapter) ||
        !anyos_vk_dispatch(&m.program, data, bytes, bytes / (4u * local))) {
        fputs("Native Grid unavailable or dispatch failed\n", stderr);
        free(data);
        return 1;
    }
    FILE *out = fopen(argv[4], "wbx");
    if (!out) {
        perror("Cannot create new output file");
        free(data);
        return 1;
    }
    ok = fwrite(data, 1, bytes, out) == bytes;
    free(data);
    if (fclose(out) || !ok) {
        fputs("Incomplete output write\n", stderr);
        return 1;
    }
    printf("Grid v1 completed %zu words (virtual=%u)\n", bytes / 4, adapter.is_virtual);
    return 0;
}
