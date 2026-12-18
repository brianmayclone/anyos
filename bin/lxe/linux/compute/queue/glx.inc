// SPDX-License-Identifier: MIT
// Optional Mesa GLX bridge for a single Grid buffer at a time. Submission
// stays synchronous. No Linux driver pointers cross the kernel boundary.
#define GL_GLEXT_PROTOTYPES 1
#include <GL/glx.h>

static int current(void *display, void *gl) {
    if (!available || !adapter.is_virtual || adapter.vendor != 0x1af4 || adapter.device != 0x1050 ||
        !display || !gl || glXGetCurrentDisplay() != display || glXGetCurrentContext() != gl ||
        !glXIsDirect(display, gl)) return 0;
    // LXE routes virpipe to the single active anyOS VirGL adapter. A
    // software renderer on that same display is not the same device.
    const char *renderer = (const char *)glGetString(GL_RENDERER);
    if (!renderer || strncmp(renderer, "virgl", 5)) return 0;
    GLint major = 0, minor = 0;
    glGetIntegerv(GL_MAJOR_VERSION, &major);
    glGetIntegerv(GL_MINOR_VERSION, &minor);
    return major > 4 || (major == 4 && minor >= 5);
}

// GL names can alias across shared contexts. Without native share-group
// IDs, conservatively refuse a second live import of the same name.
static pthread_mutex_t imports_lock = PTHREAD_MUTEX_INITIALIZER;
static cl_mem imports;
static void forget_gl(cl_mem m) {
    if (!m->gl_name) return;
    pthread_mutex_lock(&imports_lock);
    cl_mem *link = &imports;
    while (*link && *link != m) link = &(*link)->next;
    if (*link) *link = m->next;
    pthread_mutex_unlock(&imports_lock);
}

static size_t gl_size(GLuint name) {
    if (!glIsBuffer(name)) return 0;
    GLint64 bytes = 0;
    GLint mapped = 1, immutable = 1, flags = 0;
    glGetNamedBufferParameteri64v(name, GL_BUFFER_SIZE, &bytes);
    glGetNamedBufferParameteriv(name, GL_BUFFER_MAPPED, &mapped);
    glGetNamedBufferParameteriv(name, GL_BUFFER_IMMUTABLE_STORAGE, &immutable);
    glGetNamedBufferParameteriv(name, GL_BUFFER_STORAGE_FLAGS, &flags);
    if (glGetError() || mapped || bytes <= 0 || bytes > (16 << 20) ||
        (immutable && !(flags & GL_DYNAMIC_STORAGE_BIT))) return 0;
    return (size_t)bytes;
}

static cl_mem import_gl(cl_context ctx, cl_mem_flags flags, cl_GLuint name, cl_int *error) {
    if (!valid(ctx, CONTEXT) || !current(ctx->display, ctx->gl)) FAIL(CL_INVALID_CONTEXT);
    if (flags && flags != CL_MEM_READ_WRITE) FAIL(CL_INVALID_VALUE);
    size_t size = gl_size(name);
    if (!size) FAIL(CL_INVALID_GL_OBJECT);
    cl_mem m = create(ctx, flags, size, NULL, error);
    if (!m) return NULL;
    pthread_mutex_lock(&imports_lock);
    for (cl_mem i = imports; i; i = i->next) {
        if (i->gl_name == name) {
            pthread_mutex_unlock(&imports_lock);
            release_cl_mem(m);
            FAIL(CL_INVALID_GL_OBJECT);
        }
    }
    m->gl_name = name;
    m->next = imports;
    imports = m;
    pthread_mutex_unlock(&imports_lock);
    return m;
}

static cl_int gl_info(cl_mem m, cl_gl_object_type *type, cl_GLuint *name) {
    if (!valid(m, MEMORY)) return CL_INVALID_MEM_OBJECT;
    if (!m->gl_name) return CL_INVALID_GL_OBJECT;
    if (type) *type = CL_GL_OBJECT_BUFFER;
    if (name) *name = m->gl_name;
    return CL_SUCCESS;
}

static cl_int handoff(cl_command_queue q, cl_uint n, const cl_mem *objects, cl_uint count,
                      const cl_event *wait, cl_event *out, int acquire) {
    if (!valid(q, QUEUE)) return CL_INVALID_COMMAND_QUEUE;
    if (n != 1 || !objects) return CL_INVALID_VALUE;
    cl_mem m = *objects;
    if (!valid(m, MEMORY)) return CL_INVALID_MEM_OBJECT;
    if (!m->gl_name) return CL_INVALID_GL_OBJECT;
    if (q->ctx != m->ctx || !current(m->ctx->display, m->ctx->gl)) return CL_INVALID_CONTEXT;
    cl_int rc = dependencies(q->ctx, count, wait);
    if (rc) return rc;
    cl_command_type type = acquire ? CL_COMMAND_ACQUIRE_GL_OBJECTS : CL_COMMAND_RELEASE_GL_OBJECTS;
    cl_event e = out ? make_event(q, type) : NULL;
    if (out && !e) return CL_OUT_OF_HOST_MEMORY;
    pthread_mutex_lock(&q->ctx->lock);
    if (m->owned == acquire) rc = CL_INVALID_OPERATION;
    else if (gl_size(m->gl_name) != m->size) rc = CL_INVALID_GL_OBJECT;
    else {
        if (acquire) {
            glMemoryBarrier(GL_BUFFER_UPDATE_BARRIER_BIT);
            glFinish();
            glGetNamedBufferSubData(m->gl_name, 0, m->size, m->data);
        } else {
            glNamedBufferSubData(m->gl_name, 0, m->size, m->data);
            glFinish();
        }
        if (glGetError()) rc = CL_OUT_OF_RESOURCES;
        else m->owned = acquire;
    }
    pthread_mutex_unlock(&q->ctx->lock);
    if (rc && e) release_cl_event(e);
    else if (out) *out = e;
    return rc;
}
static cl_int acquire_gl(cl_command_queue q, cl_uint n, const cl_mem *m, cl_uint count,
                         const cl_event *wait, cl_event *out) {
    return handoff(q, n, m, count, wait, out, 1);
}
static cl_int release_gl(cl_command_queue q, cl_uint n, const cl_mem *m, cl_uint count,
                         const cl_event *wait, cl_event *out) {
    return handoff(q, n, m, count, wait, out, 0);
}
