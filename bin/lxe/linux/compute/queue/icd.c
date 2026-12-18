// SPDX-License-Identifier: MIT
// Synchronous, in-order Linux OpenCL loader dispatch for Grid v1. A
// completed event owns its queue. Each queue, kernel and buffer owns its
// context. The first pointer of every handle is the ICD dispatch table.
#define CL_USE_DEPRECATED_OPENCL_1_1_APIS
#define CL_TARGET_OPENCL_VERSION 300
#include <CL/cl.h>
#include "../opencl.h"
#include <CL/cl_icd.h>
#include <pthread.h>
#include <limits.h>
#include <stddef.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>

static const cl_icd_dispatch ops;
// Row pitches in pixels. Even one-byte channels start on a fundamental
// alignment boundary in a buffer-backed image.
enum { IMAGE_PITCH_PIXELS = _Alignof(max_align_t) };
enum kind { CONTEXT, QUEUE, MEMORY, KERNEL, EVENT, PROGRAM };
struct header {
    const cl_icd_dispatch *dispatch;
    enum kind kind;
    atomic_uint refs;
};
struct _cl_context {
    struct header h;
    pthread_mutex_t lock;
    cl_context_properties properties[9];
    void *display, *gl;
    size_t property_bytes;
};
struct _cl_command_queue { struct header h; cl_context ctx; };
struct _cl_mem {
    struct header h;
    cl_context ctx;
    cl_mem_flags flags;
    size_t size;
    cl_GLuint gl_name;
    cl_mem next;
    int owned;
    // A view retains its backing buffer. No shadow copy or separate GPU
    // allocation is introduced by an image handle.
    cl_mem backing;
    cl_image_format format;
    size_t width, height, pitch, pixel;
    // calloc provides fundamental alignment. Keep the payload aligned
    // independently of the size and ordering of the ICD metadata.
    _Alignas(max_align_t) unsigned char data[];
};
struct _cl_program {
    struct header h;
    cl_context ctx;
    size_t bytes;
    _Atomic cl_build_status status;
    const char *entry;
    unsigned stride;
    struct anyos_vk_program compiled;
    uint32_t il[];
};
struct _cl_kernel {
    struct header h;
    cl_program owner;
    cl_context ctx;
    struct anyos_vk_program program;
    cl_mem buffer;
};
struct _cl_event { struct header h; cl_command_queue queue; cl_command_type type; };

static int valid(const void *p, enum kind k) {
    const struct header *h = p;
    return h && h->dispatch == &ops && h->kind == k;
}
static void init(struct header *h, enum kind k) {
    h->dispatch = &ops;
    h->kind = k;
    atomic_init(&h->refs, 1);
}
#define LIFETIME(type, kind, err, cleanup) \
    static cl_int retain_##type(type x) { \
        if (!valid(x, kind)) return err; \
        atomic_fetch_add(&x->h.refs, 1); \
        return CL_SUCCESS; \
    } \
    static cl_int release_##type(type x) { \
        if (!valid(x, kind)) return err; \
        if (atomic_fetch_sub(&x->h.refs, 1) == 1) { cleanup; free(x); } \
        return CL_SUCCESS; \
    }
LIFETIME(cl_context, CONTEXT, CL_INVALID_CONTEXT, pthread_mutex_destroy(&x->lock))
LIFETIME(cl_command_queue, QUEUE, CL_INVALID_COMMAND_QUEUE, release_cl_context(x->ctx))
static cl_int release_cl_mem(cl_mem);
#ifdef GRID_GLX
static void forget_gl(cl_mem m);
#endif
static void free_memory(cl_mem m) {
#ifdef GRID_GLX
    forget_gl(m);
#endif
    if (m->backing) release_cl_mem(m->backing);
    release_cl_context(m->ctx);
}
LIFETIME(cl_mem, MEMORY, CL_INVALID_MEM_OBJECT, free_memory(x))
LIFETIME(cl_program, PROGRAM, CL_INVALID_PROGRAM, release_cl_context(x->ctx))
LIFETIME(cl_kernel, KERNEL, CL_INVALID_KERNEL, release_cl_program(x->owner))
LIFETIME(cl_event, EVENT, CL_INVALID_EVENT, release_cl_command_queue(x->queue))
#undef LIFETIME

