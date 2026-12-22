// SPDX-License-Identifier: MIT
// Show buffers of the graphics card in a window, as Mesa does with DRI3 and
// Present. The processor fills them, so this also works on a register model.
#include <drm.h>
#include <i915_drm.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
#include <X11/xshmfence.h>
#include <xcb/dri3.h>
#include <xcb/present.h>
#include <xcb/sync.h>
#include <xcb/xcb.h>

enum { W = 640, H = 400, STRIDE = W * 4 + 256, FRAMES = 60 };
#define CHECK(ok, ...) do { if (!(ok)) { printf("CARD FAIL line %d: ", __LINE__); \
    printf(__VA_ARGS__); puts(""); fflush(stdout); exit(1); } } while (0)

static xcb_connection_t *c;
static const uint32_t colors[] = {0x12c48b, 0x3461d9, 0xe8a11c};
static struct buffer {
    uint32_t *pixels;
    struct xshmfence *idle;
    xcb_pixmap_t pixmap;
    xcb_sync_fence_t fence;
} buffers[3];

static void fine(xcb_void_cookie_t cookie, const char *what) {
    xcb_generic_error_t *e = xcb_request_check(c, cookie);
    CHECK(!e, "%s: X error %d", what, e->error_code);
}

static void create(int card, xcb_window_t win, struct buffer *b, uint32_t color) {
    struct drm_i915_gem_create gem = {.size = STRIDE * H};
    CHECK(!ioctl(card, DRM_IOCTL_I915_GEM_CREATE, &gem), "create");
    struct drm_i915_gem_mmap_offset map = {.handle = gem.handle, .flags = I915_MMAP_OFFSET_WB};
    CHECK(!ioctl(card, DRM_IOCTL_I915_GEM_MMAP_OFFSET, &map), "mmap offset");
    b->pixels = mmap(NULL, STRIDE * H, PROT_READ | PROT_WRITE, MAP_SHARED, card, map.offset);
    CHECK(b->pixels != MAP_FAILED, "mmap");
    // Only the bytes that belong to the picture have its colour.
    for (int y = 0; y < H; y++)
        for (int x = 0; x < STRIDE / 4; x++)
            b->pixels[y * STRIDE / 4 + x] = x < W ? color : 0xff00ff;
    struct drm_prime_handle share = {.handle = gem.handle, .flags = DRM_CLOEXEC | DRM_RDWR};
    CHECK(!ioctl(card, DRM_IOCTL_PRIME_HANDLE_TO_FD, &share), "share");
    b->pixmap = xcb_generate_id(c);
    fine(xcb_dri3_pixmap_from_buffers_checked(c, b->pixmap, win, 1, W, H, STRIDE, 0, 0, 0, 0, 0, 0, 0,
                                              24, 32, 0, &share.fd), "pixmap from buffer");
    int fd = xshmfence_alloc_shm();
    CHECK(fd >= 0 && (b->idle = xshmfence_map_shm(fd)), "fence");
    b->fence = xcb_generate_id(c);
    fine(xcb_dri3_fence_from_fd_checked(c, win, b->fence, 0, fd), "fence from descriptor");
}

static uint32_t pixel(xcb_drawable_t d, int x, int y) {
    xcb_get_image_reply_t *r = xcb_get_image_reply(c,
        xcb_get_image(c, XCB_IMAGE_FORMAT_Z_PIXMAP, d, x, y, 1, 1, ~0), NULL);
    CHECK(r, "no picture of %x", d);
    uint32_t v = *(uint32_t *)xcb_get_image_data(r) & 0xffffff;
    free(r);
    return v;
}

static uint64_t now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000ull + t.tv_nsec / 1000000;
}

