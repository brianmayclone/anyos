// SPDX-License-Identifier: MIT
// Restricted Grid storage views. The loader can stage 2D rectangles in a
// buffer consumed by a Grid kernel. The kernel itself takes a buffer, never
// an image or sampler, so CL_DEVICE_IMAGE_SUPPORT stays false.
static const cl_image_format image_formats[] = {
    {CL_R, CL_UNSIGNED_INT8}, {CL_R, CL_UNSIGNED_INT16}, {CL_R, CL_UNSIGNED_INT32},
    {CL_RGBA, CL_UNORM_INT8}, {CL_BGRA, CL_UNORM_INT8}, {CL_RGBA, CL_FLOAT},
};

static size_t image_pixel(const cl_image_format *format) {
    for (size_t i = 0; i < sizeof(image_formats)/sizeof(*image_formats); ++i) {
        if (image_formats[i].image_channel_order != format->image_channel_order ||
            image_formats[i].image_channel_data_type != format->image_channel_data_type) continue;
        switch (format->image_channel_data_type) {
        case CL_UNSIGNED_INT8: return 1;
        case CL_UNSIGNED_INT16: return 2;
        case CL_FLOAT: return 16;
        default: return 4;
        }
    }
    return 0;
}

static cl_int formats(cl_context ctx, cl_mem_flags flags, cl_mem_object_type type, cl_uint n,
                      cl_image_format *out, cl_uint *count) {
    if (!valid(ctx, CONTEXT)) return CL_INVALID_CONTEXT;
    if (out && !n) return CL_INVALID_VALUE;
    cl_uint total = type == CL_MEM_OBJECT_IMAGE2D && (!flags || flags == CL_MEM_READ_WRITE)
        ? sizeof(image_formats)/sizeof(*image_formats) : 0;
    if (count) *count = total;
    if (out && total) memcpy(out, image_formats, (n < total ? n : total) * sizeof(*out));
    return CL_SUCCESS;
}

static cl_mem image_create(cl_context ctx, cl_mem_flags flags, const cl_image_format *fmt,
                           const cl_image_desc *desc, void *ptr, cl_int *error) {
    if (!valid(ctx, CONTEXT)) FAIL(CL_INVALID_CONTEXT);
    if (flags && flags != CL_MEM_READ_WRITE) FAIL(CL_INVALID_VALUE);
    if (ptr) FAIL(CL_INVALID_HOST_PTR);
    if (!fmt) FAIL(CL_INVALID_IMAGE_FORMAT_DESCRIPTOR);
    const size_t pixel = image_pixel(fmt);
    if (!pixel) FAIL(CL_IMAGE_FORMAT_NOT_SUPPORTED);
    if (!desc || desc->image_type != CL_MEM_OBJECT_IMAGE2D || desc->image_depth ||
        desc->image_array_size || desc->image_slice_pitch || desc->num_mip_levels ||
        desc->num_samples) FAIL(CL_INVALID_IMAGE_DESCRIPTOR);
    cl_mem buffer = desc->buffer;
    if (!valid(buffer, MEMORY) || buffer->backing || buffer->gl_name) FAIL(CL_INVALID_MEM_OBJECT);
    if (buffer->ctx != ctx) FAIL(CL_INVALID_CONTEXT);
    const size_t w = desc->image_width, h = desc->image_height;
    if (!w || !h || w > buffer->size / pixel) FAIL(CL_INVALID_IMAGE_SIZE);
    const size_t pitch = desc->image_row_pitch ? desc->image_row_pitch : w * pixel;
    if (pitch < w * pixel || pitch % (IMAGE_PITCH_PIXELS * pixel)) FAIL(CL_INVALID_IMAGE_DESCRIPTOR);
    if (h > buffer->size / pitch) FAIL(CL_INVALID_IMAGE_SIZE);
    cl_mem m = calloc(1, sizeof(*m));
    if (!m) FAIL(CL_OUT_OF_HOST_MEMORY);
    init(&m->h, MEMORY);
    retain_cl_context(ctx);
    retain_cl_mem(buffer);
    m->ctx = ctx;
    m->flags = CL_MEM_READ_WRITE;
    m->size = pitch * h;
    m->backing = buffer;
    m->format = *fmt;
    m->width = w;
    m->height = h;
    m->pitch = pitch;
    m->pixel = pixel;
    if (error) *error = CL_SUCCESS;
    return m;
}

