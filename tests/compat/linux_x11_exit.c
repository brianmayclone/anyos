// SPDX-License-Identifier: MIT
// Exit on a key or on the window manager close request, as selected.
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <xcb/xcb.h>

static xcb_atom_t atom(xcb_connection_t *c, const char *name) {
    xcb_intern_atom_reply_t *r =
        xcb_intern_atom_reply(c, xcb_intern_atom(c, 0, strlen(name), name), NULL);
    xcb_atom_t value = r ? r->atom : XCB_ATOM_NONE;
    free(r);
    return value;
}

int main(int argc, char **argv) {
    int button = argc == 2 && !strcmp(argv[1], "button");
    alarm(20);
    xcb_connection_t *c = xcb_connect(NULL, NULL);
    if (!c || xcb_connection_has_error(c))
        return 2;
    xcb_screen_t *screen = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
    xcb_window_t w = xcb_generate_id(c);
    uint32_t values[] = {0x14bd72, XCB_EVENT_MASK_KEY_PRESS};
    xcb_create_window(c, XCB_COPY_FROM_PARENT, w, screen->root, 50, 50, 320, 180, 0,
                      XCB_WINDOW_CLASS_INPUT_OUTPUT, screen->root_visual,
                      XCB_CW_BACK_PIXEL | XCB_CW_EVENT_MASK, values);
    xcb_atom_t protocols = 0, close = 0;
    if (button) {
        protocols = atom(c, "WM_PROTOCOLS");
        close = atom(c, "WM_DELETE_WINDOW");
        if (!protocols || !close)
            return 5;
        xcb_change_property(c, XCB_PROP_MODE_REPLACE, w, protocols, XCB_ATOM_ATOM,
                            32, 1, &close);
    }
    xcb_map_window(c, w);
    xcb_flush(c);
    xcb_generic_event_t *event;
    while ((event = xcb_wait_for_event(c))) {
        if (button && (event->response_type & 127) == XCB_CLIENT_MESSAGE) {
            xcb_client_message_event_t *msg = (xcb_client_message_event_t *)event;
            if (msg->window == w && msg->format == 32 && msg->type == protocols
                && msg->data.data32[0] == close)
                return 0;
        }
        if (!button && (event->response_type & 127) == XCB_KEY_PRESS)
            return ((xcb_key_press_event_t *)event)->event == w ? 0 : 3;
        free(event);
    }
    return 4;
}
