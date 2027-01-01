// Build with cc -static linux_x11_resize.c -lxcb -lXau -lXdmcp.
// A red window with a blue frame that follows its size. It reports each size
// and whether it is maximized. With "fixed" it allows one size only, with a
// number of seconds it stops answering for that long after each change. With
// "again" it asks twice to be maximized, with "full" for the whole screen.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <xcb/xcb.h>

enum { BORDER = 12 };
static xcb_connection_t *c;

static xcb_atom_t atom(const char *name) {
    xcb_intern_atom_reply_t *r = xcb_intern_atom_reply(c, xcb_intern_atom(c, 0, strlen(name), name), NULL);
    xcb_atom_t a = r->atom;
    free(r);
    return a;
}

static void ask(xcb_window_t root, xcb_window_t win, const char *first, const char *second) {
    xcb_client_message_event_t m = {.response_type = XCB_CLIENT_MESSAGE, .format = 32, .window = win,
                                    .type = atom("_NET_WM_STATE")};
    m.data.data32[0] = 1;
    m.data.data32[1] = atom(first);
    m.data.data32[2] = second ? atom(second) : 0;
    xcb_send_event(c, 0, root, XCB_EVENT_MASK_SUBSTRUCTURE_NOTIFY | XCB_EVENT_MASK_SUBSTRUCTURE_REDIRECT, (char *)&m);
    xcb_flush(c);
}

int main(int argc, char **argv) {
    int fixed = argc > 1 && !strcmp(argv[1], "fixed");
    int slow = argc > 1 ? atoi(argv[1]) : 0;
    setbuf(stdout, NULL);
    c = xcb_connect(NULL, NULL);
    if (xcb_connection_has_error(c)) return 1;
    xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
    xcb_window_t win = xcb_generate_id(c);
    uint32_t values[] = {0xff0000, XCB_EVENT_MASK_EXPOSURE | XCB_EVENT_MASK_STRUCTURE_NOTIFY
                                       | XCB_EVENT_MASK_PROPERTY_CHANGE | XCB_EVENT_MASK_KEY_PRESS};
    int w = 400, h = 300;
    xcb_create_window(c, XCB_COPY_FROM_PARENT, win, s->root, 0, 0, w, h, 0, XCB_WINDOW_CLASS_INPUT_OUTPUT,
                      s->root_visual, XCB_CW_BACK_PIXEL | XCB_CW_EVENT_MASK, values);
    // WM_SIZE_HINTS: smallest and, for a fixed window, largest size
    uint32_t hints[18] = {fixed ? 48 : 16};
    hints[5] = fixed ? w : 320;
    hints[6] = fixed ? h : 240;
    hints[7] = w;
    hints[8] = h;
    xcb_change_property(c, XCB_PROP_MODE_REPLACE, win, XCB_ATOM_WM_NORMAL_HINTS, XCB_ATOM_WM_SIZE_HINTS, 32, 18, hints);
    xcb_gcontext_t blue = xcb_generate_id(c), red = xcb_generate_id(c);
    uint32_t color = 0x0000ff;
    xcb_create_gc(c, blue, win, XCB_GC_FOREGROUND, &color);
    color = 0xff0000;
    xcb_create_gc(c, red, win, XCB_GC_FOREGROUND, &color);
    xcb_atom_t state = atom("_NET_WM_STATE"), wide = atom("_NET_WM_STATE_MAXIMIZED_HORZ");
    xcb_map_window(c, win);
    xcb_flush(c);
    if (argc > 1 && !strcmp(argv[1], "full")) ask(s->root, win, "_NET_WM_STATE_FULLSCREEN", NULL);
    if (argc > 1 && !strcmp(argv[1], "again"))
        for (int i = 0; i < 2; i++, sleep(1))
            ask(s->root, win, "_NET_WM_STATE_MAXIMIZED_HORZ", "_NET_WM_STATE_MAXIMIZED_VERT");
    puts("RESIZE-READY");
    int maximized = 0;
    xcb_generic_event_t *e;
    while ((e = xcb_wait_for_event(c))) {
        int kind = e->response_type & 127, changed = 0;
        if (kind == XCB_KEY_PRESS) {
            printf("KEY %d\n", ((xcb_key_press_event_t *)e)->detail);
        } else if (kind == XCB_CONFIGURE_NOTIFY) {
            xcb_configure_notify_event_t *n = (void *)e;
            changed = n->width != w || n->height != h;
            w = n->width;
            h = n->height;
            if (changed) printf("SIZE %d %d\n", w, h);
        } else if (kind == XCB_PROPERTY_NOTIFY && ((xcb_property_notify_event_t *)e)->atom == state) {
            xcb_get_property_reply_t *r = xcb_get_property_reply(
                c, xcb_get_property(c, 0, win, state, XCB_ATOM_ATOM, 0, 32), NULL);
            int now = 0;
            for (unsigned i = 0; r && i < r->value_len; i++)
                now |= ((xcb_atom_t *)xcb_get_property_value(r))[i] == wide;
            free(r);
            if (now != maximized) printf("MAXIMIZED %d\n", now);
            maximized = now;
        }
        if (changed || kind == XCB_EXPOSE) {
            xcb_rectangle_t all = {0, 0, w, h}, inside = {BORDER, BORDER, w - 2 * BORDER, h - 2 * BORDER};
            xcb_poly_fill_rectangle(c, win, blue, 1, &all);
            xcb_poly_fill_rectangle(c, win, red, 1, &inside);
            xcb_flush(c);
            if (changed) sleep(slow);
        }
        free(e);
    }
    return 0;
}
