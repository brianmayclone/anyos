// SPDX-License-Identifier: MIT
// Reads the root window as recorders do. Without a consent every picture has
// to be black, by whatever way. Prints one line for each change.
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/ipc.h>
#include <sys/shm.h>
#include <time.h>
#include <xcb/shm.h>
#include <xcb/xcb.h>

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}

static bool any(const uint32_t *pixels, size_t count) {
    for (size_t i = 0; i < count; ++i)
        if (pixels[i] & 0xffffff) return true;
    return false;
}

int main(int argc, char **argv) {
    double seconds = argc > 1 ? atof(argv[1]) : 40;
    xcb_connection_t *c = xcb_connect(NULL, NULL);
    if (xcb_connection_has_error(c)) return 1;
    xcb_screen_t *screen = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
    uint16_t w = screen->width_in_pixels, h = screen->height_in_pixels;
    size_t count = (size_t)w * h;

    // A copy from the root into a pixmap must not show anything either.
    xcb_pixmap_t pixmap = xcb_generate_id(c);
    xcb_create_pixmap(c, 24, pixmap, screen->root, 64, 64);
    xcb_gcontext_t gc = xcb_generate_id(c);
    uint32_t inferiors = XCB_SUBWINDOW_MODE_INCLUDE_INFERIORS;
    xcb_create_gc(c, gc, pixmap, XCB_GC_SUBWINDOW_MODE, &inferiors);

    int id = shmget(IPC_PRIVATE, count * 4, IPC_CREAT | 0600);
    uint32_t *shared = shmat(id, NULL, 0);
    xcb_shm_seg_t segment = xcb_generate_id(c);
    free(xcb_request_check(c, xcb_shm_attach_checked(c, segment, id, 0)));
    shmctl(id, IPC_RMID, NULL);

    int before = -1;
    unsigned pictures = 0;
    double start = now(), last = start;
    printf("SCREEN %ux%u on %s\n", w, h, getenv("DISPLAY"));
    while (now() - start < seconds) {
        xcb_shm_get_image_reply_t *big = xcb_shm_get_image_reply(
            c, xcb_shm_get_image(c, screen->root, 0, 0, w, h, ~0u, XCB_IMAGE_FORMAT_Z_PIXMAP, segment, 0), NULL);
        xcb_get_image_reply_t *small = xcb_get_image_reply(
            c, xcb_get_image(c, XCB_IMAGE_FORMAT_Z_PIXMAP, screen->root, w / 2, h / 2, 64, 64, ~0u), NULL);
        xcb_copy_area(c, screen->root, pixmap, gc, w / 2, h / 2, 0, 0, 64, 64);
        xcb_get_image_reply_t *copy = xcb_get_image_reply(
            c, xcb_get_image(c, XCB_IMAGE_FORMAT_Z_PIXMAP, pixmap, 0, 0, 64, 64, ~0u), NULL);
        // Another program than the one of this display has no shared memory with it.
        int state = big && small ? 0 : 8;
        if (any(shared, count)) state |= 1;
        if (small && any((uint32_t *)xcb_get_image_data(small), 64 * 64)) state |= 2;
        if (copy && any((uint32_t *)xcb_get_image_data(copy), 64 * 64)) state |= 4;
        free(big), free(small), free(copy);
        ++pictures;
        if (state != before) {
            printf("SCREEN %.1f s: shared=%d core=%d copy=%d error=%d\n", now() - start, state & 1, state >> 1 & 1,
                   state >> 2 & 1, state >> 3);
            before = state;
        }
        if (now() - last >= 5) {
            printf("SCREEN %.1f pictures/s\n", pictures / (now() - last));
            pictures = 0;
            last = now();
        }
        fflush(stdout);
        struct timespec pause = {.tv_nsec = 16000000};
        nanosleep(&pause, NULL);
    }
    xcb_disconnect(c);
    return 0;
}
