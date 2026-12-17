// SPDX-License-Identifier: MIT
// LXE regression for a two-connection X11 presenter. Each frame is larger
// than TCP's receive buffer and crosses multiple X11 request boundaries.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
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

static xcb_atom_t atom(xcb_connection_t *c, const char *name) {
    xcb_intern_atom_reply_t *r = xcb_intern_atom_reply(
        c, xcb_intern_atom(c, 0, strlen(name), name), NULL);
    if (!r || !r->atom) exit(11);
    xcb_atom_t value = r->atom;
    free(r);
    return value;
}

static void check_selection(xcb_connection_t *src, xcb_connection_t *dst,
                            xcb_window_t from) {
    const char text[] = "Grüße aus LXE";
    xcb_atom_t clip = atom(src, "CLIPBOARD"), utf8 = atom(dst, "UTF8_STRING");
    xcb_atom_t prop = atom(dst, "LXE_TEST_SELECTION");
    xcb_window_t to = xcb_generate_id(dst);
    xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(dst)).data;
    xcb_create_window(dst, s->root_depth, to, s->root, 0, 0, 1, 1, 0,
                      XCB_WINDOW_CLASS_INPUT_OUTPUT, s->root_visual, 0, NULL);
    xcb_set_selection_owner(src, from, clip, XCB_CURRENT_TIME);
    uint16_t src_seq = sync_display(src);
    xcb_get_selection_owner_reply_t *owner = xcb_get_selection_owner_reply(
        dst, xcb_get_selection_owner(dst, clip), NULL);
    if (!owner || owner->owner != from) exit(12);
    free(owner);

    xcb_convert_selection(dst, to, clip, utf8, prop, XCB_CURRENT_TIME);
    uint16_t dst_seq = sync_display(dst);
    xcb_selection_request_event_t *req = (void *)xcb_wait_for_event(src);
    if (!req || req->response_type != XCB_SELECTION_REQUEST ||
        req->sequence != src_seq || req->owner != from || req->requestor != to ||
        req->selection != clip || req->target != utf8 || req->property != prop) exit(13);
    // SendEvent reads 32 bytes, even though the XCB event struct is smaller.
    union { xcb_selection_notify_event_t event; char bytes[32]; } result = {
        .event = { .response_type = XCB_SELECTION_NOTIFY, .time = req->time,
                   .requestor = to, .selection = clip, .target = utf8, .property = prop }
    };
    free(req);
    xcb_change_property(src, XCB_PROP_MODE_REPLACE, to, prop, utf8, 8, sizeof(text)-1, text);
    xcb_send_event(src, 0, to, 0, result.bytes);
    src_seq = sync_display(src);
    xcb_selection_notify_event_t *notice = (void *)xcb_wait_for_event(dst);
    if (!notice || notice->response_type != (XCB_SELECTION_NOTIFY | 0x80) ||
        notice->sequence != dst_seq || notice->property != prop || notice->requestor != to)
        exit(14);
    free(notice);
    xcb_get_property_reply_t *data = xcb_get_property_reply(
        dst, xcb_get_property(dst, 1, to, prop, utf8, 0, 64), NULL);
    if (!data || data->format != 8 || data->type != utf8 ||
        xcb_get_property_value_length(data) != sizeof(text)-1 ||
        memcmp(xcb_get_property_value(data), text, sizeof(text)-1)) exit(15);
    free(data);

    xcb_set_selection_owner(dst, to, clip, XCB_CURRENT_TIME);
    sync_display(dst);
    xcb_selection_clear_event_t *clear = (void *)xcb_wait_for_event(src);
    if (!clear || clear->response_type != XCB_SELECTION_CLEAR || clear->sequence != src_seq ||
        clear->owner != from || clear->selection != clip) exit(16);
    free(clear);
    xcb_destroy_window(dst, to);
    sync_display(dst);
    xcb_convert_selection(src, from, clip, utf8, prop, XCB_CURRENT_TIME);
    xcb_flush(src);
    notice = (void *)xcb_wait_for_event(src);
    if (!notice || notice->response_type != XCB_SELECTION_NOTIFY || notice->property ||
        notice->requestor != from || notice->selection != clip || notice->target != utf8)
        exit(17);
    free(notice);
    puts("LXE_X11_SELECTIONS_OK");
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
    check_selection(owner, presenter, window);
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
