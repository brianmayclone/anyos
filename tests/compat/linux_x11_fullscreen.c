// SPDX-License-Identifier: MIT
// End while the own window covers the whole screen. The desktop has to survive
// that: it restores the window's old size although its surface is going away.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <xcb/xcb.h>

static xcb_connection_t *c;

static xcb_atom_t atom(const char *name) {
    xcb_intern_atom_reply_t *r =
        xcb_intern_atom_reply(c, xcb_intern_atom(c, 0, strlen(name), name), NULL);
    xcb_atom_t a = r ? r->atom : 0;
    free(r);
    return a;
}

int main(void) {
    c = xcb_connect(NULL, NULL);
    if (xcb_connection_has_error(c)) return puts("x11-fullscreen: FAIL (no display)"), 1;
    xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
    xcb_window_t w = xcb_generate_id(c);
    uint32_t values[] = {0x3060a0, XCB_EVENT_MASK_EXPOSURE | XCB_EVENT_MASK_STRUCTURE_NOTIFY};
    xcb_create_window(c, XCB_COPY_FROM_PARENT, w, s->root, 0, 0, 640, 480, 0,
                      XCB_WINDOW_CLASS_INPUT_OUTPUT, s->root_visual,
                      XCB_CW_BACK_PIXEL | XCB_CW_EVENT_MASK, values);
    xcb_map_window(c, w);
    xcb_flush(c);
    sleep(1);
    xcb_client_message_event_t m = {.response_type = XCB_CLIENT_MESSAGE, .format = 32,
                                    .window = w, .type = atom("_NET_WM_STATE")};
    m.data.data32[0] = 1;
    m.data.data32[1] = atom("_NET_WM_STATE_FULLSCREEN");
    xcb_send_event(c, 0, s->root,
                   XCB_EVENT_MASK_SUBSTRUCTURE_NOTIFY | XCB_EVENT_MASK_SUBSTRUCTURE_REDIRECT,
                   (const char *)&m);
    xcb_flush(c);
    int full = 0;
    for (int i = 0; i < 50 && !full; i++, usleep(100000)) {
        xcb_get_geometry_reply_t *g = xcb_get_geometry_reply(c, xcb_get_geometry(c, w), NULL);
        full = g && g->width == s->width_in_pixels && g->height == s->height_in_pixels;
        free(g);
    }
    sleep(1);
    puts(full ? "x11-fullscreen: PASS" : "x11-fullscreen: FAIL (window stayed small)");
    fflush(stdout);
    xcb_disconnect(c);
    return !full;
}