static cl_context lxe_grid_context(void) {
    cl_context ctx = calloc(1, sizeof(*ctx));
    if (!ctx) return NULL;
    if (pthread_mutex_init(&ctx->lock, NULL)) {
        free(ctx);
        return NULL;
    }
    init(&ctx->h, CONTEXT);
    return ctx;
}

static cl_command_queue lxe_grid_queue(cl_context ctx) {
    if (!valid(ctx, CONTEXT)) return NULL;
    cl_command_queue q = malloc(sizeof(*q));
    if (!q) return NULL;
    init(&q->h, QUEUE);
    retain_cl_context(ctx);
    q->ctx = ctx;
    return q;
}

static cl_mem create(cl_context ctx, cl_mem_flags flags, size_t size, void *ptr, cl_int *error) {
    cl_int rc = CL_SUCCESS;
    cl_mem m = NULL;
    if (!valid(ctx, CONTEXT)) rc = CL_INVALID_CONTEXT;
    else if (!size || size > (16u << 20)) rc = CL_INVALID_BUFFER_SIZE;
    else if (flags & ~(cl_mem_flags)(CL_MEM_READ_WRITE | CL_MEM_COPY_HOST_PTR))
        rc = CL_INVALID_VALUE;
    else if (!!ptr != !!(flags & CL_MEM_COPY_HOST_PTR)) rc = CL_INVALID_HOST_PTR;
    else if (!(m = calloc(1, sizeof(*m) + size))) rc = CL_OUT_OF_HOST_MEMORY;
    else {
        init(&m->h, MEMORY);
        retain_cl_context(ctx);
        m->ctx = ctx;
        m->size = size;
        m->flags = flags | CL_MEM_READ_WRITE;
        if (ptr) memcpy(m->data, ptr, size);
    }
    if (error) *error = rc;
    return m;
}

// No pending commands are visible outside the context mutex. Only
// completed events are published, even for CL_FALSE requests.
static cl_int dependencies(cl_context ctx, cl_uint count, const cl_event *wait) {
    if (!!count != !!wait) return CL_INVALID_EVENT_WAIT_LIST;
    for (cl_uint i = 0; i < count; ++i) {
        if (!valid(wait[i], EVENT)) return CL_INVALID_EVENT_WAIT_LIST;
        if (wait[i]->queue->ctx != ctx) return CL_INVALID_CONTEXT;
    }
    return CL_SUCCESS;
}

static cl_event make_event(cl_command_queue q, cl_command_type type) {
    cl_event e = malloc(sizeof(*e));
    if (!e) return NULL;
    init(&e->h, EVENT);
    retain_cl_command_queue(q);
    e->queue = q;
    e->type = type;
    return e;
}

static cl_int transfer(cl_command_queue q, cl_mem m, cl_bool block, size_t offset, size_t n,
                       void *dst, const void *src, cl_uint count, const cl_event *wait, cl_event *out) {
    if (!valid(q, QUEUE)) return CL_INVALID_COMMAND_QUEUE;
    if (!valid(m, MEMORY) || m->backing) return CL_INVALID_MEM_OBJECT;
    if (m->ctx != q->ctx) return CL_INVALID_CONTEXT;
    if ((!dst && !src) || block > 1 || !n || offset > m->size || n > m->size - offset)
        return CL_INVALID_VALUE;
    cl_int rc = dependencies(q->ctx, count, wait);
    if (rc) return rc;
    cl_event e = out ? make_event(q, dst ? CL_COMMAND_READ_BUFFER : CL_COMMAND_WRITE_BUFFER) : NULL;
    if (out && !e) return CL_OUT_OF_HOST_MEMORY;
    pthread_mutex_lock(&q->ctx->lock);
    if (m->gl_name && !m->owned) {
        pthread_mutex_unlock(&q->ctx->lock);
        if (e) release_cl_event(e);
        return CL_INVALID_OPERATION;
    }
    if (dst) memcpy(dst, m->data + offset, n);
    else memcpy(m->data + offset, src, n);
    pthread_mutex_unlock(&q->ctx->lock);
    if (out) *out = e;
    return CL_SUCCESS;
}

