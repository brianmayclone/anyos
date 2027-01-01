// SPDX-License-Identifier: MIT
// Exit on the test key without explicitly closing the X11 window.
#include <stdlib.h>
#include <unistd.h>
#include <xcb/xcb.h>

int main(void) {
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
    xcb_map_window(c, w);
    xcb_flush(c);
    xcb_generic_event_t *event;
    while ((event = xcb_wait_for_event(c))) {
        if ((event->response_type & 127) == XCB_KEY_PRESS)
            return ((xcb_key_press_event_t *)event)->event == w ? 0 : 3;
        free(event);
    }
    return 4;
}
