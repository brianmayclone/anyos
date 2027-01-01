// Build with cc -static linux_x11_resize.c -lxcb -lXau -lXdmcp.
// A red window with a blue frame that follows its size. It reports each size
// and whether it is maximized. With "fixed" it allows one size only, with a
// number of seconds it stops answering for that long after each change. With
// "again" it asks twice to be maximized, with "full" for the whole screen.
// "stale" tests a late size request between two maximizations and exits.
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

static void ask(xcb_window_t root, xcb_window_t win, int on, const char *first, const char *second) {
    xcb_client_message_event_t m = {.response_type = XCB_CLIENT_MESSAGE, .format = 32, .window = win,
                                    .type = atom("_NET_WM_STATE")};
    m.data.data32[0] = on;
    m.data.data32[1] = atom(first);
    m.data.data32[2] = second ? atom(second) : 0;
    xcb_send_event(c, 0, root, XCB_EVENT_MASK_SUBSTRUCTURE_NOTIFY | XCB_EVENT_MASK_SUBSTRUCTURE_REDIRECT, (char *)&m);
    xcb_flush(c);
}

// A program can remember its initial width even after the desktop maximized
// it. Reproduce the order of requests after leaving safe mode in Writer.
static int stale_size(xcb_screen_t *s, xcb_window_t win) {
    const char *wide = "_NET_WM_STATE_MAXIMIZED_HORZ", *tall = "_NET_WM_STATE_MAXIMIZED_VERT";
    alarm(20);
    xcb_map_window(c, win);
    ask(s->root, win, 1, wide, tall);
    int restoring = 0;
    xcb_generic_event_t *e;
    while ((e = xcb_wait_for_event(c))) {
        int kind = e->response_type & 127;
        if (!kind) {
            fprintf(stderr, "X11 error %u\n", ((xcb_generic_error_t *)e)->error_code);
            free(e);
            return 1;
        }
        if (kind != XCB_CONFIGURE_NOTIFY) {
            free(e);
            continue;
        }
        xcb_configure_notify_event_t n = *(xcb_configure_notify_event_t *)e;
        free(e);
        if (n.window != win) continue;
        printf("CONFIGURE %d %d %u %u\n", n.x, n.y, n.width, n.height);
        if (restoring) {
            if (n.width == s->width_in_pixels) continue;
            if (n.width < 64 || n.height < 64) return 1;
            puts("RESIZE-STALE-PASS");
            return 0;
        }
        if (n.width != s->width_in_pixels || n.height < 64) continue;
        uint32_t stale[] = {0, 0, 1, 758};
        xcb_configure_window(c, win, XCB_CONFIG_WINDOW_X | XCB_CONFIG_WINDOW_Y |
                             XCB_CONFIG_WINDOW_WIDTH | XCB_CONFIG_WINDOW_HEIGHT, stale);
        ask(s->root, win, 1, wide, tall);
        // GetGeometry sees both requests even if the second one was a no-op.
        xcb_get_geometry_reply_t *r = xcb_get_geometry_reply(c, xcb_get_geometry(c, win), NULL);
        if (!r) return 1;
        printf("REPEATED %d %d %u %u\n", r->x, r->y, r->width, r->height);
        int same = r->x == n.x && r->y == n.y && r->width == n.width && r->height == n.height;
        free(r);
        if (!same) return 1;
        restoring = 1;
        ask(s->root, win, 0, wide, tall);
    }
    return 1;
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
    int stale = argc > 1 && !strcmp(argv[1], "stale");
    int w = stale ? 1 : 400, h = stale ? 641 : 300;
    xcb_create_window(c, XCB_COPY_FROM_PARENT, win, s->root, 0, 0, w, h, 0, XCB_WINDOW_CLASS_INPUT_OUTPUT,
                      s->root_visual, XCB_CW_BACK_PIXEL | XCB_CW_EVENT_MASK, values);
    if (stale) return stale_size(s, win);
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
    if (argc > 1 && !strcmp(argv[1], "full")) ask(s->root, win, 1, "_NET_WM_STATE_FULLSCREEN", NULL);
    if (argc > 1 && !strcmp(argv[1], "again"))
        for (int i = 0; i < 2; i++, sleep(1))
            ask(s->root, win, 1, "_NET_WM_STATE_MAXIMIZED_HORZ", "_NET_WM_STATE_MAXIMIZED_VERT");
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
