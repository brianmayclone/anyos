// SPDX-License-Identifier: MIT
// Included by icd.c. Discovery stays opt-in and requires real device readback.
#define EXPORT __attribute__((visibility("default")))
static struct _cl_platform_id { const cl_icd_dispatch *dispatch; } platform = { &ops };
static struct _cl_device_id { const cl_icd_dispatch *dispatch; } device = { &ops };
static pthread_once_t once = PTHREAD_ONCE_INIT;
static struct anyos_vk_adapter adapter;
static int available;

static void probe(void) {
    if (!anyos_vk_available(&adapter)) return;
    struct anyos_vk_program p = {.words = {0x31444741, 64, 2, 1 | (1 << 8), 0}, .count = 5};
    uint32_t words[65] = {0};
    if (!anyos_vk_dispatch(&p, words, sizeof(words), 1)) return;
    for (unsigned i = 0; i < 64; ++i) if (words[i] != i) return;
    available = words[64] == 0;
}

static cl_int info(const void *src, size_t len, size_t n, void *p, size_t *actual) {
    if (p && n < len) return CL_INVALID_VALUE;
    if (p && len) memcpy(p, src, len);
    if (actual) *actual = len;
    return CL_SUCCESS;
}
#define RESULT(type, value) return info(&(type){value}, sizeof(type), n, p, actual)
#define STRING(str) return info(str, strlen(str)+1, n, p, actual)
#define FAIL(code) do { if (error) *error = code; return NULL; } while (0)
#define VERSION_TEXT "anyOS Grid preview (no OpenCL version claimed)"

EXPORT cl_int clIcdGetPlatformIDsKHR(cl_uint n, cl_platform_id *out, cl_uint *count) {
    if ((out && !n) || (!out && !count)) return CL_INVALID_VALUE;
    pthread_once(&once, probe);
    if (count) *count = available;
    if (!available) return CL_PLATFORM_NOT_FOUND_KHR;
    if (out) *out = &platform;
    return CL_SUCCESS;
}

EXPORT cl_int clGetPlatformInfo(cl_platform_id id, cl_platform_info key, size_t n, void *p, size_t *actual) {
    if (id != &platform) return CL_INVALID_PLATFORM;
    switch (key) {
    case CL_PLATFORM_ICD_SUFFIX_KHR: STRING("ANYOS");
    case CL_PLATFORM_EXTENSIONS: STRING("cl_khr_icd");
    case CL_PLATFORM_NAME: STRING("anyOS Grid (restricted IL)");
    case CL_PLATFORM_VENDOR: STRING("anyOS");
    case CL_PLATFORM_VERSION: STRING(VERSION_TEXT);
    case CL_PLATFORM_PROFILE: STRING("Restricted");
    default: return CL_INVALID_VALUE;
    }
}

EXPORT void *clGetExtensionFunctionAddress(const char *name) {
    if (name && !strcmp(name, "clIcdGetPlatformIDsKHR")) return (void *)clIcdGetPlatformIDsKHR;
    return NULL;
}
static void *extension(cl_platform_id id, const char *name) {
    return id == &platform ? clGetExtensionFunctionAddress(name) : NULL;
}

static cl_int devices(cl_platform_id id, cl_device_type type, cl_uint n, cl_device_id *out, cl_uint *count) {
    if (id != &platform) return CL_INVALID_PLATFORM;
    if (!type) return CL_INVALID_DEVICE_TYPE;
    if ((out && !n) || (!out && !count)) return CL_INVALID_VALUE;
    if (!(type & (CL_DEVICE_TYPE_GPU | CL_DEVICE_TYPE_DEFAULT))) {
        if (count) *count = 0;
        return CL_DEVICE_NOT_FOUND;
    }
    if (out) *out = &device;
    if (count) *count = 1;
    return CL_SUCCESS;
}

// Only the platform-owned root device is exposed. Root handles remain
// valid for the platform lifetime and always report a reference count of one.
// Subdevices would require independent reference counts and destruction.
static cl_int root_device_ref(cl_device_id id) {
    return id == &device ? CL_SUCCESS : CL_INVALID_DEVICE;
}

