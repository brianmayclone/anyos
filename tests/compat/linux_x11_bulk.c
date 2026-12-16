// SPDX-License-Identifier: MIT
// LXE regression for a two-connection X11 presenter. Each frame is larger
// than TCP's receive buffer and crosses multiple X11 request boundaries.
#include <stdio.h>
#include <stdlib.h>
#include <xcb/xcb.h>

enum { WIDTH = 960, HEIGHT = 640, ROWS = 64 };
static uint32_t stripe[WIDTH * ROWS];

static uint16_t sync_display(xcb_connection_t *display) {
    xcb_get_input_focus_cookie_t cookie = xcb_get_input_focus(display);
    xcb_get_input_focus_reply_t *reply = xcb_get_input_focus_reply(display, cookie, NULL);
    if (!reply) exit(2);
    free(reply);
    return (uint16_t)cookie.sequence;
}

static void check_window_events(xcb_connection_t *owner, xcb_connection_t *presenter,
                                xcb_window_t window) {
    uint32_t mask = XCB_EVENT_MASK_KEY_PRESS | XCB_EVENT_MASK_STRUCTURE_NOTIFY;
    xcb_change_window_attributes(owner, window, XCB_CW_EVENT_MASK, &mask);
    uint16_t sequence = sync_display(owner);
    xcb_client_message_event_t message = {
        .response_type = XCB_CLIENT_MESSAGE, .format = 32, .window = window,
        .type = XCB_ATOM_CARDINAL, .data.data32 = {0x1234abcd}
    };
    xcb_send_event(presenter, 0, window, 0, (const char *)&message);
    xcb_unmap_window(presenter, window);
    xcb_unmap_window(presenter, window);
    sync_display(presenter);
    xcb_client_message_event_t *sent = (void *)xcb_wait_for_event(owner);
    if (!sent || sent->response_type != (XCB_CLIENT_MESSAGE | 0x80) ||
        sent->sequence != sequence || sent->window != window ||
        sent->data.data32[0] != 0x1234abcd) exit(7);
    free(sent);
    xcb_unmap_notify_event_t *hidden = (void *)xcb_wait_for_event(owner);
    if (!hidden || hidden->response_type != XCB_UNMAP_NOTIFY ||
        hidden->sequence != sequence || hidden->event != window ||
        hidden->window != window || hidden->from_configure) exit(8);
    free(hidden);
    xcb_get_window_attributes_reply_t *attr = xcb_get_window_attributes_reply(
        presenter, xcb_get_window_attributes(presenter, window), NULL);
    if (!attr || attr->map_state != XCB_MAP_STATE_UNMAPPED) exit(9);
    free(attr);
    xcb_map_window(owner, window);
    sync_display(owner);
    // The second UnmapWindow above must not generate another notification.
    xcb_map_notify_event_t *shown = (void *)xcb_wait_for_event(owner);
    if (!shown || shown->response_type != XCB_MAP_NOTIFY ||
        shown->event != window || shown->window != window) exit(10);
    free(shown);
    puts("LXE_X11_EVENTS_OK");
}

static void wait_space(xcb_connection_t *owner) {
    xcb_generic_event_t *event;
    while ((event = xcb_wait_for_event(owner)) != NULL) {
        int type = event->response_type & 0x7f;
        int space = type == XCB_KEY_PRESS && ((xcb_key_press_event_t *)event)->detail == 65;
        free(event);
        if (!type) exit(3);
        if (space) return;
    }
    exit(4);
}

int main(void) {
    xcb_connection_t *owner = xcb_connect(NULL, NULL);
    if (xcb_connection_has_error(owner)) return 1;
    xcb_screen_t *screen = xcb_setup_roots_iterator(xcb_get_setup(owner)).data;
    xcb_window_t window = xcb_generate_id(owner);
    uint32_t events = XCB_EVENT_MASK_KEY_PRESS;
    xcb_create_window(owner, screen->root_depth, window, screen->root, 0, 0,
                      WIDTH, HEIGHT, 0, XCB_WINDOW_CLASS_INPUT_OUTPUT,
                      screen->root_visual, XCB_CW_EVENT_MASK, &events);
    xcb_map_window(owner, window);
    sync_display(owner);

    // Query and paint a foreign drawable, retaining the presenter's own
    // GC and request sequence. The original socket receives input events.
    xcb_connection_t *presenter = xcb_connect(NULL, NULL);
    if (xcb_connection_has_error(presenter)) return 5;
    xcb_get_window_attributes_reply_t *attr = xcb_get_window_attributes_reply(
        presenter, xcb_get_window_attributes(presenter, window), NULL);
    if (!attr || attr->map_state != XCB_MAP_STATE_VIEWABLE ||
        attr->your_event_mask || !(attr->all_event_masks & events)) return 6;
    free(attr);
    check_window_events(owner, presenter, window);
    xcb_gcontext_t gc = xcb_generate_id(presenter);
    xcb_create_gc(presenter, gc, window, 0, NULL);
    for (int frame = 0; frame < 3; ++frame) {
        for (size_t i = 0; i < WIDTH * ROWS; ++i)
            stripe[i] = frame == 1 ? 0x113bd4 : 0xe11525;
        for (int y = 0; y < HEIGHT; y += ROWS)
            xcb_put_image(presenter, XCB_IMAGE_FORMAT_Z_PIXMAP, window, gc,
                          WIDTH, ROWS, 0, y, 0, screen->root_depth,
                          sizeof(stripe), (uint8_t *)stripe);
        sync_display(presenter);
        wait_space(owner);
    }
    xcb_disconnect(presenter);
    xcb_destroy_window(owner, window);
    sync_display(owner);
    xcb_disconnect(owner);
    puts("LXE_X11_BULK_OK");
    return 0;
}