int main(void) {
    alarm(40);
    c = xcb_connect(NULL, NULL);
    CHECK(!xcb_connection_has_error(c), "no display %s", getenv("DISPLAY"));
    printf("CARD display %s\n", getenv("DISPLAY"));
    xcb_screen_t *screen = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
    xcb_dri3_query_version_reply_t *v = xcb_dri3_query_version_reply(c, xcb_dri3_query_version(c, 1, 2), NULL);
    CHECK(v && v->major_version == 1 && v->minor_version >= 2, "DRI3");
    xcb_present_query_version_reply_t *p =
        xcb_present_query_version_reply(c, xcb_present_query_version(c, 1, 2), NULL);
    CHECK(p && p->minor_version >= 2, "Present");

    xcb_dri3_open_reply_t *o = xcb_dri3_open_reply(c, xcb_dri3_open(c, screen->root, 0), NULL);
    CHECK(o && o->nfd == 1, "open");
    int card = xcb_dri3_open_reply_fds(c, o)[0];
    char name[32] = "", date[32], text[64];
    struct drm_version version = {.name = name, .name_len = 31, .date = date, .date_len = 31,
                                  .desc = text, .desc_len = 63};
    CHECK(!ioctl(card, DRM_IOCTL_VERSION, &version) && !strcmp(name, "i915"), "card %s", name);

    xcb_window_t win = xcb_generate_id(c);
    uint32_t events = XCB_EVENT_MASK_EXPOSURE;
    xcb_create_window(c, 24, win, screen->root, 0, 0, W, H, 0, XCB_WINDOW_CLASS_INPUT_OUTPUT,
                      screen->root_visual, XCB_CW_EVENT_MASK, &events);
    xcb_map_window(c, win);
    uint32_t eid = xcb_generate_id(c);
    xcb_present_select_input(c, eid, win, XCB_PRESENT_EVENT_MASK_COMPLETE_NOTIFY | XCB_PRESENT_EVENT_MASK_IDLE_NOTIFY);
    xcb_special_event_t *special = xcb_register_for_special_xge(c, &xcb_present_id, eid, NULL);
    for (int i = 0; i < 3; i++)
        create(card, win, &buffers[i], colors[i]);

    // An ordinary request reads the buffer, another one changes it.
    CHECK(pixel(buffers[1].pixmap, W - 1, H - 1) == colors[1], "pixmap");
    xcb_gcontext_t gc = xcb_generate_id(c);
    uint32_t dot = 0x010203;
    xcb_create_gc(c, gc, buffers[0].pixmap, XCB_GC_FOREGROUND, &dot);
    xcb_rectangle_t spot = {W - 2, H - 2, 1, 1};
    fine(xcb_poly_fill_rectangle_checked(c, buffers[0].pixmap, gc, 1, &spot), "fill");
    CHECK((buffers[0].pixels[(H - 2) * STRIDE / 4 + W - 2] & 0xffffff) == dot, "drawing did not arrive");
    buffers[0].pixels[(H - 2) * STRIDE / 4 + W - 2] = colors[0];

    uint64_t first = 0, last = 0, start = now();
    for (int i = 0; i < FRAMES; i++) {
        struct buffer *b = &buffers[i % 3];
        if (i >= 3)
            CHECK(!xshmfence_await(b->idle), "await");
        xshmfence_reset(b->idle);
        xcb_present_pixmap(c, win, b->pixmap, i, 0, 0, 0, 0, 0, 0, b->fence, 0, last ? last + 1 : 0, 0, 0, 0, NULL);
        xcb_flush(c);
        for (int complete = 0; !complete;) {
            xcb_present_generic_event_t *e = (void *)xcb_wait_for_special_event(c, special);
            CHECK(e, "connection lost in frame %d", i);
            if (e->evtype == XCB_PRESENT_COMPLETE_NOTIFY) {
                xcb_present_complete_notify_event_t *done = (void *)e;
                CHECK(done->serial == (uint32_t)i && done->mode == XCB_PRESENT_COMPLETE_MODE_COPY,
                      "frame %d: serial %u mode %u", i, done->serial, done->mode);
                CHECK(done->msc > last, "frame %d: picture %llu", i, (unsigned long long)done->msc);
                last = done->msc;
                if (!first)
                    first = last;
                complete = 1;
            }
            free(e);
        }
        if (i < 6)
            CHECK(pixel(win, W - 1, H - 1) == colors[i % 3] && pixel(win, 0, 0) == colors[i % 3], "frame %d", i);
    }
    printf("CARD %d frames in %llu ms, %llu pictures\n", FRAMES, (unsigned long long)(now() - start),
           (unsigned long long)(last - first + 1));
    for (int i = 0; i < 3; i++) {
        xcb_free_pixmap(c, buffers[i].pixmap);
        xcb_sync_destroy_fence(c, buffers[i].fence);
    }
    xcb_generic_error_t *e = xcb_request_check(c, xcb_free_pixmap_checked(c, buffers[0].pixmap));
    CHECK(e && e->error_code == XCB_PIXMAP, "pixmap is still there");
    puts("CARD SHOWN");
    fflush(stdout);
    sleep(4); // for the picture of the desktop
    CHECK(!xcb_connection_has_error(c), "connection");
    puts("CARD PASS");
    return 0;
}