static cl_int device_info(cl_device_id id, cl_device_info key, size_t n, void *p, size_t *actual) {
    if (id != &device) return CL_INVALID_DEVICE;
    switch (key) {
    case CL_DEVICE_TYPE: RESULT(cl_device_type, CL_DEVICE_TYPE_GPU);
    case CL_DEVICE_VENDOR_ID: RESULT(cl_uint, adapter.vendor);
    case CL_DEVICE_PLATFORM: RESULT(cl_platform_id, &platform);
    case CL_DEVICE_NAME: STRING(adapter.is_virtual ? "anyOS Grid (virtual GPU)" : "anyOS Grid GPU");
    case CL_DEVICE_VENDOR: STRING("anyOS");
    case CL_DEVICE_PROFILE: STRING("Restricted");
    case CL_DEVICE_VERSION: STRING(VERSION_TEXT);
    case CL_DRIVER_VERSION: STRING("Grid v1 preview");
    case CL_DEVICE_EXTENSIONS: case CL_DEVICE_OPENCL_C_VERSION: STRING("");
    case CL_DEVICE_AVAILABLE: RESULT(cl_bool, available);
    // Grid snapshots and copies the active range across the driver boundary.
    case CL_DEVICE_HOST_UNIFIED_MEMORY:
    case CL_DEVICE_IMAGE_SUPPORT: case CL_DEVICE_COMPILER_AVAILABLE:
    case CL_DEVICE_LINKER_AVAILABLE: case CL_DEVICE_ERROR_CORRECTION_SUPPORT:
        RESULT(cl_bool, CL_FALSE);
    case CL_DEVICE_ENDIAN_LITTLE: RESULT(cl_bool, CL_TRUE);
    case CL_DEVICE_MAX_WORK_ITEM_DIMENSIONS: RESULT(cl_uint, 1);
    case CL_DEVICE_MAX_WORK_ITEM_SIZES: case CL_DEVICE_MAX_WORK_GROUP_SIZE: RESULT(size_t, 256);
    case CL_DEVICE_MAX_MEM_ALLOC_SIZE: RESULT(cl_ulong, 16u << 20);
    case CL_DEVICE_MEM_BASE_ADDR_ALIGN: RESULT(cl_uint, _Alignof(max_align_t) * CHAR_BIT);
    case CL_DEVICE_ADDRESS_BITS: RESULT(cl_uint, 32);
    case CL_DEVICE_QUEUE_PROPERTIES: RESULT(cl_command_queue_properties, 0);
    case CL_DEVICE_EXECUTION_CAPABILITIES: RESULT(cl_device_exec_capabilities, CL_EXEC_KERNEL);
    case CL_DEVICE_SINGLE_FP_CONFIG: case CL_DEVICE_DOUBLE_FP_CONFIG: RESULT(cl_device_fp_config, 0);
    case CL_DEVICE_LOCAL_MEM_TYPE: RESULT(cl_device_local_mem_type, CL_NONE);
    case CL_DEVICE_LOCAL_MEM_SIZE: RESULT(cl_ulong, 0);
    case CL_DEVICE_REFERENCE_COUNT: RESULT(cl_uint, 1);
    case CL_DEVICE_PARENT_DEVICE: RESULT(cl_device_id, NULL);
    default: return CL_INVALID_VALUE;
    }
}

