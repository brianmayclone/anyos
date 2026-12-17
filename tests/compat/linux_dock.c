// SPDX-License-Identifier: MIT
// An unbundled X11 client with a deliberately padded, non-square icon.
// Space changes the aspect ratio while the window remains mapped.
#include <stdlib.h>
#include <xcb/xcb.h>

static void icon(xcb_connection_t *c, xcb_window_t window, xcb_atom_t atom, int tall) {
    uint32_t data[2 + 64 * 64] = {64, 64};
    for (int y = 0; y < 16; ++y) {
        for (int x = 0; x < 48; ++x) {
            unsigned i = tall ? (7 + x) * 64 + 12 + y : (12 + y) * 64 + 7 + x;
            data[2 + i] = tall ? 0xff27de79 : 0xffca19f5;
        }
    }
    xcb_change_property(c, XCB_PROP_MODE_REPLACE, window, atom, XCB_ATOM_CARDINAL,
                        32, 2 + 64 * 64, data);
    xcb_flush(c);
}

int main(void) {
    xcb_connection_t *c = xcb_connect(NULL, NULL);
    if (xcb_connection_has_error(c)) return 1;
    xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
    xcb_window_t win = xcb_generate_id(c);
    uint32_t attrs[] = {s->white_pixel, XCB_EVENT_MASK_KEY_PRESS};
    xcb_create_window(c, s->root_depth, win, s->root, 0, 0, 306, 144, 0,
                      XCB_WINDOW_CLASS_INPUT_OUTPUT, s->root_visual,
                      XCB_CW_BACK_PIXEL | XCB_CW_EVENT_MASK, attrs);
    static const char name[] = "_NET_WM_ICON";
    xcb_intern_atom_reply_t *atom = xcb_intern_atom_reply(
        c, xcb_intern_atom(c, 0, sizeof(name) - 1, name), NULL);
    if (!atom) return 2;
    icon(c, win, atom->atom, 0);
    xcb_map_window(c, win);
    xcb_flush(c);
    for (int step = 0; step < 2;) {
        xcb_generic_event_t *event = xcb_wait_for_event(c);
        if (!event) return 3;
        if ((event->response_type & 0x7f) == XCB_KEY_PRESS &&
            ((xcb_key_press_event_t *)event)->detail == 65 && step++ == 0) {
            icon(c, win, atom->atom, 1);
        }
        free(event);
    }
    free(atom);
    xcb_disconnect(c);
    return 0;
}
