// SPDX-License-Identifier: MIT
// Unit-test host-resident object lifetimes without registering a driver,
// querying devices, or submitting work. The guest probe tests dispatch.
#include "../../bin/lxe/linux/compute/queue/icd.c"
#include <assert.h>

static void properties(void) {
    cl_context_properties props[] = {
        CL_CONTEXT_INTEROP_USER_SYNC, CL_FALSE,
        CL_CONTEXT_PLATFORM, (intptr_t)&platform, 0
    };
    cl_context_properties copy[5] = {0};
    cl_device_id id = &device;
    cl_int rc;
    size_t bytes = 0;
    cl_context ctx = context(props, 1, &id, NULL, NULL, &rc);
    assert(ctx && !rc);
    assert(context_info(ctx, CL_CONTEXT_PROPERTIES, 0, NULL, &bytes) == CL_SUCCESS);
    assert(bytes == sizeof(props));
    assert(context_info(ctx, CL_CONTEXT_PROPERTIES, bytes - 1, copy, NULL) == CL_INVALID_VALUE);
    assert(context_info(ctx, CL_CONTEXT_PROPERTIES, bytes, copy, NULL) == CL_SUCCESS);
    assert(!memcmp(props, copy, bytes));
    assert(release_cl_context(ctx) == CL_SUCCESS);
    props[1] = 2;
    assert(!context(props, 1, &id, NULL, NULL, &rc) && rc == CL_INVALID_PROPERTY);
    props[1] = CL_TRUE;
    props[2] = CL_CONTEXT_INTEROP_USER_SYNC;
    props[3] = CL_TRUE;
    assert(!context(props, 1, &id, NULL, NULL, &rc) && rc == CL_INVALID_PROPERTY);
    props[0] = CL_GL_CONTEXT_KHR;
#ifdef GRID_GLX
    assert(!context(props, 1, &id, NULL, NULL, &rc) &&
           rc == CL_INVALID_GL_SHAREGROUP_REFERENCE_KHR);
    props[2] = CL_GLX_DISPLAY_KHR;
    props[1] = props[3] = 0;
    assert(!context(props, 1, &id, NULL, NULL, &rc) &&
           rc == CL_INVALID_GL_SHAREGROUP_REFERENCE_KHR);
    assert(gl_context_info(props, CL_DEVICES_FOR_GL_CONTEXT_KHR, 0, NULL, NULL)
           == CL_INVALID_GL_SHAREGROUP_REFERENCE_KHR);
#else
    assert(!context(props, 1, &id, NULL, NULL, &rc) && rc == CL_INVALID_PROPERTY);
#endif
}

int main(void) {
    properties();
    cl_context a = lxe_grid_context(), b = lxe_grid_context();
    assert(a && b);
    cl_command_queue q = lxe_grid_queue(a), other = lxe_grid_queue(b);
    assert(q && other);
    unsigned char input[] = {1, 2, 3, 4}, output[4] = {0};
    cl_int rc;
    assert(!create(a, 0, 0, NULL, &rc) && rc == CL_INVALID_BUFFER_SIZE);
    assert(!create(a, 0, SIZE_MAX, NULL, &rc) && rc == CL_INVALID_BUFFER_SIZE);
    assert(!create(a, CL_MEM_COPY_HOST_PTR, 4, NULL, &rc) && rc == CL_INVALID_HOST_PTR);
    cl_mem m = create(a, CL_MEM_COPY_HOST_PTR, 4, input, &rc);
    assert(m && rc == CL_SUCCESS);
#ifdef GRID_GLX
    assert(!import_gl(a, CL_MEM_READ_WRITE, 1, &rc) && rc == CL_INVALID_CONTEXT);
    assert(gl_info(m, NULL, NULL) == CL_INVALID_GL_OBJECT);
    assert(acquire_gl(q, 1, &m, 0, NULL, NULL) == CL_INVALID_GL_OBJECT);
    assert(release_gl(q, 1, &m, 0, NULL, NULL) == CL_INVALID_GL_OBJECT);
#endif
    cl_mem second = create(b, 0, 4, NULL, &rc);
    assert(second && !rc);
    input[0] = 0;
    cl_event write, read;
    assert(write_buffer(q, m, CL_FALSE, 1, 2, input, 0, NULL, &write) == CL_SUCCESS);
    assert(read_buffer(q, m, CL_TRUE, SIZE_MAX, 1, output, 0, NULL, NULL) == CL_INVALID_VALUE);
    assert(read_buffer(other, m, CL_TRUE, 0, 4, output, 0, NULL, NULL) == CL_INVALID_CONTEXT);
    assert(read_buffer(other, second, CL_TRUE, 0, 4, output, 1, &write, NULL) == CL_INVALID_CONTEXT);
    assert(read_buffer(q, m, CL_FALSE, 0, 4, output, 1, &write, &read) == CL_SUCCESS);
    assert(output[0] == 1 && output[1] == 0 && output[2] == 2 && output[3] == 4);
    assert(release_cl_mem(second) == CL_SUCCESS);
    assert(release_cl_mem(m) == CL_SUCCESS);
    assert(release_cl_command_queue(other) == CL_SUCCESS);
    assert(release_cl_command_queue(q) == CL_SUCCESS);
    assert(release_cl_context(a) == CL_SUCCESS);
    assert(release_cl_context(b) == CL_SUCCESS);
    cl_event events[] = {write, read};
    assert(wait_events(2, events) == CL_SUCCESS);
    cl_command_type type;
    cl_context owner;
    assert(event_info(read, CL_EVENT_CONTEXT, sizeof(owner), &owner, NULL) == CL_SUCCESS);
    assert(owner == a);
    assert(event_info(read, CL_EVENT_COMMAND_TYPE, sizeof(type), &type, NULL) == CL_SUCCESS);
    assert(type == CL_COMMAND_READ_BUFFER);
    assert(release_cl_event(write) == CL_SUCCESS);
    assert(release_cl_event(read) == CL_SUCCESS);
    return 0;
}