static cl_int read_buffer(cl_command_queue q, cl_mem m, cl_bool b, size_t offset, size_t n,
                          void *dst, cl_uint count, const cl_event *wait, cl_event *out) {
    return transfer(q, m, b, offset, n, dst, NULL, count, wait, out);
}
static cl_int write_buffer(cl_command_queue q, cl_mem m, cl_bool b, size_t offset, size_t n,
                           const void *src, cl_uint count, const cl_event *wait, cl_event *out) {
    return transfer(q, m, b, offset, n, NULL, src, count, wait, out);
}

static cl_int set_arg(cl_kernel k, cl_uint index, size_t size, const void *ptr) {
    if (!valid(k, KERNEL)) return CL_INVALID_KERNEL;
    if (index) return CL_INVALID_ARG_INDEX;
    if (size != sizeof(cl_mem)) return CL_INVALID_ARG_SIZE;
    if (!ptr) return CL_INVALID_ARG_VALUE;
    cl_mem m;
    memcpy(&m, ptr, size);
    if (!valid(m, MEMORY) || m->backing || m->ctx != k->ctx) return CL_INVALID_MEM_OBJECT;
    // As with clSetKernelArg, callers keep the memory object alive until enqueue.
    pthread_mutex_lock(&k->ctx->lock);
    k->buffer = m;
    pthread_mutex_unlock(&k->ctx->lock);
    return CL_SUCCESS;
}

// Grid v1 uses disjoint uint lanes. Expand the active prefix for narrow
// kernels, then copy only the low bytes of completed lanes (LXE x86-64).
// Neighboring byte stores never race on a shared 32-bit read/modify/write.
static cl_int dispatch_buffer(cl_kernel k, cl_mem m, size_t items) {
    unsigned stride = k->owner->stride;
    if (!stride || items > m->size / stride) return CL_INVALID_GLOBAL_WORK_SIZE;
    unsigned groups = items / k->program.words[1];
    if (stride == 4)
        return anyos_vk_dispatch(&k->program, m->data, m->size, groups) ?
               CL_SUCCESS : CL_OUT_OF_RESOURCES;
    uint32_t *lanes = calloc(items, sizeof(*lanes));
    if (!lanes) return CL_OUT_OF_HOST_MEMORY;
    for (size_t i = 0; i < items; i++)
        memcpy(&lanes[i], m->data + i * stride, stride);
    int ok = anyos_vk_dispatch(&k->program, lanes, items * sizeof(*lanes), groups);
    if (ok)
        for (size_t i = 0; i < items; i++)
            memcpy(m->data + i * stride, &lanes[i], stride);
    free(lanes);
    return ok ? CL_SUCCESS : CL_OUT_OF_RESOURCES;
}

static cl_int enqueue(cl_command_queue q, cl_kernel k, cl_uint dim, const size_t *offset,
                      const size_t *global, const size_t *local, cl_uint count,
                      const cl_event *wait, cl_event *out) {
    if (!valid(q, QUEUE)) return CL_INVALID_COMMAND_QUEUE;
    if (!valid(k, KERNEL)) return CL_INVALID_KERNEL;
    if (k->ctx != q->ctx) return CL_INVALID_CONTEXT;
    if (dim != 1) return CL_INVALID_WORK_DIMENSION;
    if (offset && *offset) return CL_INVALID_GLOBAL_OFFSET;
    size_t width = k->program.words[1];
    if (!global || !*global || *global > width * 65535) return CL_INVALID_GLOBAL_WORK_SIZE;
    if ((local && *local != width) || *global % width) return CL_INVALID_WORK_GROUP_SIZE;
    cl_int rc = dependencies(q->ctx, count, wait);
    if (rc) return rc;
    cl_event e = out ? make_event(q, CL_COMMAND_NDRANGE_KERNEL) : NULL;
    if (out && !e) return CL_OUT_OF_HOST_MEMORY;
    pthread_mutex_lock(&q->ctx->lock);
    cl_mem m = k->buffer;
    if (!m) rc = CL_INVALID_KERNEL_ARGS;
    else if (m->gl_name && !m->owned) rc = CL_INVALID_OPERATION;
    else rc = dispatch_buffer(k, m, *global);
    pthread_mutex_unlock(&q->ctx->lock);
    if (rc && e) release_cl_event(e);
    else if (out) *out = e;
    return rc;
}

static cl_int finish(cl_command_queue q) {
    if (!valid(q, QUEUE)) return CL_INVALID_COMMAND_QUEUE;
    pthread_mutex_lock(&q->ctx->lock);
    pthread_mutex_unlock(&q->ctx->lock);
    return CL_SUCCESS;
}

