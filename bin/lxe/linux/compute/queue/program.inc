// SPDX-License-Identifier: MIT
// Included by icd.c. Offline Kernel IL only. Source compilation, linking
// and reflection outside the single Grid entry remain unavailable.
static cl_program from_il(cl_context ctx, const void *il, size_t bytes, cl_int *error) {
    if (!valid(ctx, CONTEXT)) FAIL(CL_INVALID_CONTEXT);
    if (!il || bytes < 20 || bytes > 65536 || bytes % 4) FAIL(CL_INVALID_VALUE);
    cl_program m = calloc(1, sizeof(*m) + bytes);
    if (!m) FAIL(CL_OUT_OF_HOST_MEMORY);
    memcpy(m->il, il, bytes);
    if (m->il[0] != 0x07230203) {
        free(m);
        FAIL(CL_INVALID_VALUE);
    }
    init(&m->h, PROGRAM);
    retain_cl_context(ctx);
    m->ctx = ctx;
    m->status = CL_BUILD_NONE;
    m->bytes = bytes;
    if (error) *error = CL_SUCCESS;
    return m;
}

static cl_program from_binary(cl_context ctx, cl_uint count, const cl_device_id *ids,
                              const size_t *sizes, const unsigned char **binary,
                              cl_int *status, cl_int *error) {
    if (count != 1 || !ids || !sizes || !binary) FAIL(CL_INVALID_VALUE);
    if (*ids != &device) FAIL(CL_INVALID_DEVICE);
    cl_int rc;
    cl_program m = from_il(ctx, *binary, *sizes, &rc);
    if (rc == CL_INVALID_VALUE) rc = CL_INVALID_BINARY;
    if (status) *status = rc;
    if (error) *error = rc;
    return m;
}
static cl_program from_source(cl_context ctx, cl_uint count, const char **src,
                              const size_t *len, cl_int *error) {
    (void)count; (void)src; (void)len;
    if (!valid(ctx, CONTEXT)) FAIL(CL_INVALID_CONTEXT);
    FAIL(CL_COMPILER_NOT_AVAILABLE);
}

// Extract a bounded name from OpEntryPoint. The full compiler rechecks
// the entire module, including the entry's execution model and interface.
static const char *entry_name(cl_program m) {
    for (size_t i = 5; i < m->bytes / 4;) {
        const uint32_t *s = m->il + i;
        size_t n = *s >> 16;
        if (!n || n > m->bytes / 4 - i) return NULL;
        if ((*s & 65535) == 15 && n >= 5 && memchr(s+3, 0, (n-4)*4))
            return (const char *)(s+3);
        i += n;
    }
    return NULL;
}
static cl_int build(cl_program m, cl_uint count, const cl_device_id *ids, const char *options,
                    void (*notify)(cl_program,void *), void *data) {
    if (!valid(m, PROGRAM)) return CL_INVALID_PROGRAM;
    if (count > 1 || !!count != !!ids || (!notify && data)) return CL_INVALID_VALUE;
    if (count && *ids != &device) return CL_INVALID_DEVICE;
    if (options && *options) return CL_INVALID_BUILD_OPTIONS;
    pthread_mutex_lock(&m->ctx->lock);
    if (m->status != CL_BUILD_SUCCESS) {
        m->entry = entry_name(m);
        m->stride = anyos_cl_compile_buffer(&m->compiled, m->il, m->bytes, m->entry, 64);
        m->status = m->stride ? CL_BUILD_SUCCESS : CL_BUILD_ERROR;
    }
    cl_int rc = m->status == CL_BUILD_SUCCESS ? CL_SUCCESS : CL_BUILD_PROGRAM_FAILURE;
    pthread_mutex_unlock(&m->ctx->lock);
    if (notify) notify(m, data);
    return rc;
}
static cl_int program_info(cl_program m, cl_program_info key, size_t n, void *p, size_t *actual) {
    if (!valid(m, PROGRAM)) return CL_INVALID_PROGRAM;
    switch (key) {
    case CL_PROGRAM_CONTEXT: RESULT(cl_context, m->ctx);
    case CL_PROGRAM_REFERENCE_COUNT: RESULT(cl_uint, atomic_load(&m->h.refs));
    case CL_PROGRAM_DEVICES: RESULT(cl_device_id, &device);
    case CL_PROGRAM_NUM_DEVICES: RESULT(cl_uint, 1);
    case CL_PROGRAM_IL: return info(m->il, m->bytes, n, p, actual);
    case CL_PROGRAM_SOURCE: STRING("");
    default: return CL_INVALID_VALUE;
    }
}
static cl_int build_info(cl_program m, cl_device_id id, cl_program_build_info key,
                         size_t n, void *p, size_t *actual) {
    if (!valid(m, PROGRAM)) return CL_INVALID_PROGRAM;
    if (id != &device) return CL_INVALID_DEVICE;
    switch (key) {
    case CL_PROGRAM_BUILD_STATUS: RESULT(cl_build_status, m->status);
    case CL_PROGRAM_BUILD_OPTIONS: STRING("");
    case CL_PROGRAM_BUILD_LOG: STRING(m->status == CL_BUILD_ERROR ? "Unsupported Grid v1 Kernel IL" : "");
    default: return CL_INVALID_VALUE;
    }
}
static cl_kernel kernel(cl_program m, const char *name, cl_int *error) {
    if (!valid(m, PROGRAM)) FAIL(CL_INVALID_PROGRAM);
    if (m->status != CL_BUILD_SUCCESS) FAIL(CL_INVALID_PROGRAM_EXECUTABLE);
    if (!name || strcmp(m->entry, name)) FAIL(CL_INVALID_KERNEL_NAME);
    cl_kernel k = calloc(1, sizeof(*k));
    if (!k) FAIL(CL_OUT_OF_HOST_MEMORY);
    init(&k->h, KERNEL);
    retain_cl_program(m);
    k->owner = m;
    k->ctx = m->ctx;
    k->program = m->compiled;
    if (error) *error = CL_SUCCESS;
    return k;
}
static cl_int kernel_info(cl_kernel k, cl_kernel_info key, size_t n, void *p, size_t *actual) {
    if (!valid(k, KERNEL)) return CL_INVALID_KERNEL;
    switch (key) {
    case CL_KERNEL_CONTEXT: RESULT(cl_context, k->ctx);
    case CL_KERNEL_PROGRAM: RESULT(cl_program, k->owner);
    case CL_KERNEL_FUNCTION_NAME: STRING(k->owner->entry);
    case CL_KERNEL_REFERENCE_COUNT: RESULT(cl_uint, atomic_load(&k->h.refs));
    case CL_KERNEL_NUM_ARGS: RESULT(cl_uint, 1);
    default: return CL_INVALID_VALUE;
    }
}
static cl_int workgroup(cl_kernel k, cl_device_id id, cl_kernel_work_group_info key,
                        size_t n, void *p, size_t *actual) {
    if (!valid(k, KERNEL)) return CL_INVALID_KERNEL;
    if (id && id != &device) return CL_INVALID_DEVICE;
    size_t sizes[3] = {k->program.words[1],1,1};
    switch (key) {
    case CL_KERNEL_WORK_GROUP_SIZE: RESULT(size_t, sizes[0]);
    case CL_KERNEL_COMPILE_WORK_GROUP_SIZE: return info(sizes, sizeof(sizes), n, p, actual);
    case CL_KERNEL_LOCAL_MEM_SIZE: RESULT(cl_ulong, 0);
    default: return CL_INVALID_VALUE;
    }
}
