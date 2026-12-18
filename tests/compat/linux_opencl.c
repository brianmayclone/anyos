// SPDX-License-Identifier: MIT
// Compare an integer grid against OpenCL C via the real Linux ICD loader.
// The optional native dispatch is a separate prerequisite, never a fallback.
#define _DEFAULT_SOURCE
#ifdef TEST_GRID_IL
#define CL_USE_DEPRECATED_OPENCL_1_2_APIS
#define CL_TARGET_OPENCL_VERSION 300
#else
#define CL_TARGET_OPENCL_VERSION 120
#endif
#include <CL/cl.h>
#include <CL/cl_ext.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define CHECK(call) do { \
    cl_int result = (call); \
    if (result != CL_SUCCESS) { \
        fprintf(stderr, "LXE_CL_ERROR %s = %d\n", #call, result); \
        exit(1); \
    } \
} while (0)

enum { LOCAL = 64, N = 4096, BYTES = (N + 1) * sizeof(cl_uint) };
#ifdef TEST_GRID_IL
#include "kernel_il.h"
#else
static const char *source =
    "__kernel void transform(__global uint *p) {"
    "    uint i = get_global_id(0);"
    "    p[i] = (p[i] * 17u + i) ^ 0x81008001u;"
    "}";

#endif

static cl_uint input(cl_uint i) {
    return 0x80000007u + i * 0x1234567u;
}

static void verify(const cl_uint *data) {
    for (cl_uint i = 0; i <= N; ++i) {
        cl_uint expected = input(i);
        if (i < N) expected = (expected * 17u + i) ^ 0x81008001u;
        if (data[i] != expected) {
            fprintf(stderr, "word %u expected %08x got %08x\n", i, expected, data[i]);
            exit(1);
        }
    }
}

static void native_grid(void) {
    enum { LXE_GPU = 0x41594750, GRID = 16 };
    // Grid v1: r0 = global index, r1 = input. See libs/libgpu_abi/src/grid.rs.
    const uint32_t program[] = {
        0x31444741, LOCAL, 6,
        0, 17,                       // r2
        3 | (1 << 8) | (2 << 16), 0, // r3 = r1 * r2
        1 | (3 << 8), 0,             // r4 = r3 + r0
        0, 0x81008001u,              // r5
        4 | (4 << 8) | (5 << 16), 0  // r6 = r4 ^ r5
    };
    cl_uint data[N + 1];
    for (cl_uint i = 0; i <= N; ++i) data[i] = input(i);
    if (syscall(LXE_GPU, 0L) != GRID ||
        syscall(LXE_GPU, (long)GRID, program, (long)(sizeof(program) / sizeof(*program)),
                data, ((uint64_t)(N / LOCAL) << 32) | BYTES) != 0) {
        fprintf(stderr, "LXE_GRID_UNAVAILABLE_OR_FAILED\n");
        exit(1);
    }
    verify(data);
    puts("LXE_GRID_OK words=4096 guard=ok");
}

#ifdef TEST_GRID_IL
static void narrow(cl_context ctx, cl_command_queue q, const void *il, size_t bytes,
                   size_t stride) {
    cl_int rc;
    cl_program p = clCreateProgramWithIL(ctx, il, bytes, &rc);
    CHECK(rc);
    CHECK(clBuildProgram(p, 0, NULL, NULL, NULL, NULL));
    cl_kernel k = clCreateKernel(p, "narrow", &rc);
    CHECK(rc);
    unsigned char data[2*N + 3];
    memset(data, 0xfe, sizeof(data));
    const size_t size = N * stride + 3, local = LOCAL, global = N;
    cl_mem m = clCreateBuffer(ctx, CL_MEM_COPY_HOST_PTR, size, data, &rc);
    CHECK(rc);
    CHECK(clSetKernelArg(k, 0, sizeof(m), &m));
    size_t too_many = global + local;
    if (clEnqueueNDRangeKernel(q, k, 1, NULL, &too_many, &local, 0, NULL, NULL)
            != CL_INVALID_GLOBAL_WORK_SIZE) exit(1);
    for (unsigned pass = 1; pass <= 2; pass++) {
        CHECK(clEnqueueNDRangeKernel(q, k, 1, NULL, &global, &local, 0, NULL, NULL));
        CHECK(clEnqueueReadBuffer(q, m, CL_TRUE, 0, size, data, 0, NULL, NULL));
        for (unsigned i = 0; i < N; i++) {
            uint32_t expected = 0xfefe + pass * i;
            if (memcmp(data + i * stride, &expected, stride)) exit(1);
        }
        for (size_t i = N * stride; i < size; i++) if (data[i] != 0xfe) exit(1);
    }
    CHECK(clReleaseMemObject(m));
    CHECK(clReleaseKernel(k));
    CHECK(clReleaseProgram(p));
    printf("LXE_CL_NARROW_OK stride=%zu passes=2 elements=4096 guards=ok\n", stride);
}
#endif