static cl_int image_info(cl_mem m, cl_image_info key, size_t n, void *p, size_t *actual) {
    if (!valid(m, MEMORY) || !m->backing) return CL_INVALID_MEM_OBJECT;
    switch (key) {
    case CL_IMAGE_FORMAT: return info(&m->format, sizeof(m->format), n, p, actual);
    case CL_IMAGE_BUFFER: RESULT(cl_mem, m->backing);
    case CL_IMAGE_WIDTH: RESULT(size_t, m->width);
    case CL_IMAGE_HEIGHT: RESULT(size_t, m->height);
    case CL_IMAGE_ROW_PITCH: RESULT(size_t, m->pitch);
    case CL_IMAGE_ELEMENT_SIZE: RESULT(size_t, m->pixel);
    case CL_IMAGE_DEPTH: case CL_IMAGE_ARRAY_SIZE: case CL_IMAGE_SLICE_PITCH: RESULT(size_t, 0);
    case CL_IMAGE_NUM_MIP_LEVELS: case CL_IMAGE_NUM_SAMPLES: RESULT(cl_uint, 0);
    default: return CL_INVALID_VALUE;
    }
}

static cl_int image_transfer(cl_command_queue q, cl_mem m, cl_bool block,
                             const size_t *origin, const size_t *region, size_t pitch,
                             size_t slice, void *dst, const void *src, cl_uint count,
                             const cl_event *wait, cl_event *out) {
    if (!valid(q, QUEUE)) return CL_INVALID_COMMAND_QUEUE;
    if (!valid(m, MEMORY) || !m->backing) return CL_INVALID_MEM_OBJECT;
    if (q->ctx != m->ctx) return CL_INVALID_CONTEXT;
    if ((!dst && !src) || block > 1 || !origin || !region || slice || origin[2] ||
        region[2] != 1 || !region[0] || !region[1] ||
        origin[0] >= m->width || region[0] > m->width - origin[0] ||
        origin[1] >= m->height || region[1] > m->height - origin[1]) return CL_INVALID_VALUE;
    const size_t row = region[0] * m->pixel;
    if (!pitch) pitch = row;
    if (pitch < row || region[1] - 1 > (SIZE_MAX - row) / pitch) return CL_INVALID_VALUE;
    cl_int rc = dependencies(q->ctx, count, wait);
    if (rc) return rc;
    cl_event e = out ? make_event(q, dst ? CL_COMMAND_READ_IMAGE : CL_COMMAND_WRITE_IMAGE) : NULL;
    if (out && !e) return CL_OUT_OF_HOST_MEMORY;
    pthread_mutex_lock(&q->ctx->lock);
    unsigned char *start = m->backing->data + origin[1] * m->pitch + origin[0] * m->pixel;
    for (size_t i = 0; i < region[1]; ++i) {
        if (dst) memcpy((unsigned char *)dst + i * pitch, start + i * m->pitch, row);
        else memcpy(start + i * m->pitch, (const unsigned char *)src + i * pitch, row);
    }
    pthread_mutex_unlock(&q->ctx->lock);
    if (out) *out = e;
    return CL_SUCCESS;
}

static cl_int image_read(cl_command_queue q, cl_mem m, cl_bool b, const size_t *origin,
                         const size_t *region, size_t pitch, size_t slice, void *dst,
                         cl_uint count, const cl_event *wait, cl_event *out) {
    return image_transfer(q, m, b, origin, region, pitch, slice, dst, NULL, count, wait, out);
}

static cl_int image_write(cl_command_queue q, cl_mem m, cl_bool b, const size_t *origin,
                          const size_t *region, size_t pitch, size_t slice, const void *src,
                          cl_uint count, const cl_event *wait, cl_event *out) {
    return image_transfer(q, m, b, origin, region, pitch, slice, NULL, src, count, wait, out);
}