static cl_int wait_events(cl_uint n, const cl_event *events) {
    if (!n || !events) return CL_INVALID_VALUE;
    if (!valid(events[0], EVENT)) return CL_INVALID_EVENT;
    cl_int rc = dependencies(events[0]->queue->ctx, n, events);
    return rc == CL_INVALID_EVENT_WAIT_LIST ? CL_INVALID_EVENT : rc;
}

static cl_int event_info(cl_event e, cl_event_info key, size_t n, void *p, size_t *actual) {
    if (!valid(e, EVENT)) return CL_INVALID_EVENT;
    cl_int status = CL_COMPLETE;
    cl_uint refs = atomic_load(&e->h.refs);
#define FIELD(x) do { \
    if (p && n < sizeof(x)) return CL_INVALID_VALUE; \
    if (p) memcpy(p, &(x), sizeof(x)); \
    if (actual) *actual = sizeof(x); \
    return CL_SUCCESS; \
} while (0)
    switch (key) {
    case CL_EVENT_CONTEXT: FIELD(e->queue->ctx);
    case CL_EVENT_COMMAND_QUEUE: FIELD(e->queue);
    case CL_EVENT_COMMAND_TYPE: FIELD(e->type);
    case CL_EVENT_COMMAND_EXECUTION_STATUS: FIELD(status);
    case CL_EVENT_REFERENCE_COUNT: FIELD(refs);
    default: return CL_INVALID_VALUE;
    }
#undef FIELD
}

#include "discovery.inc"
#include "program.inc"
#include "image.inc"

static const cl_icd_dispatch ops = {
#ifdef GRID_GLX
    .clCreateFromGLBuffer = import_gl, .clGetGLObjectInfo = gl_info,
    .clEnqueueAcquireGLObjects = acquire_gl, .clEnqueueReleaseGLObjects = release_gl,
    .clGetGLContextInfoKHR = gl_context_info,
#endif
    .clGetPlatformIDs = clIcdGetPlatformIDsKHR, .clGetPlatformInfo = clGetPlatformInfo,
    .clRetainDevice = root_device_ref, .clReleaseDevice = root_device_ref,
    .clGetDeviceIDs = devices, .clGetDeviceInfo = device_info,
    .clGetExtensionFunctionAddress = clGetExtensionFunctionAddress,
    .clGetExtensionFunctionAddressForPlatform = extension,
    .clCreateContext = context, .clCreateContextFromType = context_type,
    .clGetContextInfo = context_info, .clCreateCommandQueue = queue,
    .clCreateCommandQueueWithProperties = queue_props,
    .clGetCommandQueueInfo = queue_info, .clGetMemObjectInfo = mem_info,
    .clGetSupportedImageFormats = formats,
    .clCreateImage = image_create, .clGetImageInfo = image_info,
    .clEnqueueReadImage = image_read, .clEnqueueWriteImage = image_write,
    .clCreateProgramWithIL = from_il, .clCreateProgramWithBinary = from_binary,
    .clCreateProgramWithSource = from_source, .clBuildProgram = build,
    .clGetProgramInfo = program_info, .clGetProgramBuildInfo = build_info,
    .clRetainProgram = retain_cl_program, .clReleaseProgram = release_cl_program,
    .clCreateKernel = kernel, .clGetKernelWorkGroupInfo = workgroup,
    .clGetKernelInfo = kernel_info,
    .clRetainContext = retain_cl_context, .clReleaseContext = release_cl_context,
    .clRetainCommandQueue = retain_cl_command_queue, .clReleaseCommandQueue = release_cl_command_queue,
    .clCreateBuffer = create, .clRetainMemObject = retain_cl_mem, .clReleaseMemObject = release_cl_mem,
    .clRetainKernel = retain_cl_kernel, .clReleaseKernel = release_cl_kernel, .clSetKernelArg = set_arg,
    .clEnqueueReadBuffer = read_buffer, .clEnqueueWriteBuffer = write_buffer,
    .clEnqueueNDRangeKernel = enqueue, .clFlush = finish, .clFinish = finish,
    .clWaitForEvents = wait_events, .clGetEventInfo = event_info,
    .clRetainEvent = retain_cl_event, .clReleaseEvent = release_cl_event,
};
