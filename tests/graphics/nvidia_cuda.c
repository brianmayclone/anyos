/* Optional shared Linux CUDA validation of the assembled anyOS shader.
 * Launch small validation grids. No device management or context reset.
 * This exercises the CUDA driver, not the anyOS GPFIFO or firmware path.
 */
#include <cuda.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static int ok(CUresult status, const char *what) {
    if (status == CUDA_SUCCESS) return 1;
    const char *name = NULL;
    (void)cuGetErrorName(status, &name);
    fprintf(stderr, "%s failed (%d %s)\n", what, (int)status, name ? name : "");
    return 0;
}
#define CHECK(call) do { if (!ok((call), #call)) goto out; } while (0)

static int project(CUfunction fn, CUstream stream, CUdeviceptr buf, uint32_t op) {
    uint32_t rows = 5, cols = op == 1 ? 33 : 64;
    float input[64], output[8], expected[5] = {0};
    uint8_t weights[5 * 33 * 4] = {0};
    int pass = 0;
    for (unsigned c = 0; c < cols; ++c) input[c] = (float)((int)(c % 7) - 3);
    for (unsigned r = 0; r < rows; ++r) {
        for (unsigned c = 0; c < cols; ++c) {
            unsigned i = r * cols + c;
            float w;
            if (op == 1) {
                w = (float)((int)((i * 13) % 29) - 14);
                memcpy(weights + i * 4, &w, 4);
            } else {
                // Two Q8_0 blocks per row, scales +0.5 and -1.0.
                unsigned block = i / 32;
                uint16_t scale = block % 2 ? 0xbc00 : 0x3800;
                int q = (int)((i * 71) % 256) - 128;
                memcpy(weights + block * 34, &scale, 2);
                weights[block * 34 + 2 + i % 32] = (uint8_t)q;
                w = (block % 2 ? -1.0f : 0.5f) * q;
            }
            expected[r] += input[c] * w;
        }
    }
    CUdeviceptr x = buf + 768, y = buf + 1024;
    for (unsigned i = 0; i < 8; ++i) output[i] = 1234567.0f;
    CHECK(cuMemcpyHtoD(buf, weights, rows * (op == 1 ? cols * 4 : 68)));
    CHECK(cuMemcpyHtoD(x, input, cols * 4));
    CHECK(cuMemcpyHtoD(y, output, sizeof output));
    // HtoD from pageable buffers can return before the transfer finishes.
    CHECK(cuStreamSynchronize(NULL));
    void *args[] = {&buf, &x, &y, &cols, &rows, &op};
    CHECK(cuLaunchKernel(fn, 2, 1, 1, 128, 1, 1, 0, stream, args, NULL));
    CHECK(cuStreamSynchronize(stream));
    CHECK(cuMemcpyDtoH(output, y, sizeof output));
    for (unsigned i = 0; i < 8; ++i) {
        float want = i < rows ? expected[i] : 1234567.0f;
        if (output[i] != want) {
            fprintf(stderr, "op=%u row=%u got=%g expected=%g\n", op, i, output[i], want);
            goto out;
        }
    }
    printf("PASS CUDA %s %ux%u, exact CPU comparison and 3 tail guards\n",
           op == 1 ? "FP32" : "Q8_0", rows, cols);
    pass = 1;
out:
    return pass;
}

#include "nvidia_glass.h"

int main(int argc, char **argv) {
    int glass = argc == 3 && !strcmp(argv[1], "--shared-glass");
    if (argc != 3 || (!glass && strcmp(argv[1], "--shared") != 0)) {
        fprintf(stderr, "usage: nvidia_cuda --shared gemv.cubin | --shared-glass glass.cubin\n");
        return 2;
    }
    CUdevice gpu;
    CUcontext ctx = NULL;
    CUmodule mod = NULL;
    CUfunction fn;
    CUstream stream = NULL;
    CUdeviceptr buf = 0;
    int major, minor, mode, pushed = 0, retained = 0, status = 1;
    char name[256] = {0};
    CHECK(cuInit(0));
    CHECK(cuDeviceGet(&gpu, 0));
    CHECK(cuDeviceGetAttribute(&mode, CU_DEVICE_ATTRIBUTE_COMPUTE_MODE, gpu));
    CHECK(cuDeviceGetAttribute(&major, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR, gpu));
    CHECK(cuDeviceGetAttribute(&minor, CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MINOR, gpu));
    CHECK(cuDeviceGetName(name, sizeof name, gpu));
    printf("Host CUDA device 0: %s SM %d.%d, compute mode %d\n", name, major, minor, mode);
    if (mode != CU_COMPUTEMODE_DEFAULT || major != 12 || minor != 0) {
        fprintf(stderr, "Requires SM 12.0 already in shared mode. Skipping.\n");
        status = 77;
        goto out;
    }
    CHECK(cuDevicePrimaryCtxRetain(&ctx, gpu));
    retained = 1;
    CHECK(cuCtxPushCurrent(ctx));
    pushed = 1;
    CHECK(cuModuleLoad(&mod, argv[2]));
    CHECK(cuModuleGetFunction(&fn, mod, glass ? "glass" : "gemv"));
    CHECK(cuStreamCreate(&stream, CU_STREAM_NON_BLOCKING));
    CHECK(cuMemAlloc(&buf, glass ? 12 * 641 * 97 + 8 : 1280));
    if (glass) {
        if (lens(fn, stream, buf, 32, 32) && lens(fn, stream, buf, 641, 97) &&
            lens(fn, stream, buf, 533, 79)) status = 0;
        goto out;
    }
    if (project(fn, stream, buf, 1) && project(fn, stream, buf, 2)) status = 0;
out:
    if (buf && !ok(cuMemFree(buf), "cuMemFree")) status = 1;
    if (stream && !ok(cuStreamDestroy(stream), "cuStreamDestroy")) status = 1;
    if (mod && !ok(cuModuleUnload(mod), "cuModuleUnload")) status = 1;
    if (pushed && !ok(cuCtxPopCurrent(&ctx), "cuCtxPopCurrent")) status = 1;
    if (retained && !ok(cuDevicePrimaryCtxRelease(gpu), "cuDevicePrimaryCtxRelease")) status = 1;
    return status;
}