#ifdef GRID_GLX
#include "glx.inc"
#endif
static cl_int parse_properties(const cl_context_properties *props, void **display, void **gl,
                               size_t *length) {
    unsigned seen = 0;
    size_t words = 0;
    if (props) {
        while (props[words]) {
            if (props[words] == CL_CONTEXT_PLATFORM && !(seen & 1)) {
                if (props[words + 1] != (intptr_t)&platform) return CL_INVALID_PLATFORM;
                seen |= 1;
            } else if (props[words] == CL_CONTEXT_INTEROP_USER_SYNC && !(seen & 2)) {
                if (props[words + 1] != CL_FALSE && props[words + 1] != CL_TRUE)
                    return CL_INVALID_PROPERTY;
                seen |= 2;
#ifdef GRID_GLX
            } else if (props[words] == CL_GL_CONTEXT_KHR && !(seen & 4)) {
                *gl = (void *)props[words + 1];
                seen |= 4;
            } else if (props[words] == CL_GLX_DISPLAY_KHR && !(seen & 8)) {
                *display = (void *)props[words + 1];
                seen |= 8;
#endif
            } else return CL_INVALID_PROPERTY;
            words += 2;
        }
        ++words; // trailing zero
    }
#ifdef GRID_GLX
    if ((seen & 12) && ((seen & 12) != 12 || !current(*display, *gl)))
        return CL_INVALID_GL_SHAREGROUP_REFERENCE_KHR;
#else
    (void)display;
    (void)gl;
#endif
    *length = words;
    return CL_SUCCESS;
}
#ifdef GRID_GLX
static cl_int gl_context_info(const cl_context_properties *props, cl_gl_context_info key,
                              size_t n, void *p, size_t *actual) {
    void *display = NULL, *gl = NULL;
    size_t words = 0;
    cl_int rc = parse_properties(props, &display, &gl, &words);
    if (rc) return rc;
    if (!gl) return CL_INVALID_GL_SHAREGROUP_REFERENCE_KHR;
    if (key != CL_CURRENT_DEVICE_FOR_GL_CONTEXT_KHR && key != CL_DEVICES_FOR_GL_CONTEXT_KHR)
        return CL_INVALID_VALUE;
    RESULT(cl_device_id, &device);
}
#endif
static cl_context context(const cl_context_properties *props, cl_uint count, const cl_device_id *ids,
                          void (*notify)(const char *,const void *,size_t,void *), void *data, cl_int *error) {
    if (!ids || count != 1 || (!notify && data)) FAIL(CL_INVALID_VALUE);
    if (*ids != &device) FAIL(CL_INVALID_DEVICE);
    void *display = NULL, *gl = NULL;
    size_t words = 0;
    cl_int rc = parse_properties(props, &display, &gl, &words);
    if (rc) FAIL(rc);
    cl_context ctx = lxe_grid_context();
    if (ctx) {
        ctx->display = display;
        ctx->gl = gl;
        ctx->property_bytes = words * sizeof(*props);
        if (words) memcpy(ctx->properties, props, ctx->property_bytes);
    }
    if (error) *error = ctx ? CL_SUCCESS : CL_OUT_OF_HOST_MEMORY;
    return ctx;
}
static cl_context context_type(const cl_context_properties *props, cl_device_type type,
                               void (*notify)(const char *,const void *,size_t,void *), void *data, cl_int *error) {
    cl_device_id id;
    cl_int rc = devices(&platform, type, 1, &id, NULL);
    if (rc) FAIL(rc);
    return context(props, 1, &id, notify, data, error);
}
static cl_int context_info(cl_context ctx, cl_context_info key, size_t n, void *p, size_t *actual) {
    if (!valid(ctx, CONTEXT)) return CL_INVALID_CONTEXT;
    switch (key) {
    case CL_CONTEXT_PROPERTIES: return info(ctx->properties, ctx->property_bytes, n, p, actual);
    case CL_CONTEXT_DEVICES: RESULT(cl_device_id, &device);
    case CL_CONTEXT_NUM_DEVICES: RESULT(cl_uint, 1);
    case CL_CONTEXT_REFERENCE_COUNT: RESULT(cl_uint, atomic_load(&ctx->h.refs));
    default: return CL_INVALID_VALUE;
    }
}
static cl_command_queue queue(cl_context ctx, cl_device_id id, cl_command_queue_properties props, cl_int *error) {
    if (!valid(ctx, CONTEXT)) FAIL(CL_INVALID_CONTEXT);
    if (id != &device) FAIL(CL_INVALID_DEVICE);
    if (props) FAIL(CL_INVALID_QUEUE_PROPERTIES);
    cl_command_queue q = lxe_grid_queue(ctx);
    if (error) *error = q ? CL_SUCCESS : CL_OUT_OF_HOST_MEMORY;
    return q;
}
static cl_command_queue queue_props(cl_context ctx, cl_device_id id, const cl_queue_properties *props, cl_int *error) {
    if (props && *props && (*props != CL_QUEUE_PROPERTIES || props[1] || props[2]))
        FAIL(CL_INVALID_QUEUE_PROPERTIES);
    return queue(ctx, id, 0, error);
}
static cl_int queue_info(cl_command_queue q, cl_command_queue_info key, size_t n, void *p, size_t *actual) {
    if (!valid(q, QUEUE)) return CL_INVALID_COMMAND_QUEUE;
    switch (key) {
    case CL_QUEUE_CONTEXT: RESULT(cl_context, q->ctx);
    case CL_QUEUE_DEVICE: RESULT(cl_device_id, &device);
    case CL_QUEUE_PROPERTIES: RESULT(cl_command_queue_properties, 0);
    case CL_QUEUE_REFERENCE_COUNT: RESULT(cl_uint, atomic_load(&q->h.refs));
    default: return CL_INVALID_VALUE;
    }
}
static cl_int mem_info(cl_mem m, cl_mem_info key, size_t n, void *p, size_t *actual) {
    if (!valid(m, MEMORY)) return CL_INVALID_MEM_OBJECT;
    switch (key) {
    case CL_MEM_CONTEXT: RESULT(cl_context, m->ctx);
    case CL_MEM_SIZE: RESULT(size_t, m->size);
    case CL_MEM_FLAGS: RESULT(cl_mem_flags, m->flags);
    case CL_MEM_TYPE: RESULT(cl_mem_object_type, CL_MEM_OBJECT_BUFFER);
    case CL_MEM_HOST_PTR: RESULT(void *, NULL);
    case CL_MEM_REFERENCE_COUNT: RESULT(cl_uint, atomic_load(&m->h.refs));
    default: return CL_INVALID_VALUE;
    }
}
static cl_int formats(cl_context ctx, cl_mem_flags flags, cl_mem_object_type type, cl_uint n,
                      cl_image_format *out, cl_uint *count) {
    (void)flags; (void)type;
    if (!valid(ctx, CONTEXT)) return CL_INVALID_CONTEXT;
    if (out && !n) return CL_INVALID_VALUE;
    if (count) *count = 0;
    return CL_SUCCESS;
}
