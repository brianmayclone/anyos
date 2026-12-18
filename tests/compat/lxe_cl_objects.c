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
    struct _cl_device_id foreign = { &ops };
    assert(ops.clRetainDevice(NULL) == CL_INVALID_DEVICE);
    assert(ops.clReleaseDevice(&foreign) == CL_INVALID_DEVICE);
    assert(ops.clRetainDevice(id) == CL_SUCCESS);
    assert(ops.clReleaseDevice(id) == CL_SUCCESS);
    assert(ops.clReleaseDevice(id) == CL_SUCCESS);
    cl_uint refs = 0;
    assert(ops.clGetDeviceInfo(id, CL_DEVICE_REFERENCE_COUNT, sizeof(refs), &refs, NULL)
           == CL_SUCCESS && refs == 1);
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

#ifdef TEST_GRID_IL
#include "kernel_il.h"
static void check_narrow(const unsigned char *il, size_t bytes, unsigned stride) {
    struct anyos_vk_program p;
    uint32_t *words = malloc(bytes);
    assert(words);
    memcpy(words, il, bytes);
    assert(!anyos_cl_compile(&p, words, bytes, "narrow", 64) && !p.count);
    assert(anyos_cl_compile_buffer(&p, words, bytes, "narrow", 64) == stride);
    assert(!anyos_cl_compile_buffer(&p, words, bytes - 4, "narrow", 64) && !p.count);
    // Narrow right shifts cannot use the unmasked high bits of a lane.
    size_t i = 5;
    while (i < bytes / 4 && (words[i] & 65535) != 128) i += words[i] >> 16;
    assert(i < bytes / 4);
    words[i] = (words[i] & 0xffff0000u) | 194;
    assert(!anyos_cl_compile_buffer(&p, words, bytes, "narrow", 64) && !p.count);
    free(words);
}
#endif

static void images(void) {
    cl_context c = lxe_grid_context();
    cl_command_queue q = lxe_grid_queue(c);
    cl_uint alignment = 0, count = 0;
    cl_bool supported = CL_TRUE;
    assert(!device_info(&device, CL_DEVICE_IMAGE_SUPPORT, sizeof(supported), &supported, NULL));
    assert(!supported);
    assert(!device_info(&device, CL_DEVICE_IMAGE_PITCH_ALIGNMENT, sizeof(alignment), &alignment, NULL));
    assert(alignment == IMAGE_PITCH_PIXELS);
    assert(!formats(c, 0, CL_MEM_OBJECT_IMAGE2D, 0, NULL, &count) && count == 6);
    cl_image_format fmt = {CL_RGBA, CL_UNORM_INT8};
    cl_image_desc desc = {.image_type = CL_MEM_OBJECT_IMAGE2D, .image_width = 7,
                          .image_height = 3, .image_row_pitch = 4 * IMAGE_PITCH_PIXELS};
    cl_int rc;
    size_t size = desc.image_height * desc.image_row_pitch;
    cl_mem b = create(c, 0, size, NULL, &rc);
    assert(!rc && b);
    desc.buffer = b;
    cl_mem m = ops.clCreateImage(c, 0, &fmt, &desc, NULL, &rc);
    assert(m && !rc);
    size_t pitch;
    assert(!ops.clGetImageInfo(m, CL_IMAGE_ROW_PITCH, sizeof(pitch), &pitch, NULL));
    assert(pitch == desc.image_row_pitch);
    desc.image_height = SIZE_MAX;
    assert(!image_create(c, 0, &fmt, &desc, NULL, &rc) && rc == CL_INVALID_IMAGE_SIZE);
    desc.image_height = 3;
    desc.image_row_pitch--;
    assert(!image_create(c, 0, &fmt, &desc, NULL, &rc) && rc == CL_INVALID_IMAGE_DESCRIPTOR);
    desc.image_row_pitch++;
    desc.buffer = m;
    assert(!image_create(c, 0, &fmt, &desc, NULL, &rc) && rc == CL_INVALID_MEM_OBJECT);
    const size_t origin[] = {5, 1, 0}, region[] = {2, 2, 1}, outside[] = {SIZE_MAX, 0, 0};
    unsigned char src[20], dst[20] = {0};
    memset(src, 42, sizeof(src));
    assert(read_buffer(q, m, 1, 0, 4, dst, 0, NULL, NULL) == CL_INVALID_MEM_OBJECT);
    assert(image_read(q, b, 1, origin, region, 0, 0, dst, 0, NULL, NULL) == CL_INVALID_MEM_OBJECT);
    assert(image_read(q, m, 1, outside, region, 0, 0, dst, 0, NULL, NULL) == CL_INVALID_VALUE);
    assert(image_read(q, m, 1, origin, region, SIZE_MAX, 0, dst, 0, NULL, NULL) == CL_INVALID_VALUE);
    assert(image_write(q, m, 1, origin, region, 7, 0, src, 0, NULL, NULL) == CL_INVALID_VALUE);
    assert(image_write(q, m, 1, origin, region, 0, 0, src, 1, NULL, NULL) == CL_INVALID_EVENT_WAIT_LIST);
    cl_event event;
    assert(!ops.clEnqueueWriteImage(q, m, 0, origin, region, 12, 0, src, 0, NULL, &event));
    assert(event->type == CL_COMMAND_WRITE_IMAGE);
    for (size_t i = 0; i < size; ++i) {
        size_t x = i % pitch;
        assert(b->data[i] == (i >= pitch && x >= 20 && x < 28 ? 42 : 0));
    }
    assert(!write_buffer(q, b, 1, pitch + 20, 1, "X", 0, NULL, NULL));
    assert(!release_cl_mem(b));
    assert(!ops.clEnqueueReadImage(q, m, 1, origin, region, 12, 0, dst, 1, &event, NULL));
    assert(dst[0] == 'X' && dst[1] == 42 && dst[8] == 0 && dst[11] == 0 && dst[19] == 42);
    assert(!release_cl_event(event));
    assert(!release_cl_mem(m));
    assert(!release_cl_command_queue(q));
    assert(!release_cl_context(c));
}

int main(void) {
#ifdef TEST_GRID_IL
    check_narrow(uchar_il, sizeof(uchar_il), 1);
    check_narrow(ushort_il, sizeof(ushort_il), 2);
#endif
    properties();
    images();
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
    cl_uint alignment_bits = 0;
    assert(ops.clGetDeviceInfo(&device, CL_DEVICE_MEM_BASE_ADDR_ALIGN,
                               sizeof(alignment_bits), &alignment_bits, NULL) == CL_SUCCESS);
    assert(alignment_bits == _Alignof(max_align_t) * CHAR_BIT);
    assert((uintptr_t)m->data % (alignment_bits / CHAR_BIT) == 0);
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
