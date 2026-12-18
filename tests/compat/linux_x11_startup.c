// SPDX-License-Identifier: MIT
// A launcher may exit in the console, or finish installing an application
// before opening X11 for the first time.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <xcb/xcb.h>

static int sync_display(xcb_connection_t *c) {
    if (!c || xcb_connection_has_error(c))
        return 2;
    xcb_get_input_focus_reply_t *r =
        xcb_get_input_focus_reply(c, xcb_get_input_focus(c), NULL);
    int status = r ? 0 : 3;
    free(r);
    return status;
}

static int connect_and_sync(void) {
    xcb_connection_t *c = xcb_connect(NULL, NULL);
    int status = sync_display(c);
    xcb_disconnect(c);
    return status;
}

static xcb_window_t map_view(xcb_connection_t *c) {
    xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
    xcb_window_t win = xcb_generate_id(c);
    xcb_create_window(c, s->root_depth, win, s->root, 50, 50, 200, 125, 0,
                      XCB_WINDOW_CLASS_INPUT_OUTPUT, s->root_visual, 0, NULL);
    xcb_map_window(c, win);
    return sync_display(c) ? XCB_NONE : win;
}

static int concurrent_displays(void) {
    enum { capacity = 32 };
    xcb_connection_t *display[capacity] = {0};
    for (int pass = 0; pass < 2; ++pass) {
        for (int i = 0; i < capacity; ++i) {
            if (!display[i])
                display[i] = xcb_connect(NULL, NULL);
            if (sync_display(display[i]))
                return 7;
            unsigned base = xcb_get_setup(display[i])->resource_id_base;
            for (int j = 0; j < i; ++j) {
                if (xcb_get_setup(display[j])->resource_id_base == base)
                    return 8;
            }
        }
        // The extra handshake must fail promptly without evicting a peer.
        xcb_connection_t *extra = xcb_connect(NULL, NULL);
        if (extra && !xcb_connection_has_error(extra))
            return 9;
        xcb_disconnect(extra);
        if (!pass) {
            // Destroy the splash on the first display, but keep using this
            // connection. Disconnect a helper with its window still mapped.
            xcb_window_t win = map_view(display[0]);
            if (!win || !map_view(display[2]))
                return 11;
            xcb_destroy_window(display[0], win);
            xcb_flush(display[0]);
            xcb_disconnect(display[2]);
            display[2] = NULL;
            usleep(2400000);
        }
        for (int i = 0; i < capacity; ++i) {
            if (!display[i])
                continue;
            if (sync_display(display[i]))
                return 10;
            if (pass || i % 2 == 0) {
                xcb_disconnect(display[i]);
                display[i] = NULL;
            }
        }
        usleep(300000);
    }
    puts("LXE_X11_CONCURRENT_OK");
    return 0;
}

int main(int argc, char **argv) {
    if (argc != 2 || !getenv("DISPLAY"))
        return 4;
    if (!strcmp(argv[1], "success"))
        return 0;
    if (!strcmp(argv[1], "restart"))
        return 42;
    if (!strcmp(argv[1], "many"))
        return concurrent_displays();
    if (!strcmp(argv[1], "delay")) {
        struct timespec start, end;
        if (clock_gettime(CLOCK_MONOTONIC, &start) || sleep(122) ||
            clock_gettime(CLOCK_MONOTONIC, &end) || end.tv_sec - start.tv_sec <= 120)
            return 5;
    } else if (strcmp(argv[1], "probe")) {
        return 6;
    }
    int status = connect_and_sync();
    if (status)
        return status;
    // A display probe can disconnect without ever mapping a window.
    usleep(300000);
    status = connect_and_sync();
    if (!status)
        puts("LXE_X11_STARTUP_OK");
    return status;
}