static void run(cl_platform_id platform, cl_device_id device) {
    char name[512];
    cl_device_type type;
    cl_bool images;
    CHECK(clGetDeviceInfo(device, CL_DEVICE_NAME, sizeof(name), name, NULL));
    CHECK(clGetDeviceInfo(device, CL_DEVICE_TYPE, sizeof(type), &type, NULL));
    CHECK(clGetDeviceInfo(device, CL_DEVICE_IMAGE_SUPPORT, sizeof(images), &images, NULL));
    printf("LXE_CL_DEVICE type=%llu images=%u name=%s\n", (unsigned long long)type, images, name);
    if (!(type & CL_DEVICE_TYPE_GPU) || (type & CL_DEVICE_TYPE_CPU)) exit(1);

    cl_int status;
    const cl_context_properties props[] = {
        CL_CONTEXT_PLATFORM, (cl_context_properties)platform,
#ifdef TEST_GRID_IL
        CL_CONTEXT_INTEROP_USER_SYNC, CL_TRUE,
#endif
        0
    };
    cl_context context = clCreateContext(props, 1, &device, NULL, NULL, &status);
    CHECK(status);
#ifdef TEST_GRID_IL
    // A client may release the platform-owned device after context
    // creation. Exercise both ICD entries before using it again below.
    CHECK(clRetainDevice(device));
    CHECK(clReleaseDevice(device));
    CHECK(clReleaseDevice(device));
    cl_uint refs = 0;
    CHECK(clGetDeviceInfo(device, CL_DEVICE_REFERENCE_COUNT, sizeof(refs), &refs, NULL));
    if (refs != 1) exit(1);
    cl_context_properties copy[sizeof(props)/sizeof(props[0])];
    size_t bytes = 0;
    CHECK(clGetContextInfo(context, CL_CONTEXT_PROPERTIES, sizeof(copy), copy, &bytes));
    if (bytes != sizeof(props) || memcmp(copy, props, bytes)) exit(1);
    copy[2] = CL_CONTEXT_PLATFORM;
    copy[3] = (cl_context_properties)platform;
    if (clCreateContext(copy, 1, &device, NULL, NULL, &status) || status != CL_INVALID_PROPERTY)
        exit(1);
#endif
    cl_command_queue queue = clCreateCommandQueue(context, device, 0, &status);
    CHECK(status);
#ifdef TEST_GRID_IL
    const char *unsupported = "__kernel void f() {}";
    if (clCreateProgramWithSource(context, 1, &unsupported, NULL, &status) ||
        status != CL_COMPILER_NOT_AVAILABLE) exit(1);
    cl_program program = clCreateProgramWithIL(context, kernel_il, sizeof(kernel_il), &status);
#else
    cl_program program = clCreateProgramWithSource(context, 1, &source, NULL, &status);
#endif
    CHECK(status);
    status = clBuildProgram(program, 1, &device, NULL, NULL, NULL);
    if (status != CL_SUCCESS) {
        size_t bytes = 0;
        clGetProgramBuildInfo(program, device, CL_PROGRAM_BUILD_LOG, 0, NULL, &bytes);
        char *log = bytes && bytes <= 65536 ? calloc(bytes, 1) : NULL;
        if (log && !clGetProgramBuildInfo(program, device, CL_PROGRAM_BUILD_LOG, bytes, log, NULL))
            fprintf(stderr, "%.*s\n", (int)bytes, log);
        free(log);
        CHECK(status);
    }
    cl_kernel kernel = clCreateKernel(program, "transform", &status);
    CHECK(status);
    cl_mem buffer = clCreateBuffer(context, CL_MEM_READ_WRITE, BYTES, NULL, &status);
    CHECK(status);
    CHECK(clSetKernelArg(kernel, 0, sizeof(buffer), &buffer));
    const size_t global = N, local = LOCAL;
    cl_uint in[N + 1], out[N + 1] = {0};
    for (cl_uint i = 0; i <= N; ++i) in[i] = input(i);
    cl_event events[3];
#ifdef TEST_GRID_IL
    if (clEnqueueReadBuffer(queue, buffer, CL_TRUE, SIZE_MAX, 4, out, 0, NULL, NULL)
            != CL_INVALID_VALUE) exit(1);
    if (clEnqueueWriteBuffer(queue, buffer, CL_FALSE, 0, BYTES, in, 1, NULL, NULL)
            != CL_INVALID_EVENT_WAIT_LIST) exit(1);
    size_t invalid = LOCAL - 1;
    if (clEnqueueNDRangeKernel(queue, kernel, 1, NULL, &global, &invalid, 0, NULL, NULL)
            != CL_INVALID_WORK_GROUP_SIZE) exit(1);
#endif
    CHECK(clEnqueueWriteBuffer(queue, buffer, CL_FALSE, 0, BYTES, in, 0, NULL, &events[0]));
    CHECK(clEnqueueNDRangeKernel(queue, kernel, 1, NULL, &global, &local, 1, events, &events[1]));
    CHECK(clEnqueueReadBuffer(queue, buffer, CL_FALSE, 0, BYTES, out, 1, &events[1], &events[2]));
    CHECK(clWaitForEvents(1, &events[2]));
    for (int i = 0; i < 3; ++i) {
        cl_int state;
        CHECK(clGetEventInfo(events[i], CL_EVENT_COMMAND_EXECUTION_STATUS, sizeof(state), &state, NULL));
        if (state != CL_COMPLETE) exit(1);
        CHECK(clReleaseEvent(events[i]));
    }
    verify(out);
#ifdef TEST_GRID_IL
    // Exercise both transfer directions through an alias of the actual
    // Grid buffer. Verify the untouched guard through the buffer API.
    cl_image_format format = {CL_R, CL_UNSIGNED_INT32};
    cl_image_desc desc = {.image_type = CL_MEM_OBJECT_IMAGE2D, .image_width = 64,
                          .image_height = 64, .buffer = buffer};
    cl_mem view = clCreateImage(context, CL_MEM_READ_WRITE, &format, &desc, NULL, &status);
    CHECK(status);
    const size_t start[] = {0, 0, 0}, region[] = {64, 64, 1};
    memset(out, 0, sizeof(out));
    CHECK(clEnqueueWriteImage(queue, view, CL_FALSE, start, region, 0, 0, in, 0, NULL, &events[0]));
    CHECK(clEnqueueNDRangeKernel(queue, kernel, 1, NULL, &global, &local, 1, events, &events[1]));
    CHECK(clEnqueueReadImage(queue, view, CL_TRUE, start, region, 0, 0, out, 1, &events[1], &events[2]));
    CHECK(clEnqueueReadBuffer(queue, buffer, CL_TRUE, N * sizeof(*out), sizeof(*out),
                              &out[N], 1, &events[2], NULL));
    verify(out);
    for (unsigned i = 0; i < 3; ++i) CHECK(clReleaseEvent(events[i]));
    CHECK(clReleaseMemObject(view));
    puts("LXE_CL_IMAGE_VIEW_OK width=64 height=64 guard=ok");
#endif
    CHECK(clReleaseMemObject(buffer));
    CHECK(clReleaseKernel(kernel));
    CHECK(clReleaseProgram(program));
#ifdef TEST_GRID_IL
    narrow(context, queue, uchar_il, sizeof(uchar_il), 1);
    narrow(context, queue, ushort_il, sizeof(ushort_il), 2);
#endif
    CHECK(clReleaseCommandQueue(queue));
    CHECK(clReleaseContext(context));
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc == 2 && !strcmp(argv[1], "--grid")) native_grid();
    else if (argc != 1) return 2;
    cl_uint count = 0, tested = 0;
    cl_int status = clGetPlatformIDs(0, NULL, &count);
    if (status == CL_PLATFORM_NOT_FOUND_KHR || (!status && !count)) {
        puts("LXE_CL_NO_PLATFORM");
        return 3;
    }
    CHECK(status);
    cl_platform_id *platforms = calloc(count, sizeof(*platforms));
    if (!platforms) return 1;
    CHECK(clGetPlatformIDs(count, platforms, NULL));
    for (cl_uint i = 0; i < count; ++i) {
        char name[512];
        CHECK(clGetPlatformInfo(platforms[i], CL_PLATFORM_NAME, sizeof(name), name, NULL));
        printf("LXE_CL_PLATFORM name=%s\n", name);
        cl_uint n = 0;
        status = clGetDeviceIDs(platforms[i], CL_DEVICE_TYPE_GPU, 0, NULL, &n);
        if (status == CL_DEVICE_NOT_FOUND) continue;
        CHECK(status);
        if (!n) continue;
        cl_device_id *devices = calloc(n, sizeof(*devices));
        if (!devices) return 1;
        CHECK(clGetDeviceIDs(platforms[i], CL_DEVICE_TYPE_GPU, n, devices, NULL));
        for (cl_uint j = 0; j < n; ++j) {
            run(platforms[i], devices[j]);
            ++tested;
        }
        free(devices);
    }
    free(platforms);
    if (!tested) {
        puts("LXE_CL_NO_GPU");
        return 4;
    }
    printf("LXE_CL_OK gpu=%u words=%u guard=ok\n", tested, N);
    return 0;
}
