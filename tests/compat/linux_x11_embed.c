// SPDX-License-Identifier: MIT
// Windows inside those of other connections, as video players use them.
// a owns the top window, b puts one into it, c one into that of b.
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <xcb/xcb.h>

#define check(test) do { if (!(test)) { \
    printf("x11-embed: FAIL line %d: %s\n", __LINE__, #test); exit(1); } } while (0)

enum { SIZE = 64, EVENTS = XCB_EVENT_MASK_EXPOSURE | XCB_EVENT_MASK_STRUCTURE_NOTIFY };
static xcb_connection_t *a, *b, *c;
static xcb_window_t root;
static xcb_visualid_t visual;

static void create(xcb_connection_t *x, xcb_window_t w, xcb_window_t parent, int at, int size, uint32_t color) {
    uint32_t values[] = {color, EVENTS};
    xcb_create_window(x, XCB_COPY_FROM_PARENT, w, parent, at, at, size, size, 0,
                      XCB_WINDOW_CLASS_INPUT_OUTPUT, visual, XCB_CW_BACK_PIXEL | XCB_CW_EVENT_MASK, values);
}

// Skip other events until this one arrives for the window.
static int event(xcb_connection_t *x, int type, xcb_window_t w) {
    xcb_flush(x);
    for (int ms = 0; ms < 5000; ms += 10) {
        for (xcb_generic_event_t *e; (e = xcb_poll_for_event(x));) {
            int kind = e->response_type & 0x7f;
            // Expose names its window first, the others the receiver and then the window.
            uint32_t *words = (uint32_t *)e;
            int found = kind == type && words[1] == w;
            free(e);
            if (found) return 1;
        }
        check(!xcb_connection_has_error(x));
        usleep(10000);
    }
    return 0;
}

static xcb_window_t parent_of(xcb_window_t w) {
    xcb_query_tree_reply_t *r = xcb_query_tree_reply(b, xcb_query_tree(b, w), NULL);
    xcb_window_t parent = r ? r->parent : 0;
    free(r);
    return parent;
}

static int children_of(xcb_connection_t *x, xcb_window_t w) {
    xcb_query_tree_reply_t *r = xcb_query_tree_reply(x, xcb_query_tree(x, w), NULL);
    int n = r ? xcb_query_tree_children_length(r) : -1;
    free(r);
    return n;
}

static int children(xcb_window_t w) { return children_of(a, w); }

// A picture needs a moment to come through all connections.
static int shows(xcb_window_t top, int at, uint32_t color) {
    uint32_t pixel = 0;
    for (int i = 0; i < 200; i++) {
        xcb_get_image_reply_t *r = xcb_get_image_reply(a, xcb_get_image(a, XCB_IMAGE_FORMAT_Z_PIXMAP,
            top, at, at, 1, 1, 0xffffff), NULL);
        check(r);
        pixel = *(uint32_t *)xcb_get_image_data(r) & 0xffffff;
        free(r);
        if (pixel == color) return 1;
        usleep(10000);
    }
    printf("x11-embed: at %d is %06x, not %06x\n", at, pixel, color);
    return 0;
}

static int code(xcb_connection_t *x, xcb_void_cookie_t cookie) {
    xcb_generic_error_t *e = xcb_request_check(x, cookie);
    int code = e ? e->error_code : 0;
    free(e);
    return code;
}

static xcb_window_t open_top(void) {
    xcb_window_t top = xcb_generate_id(a);
    create(a, top, root, 0, SIZE, 0x800000);
    // No window manager is needed to place it.
    xcb_change_window_attributes(a, top, XCB_CW_OVERRIDE_REDIRECT, (uint32_t[]){1});
    xcb_map_window(a, top);
    check(event(a, XCB_EXPOSE, top));
    return top;
}

int main(void) {
    a = xcb_connect(NULL, NULL);
    b = xcb_connect(NULL, NULL);
    c = xcb_connect(NULL, NULL);
    check(!xcb_connection_has_error(a) && !xcb_connection_has_error(b) && !xcb_connection_has_error(c));
    xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(a)).data;
    root = s->root;
    visual = s->root_visual;
    xcb_window_t top = open_top(), guest = xcb_generate_id(b);

    // Created inside, and told about changes of the parent
    xcb_change_window_attributes(b, top, XCB_CW_EVENT_MASK, (uint32_t[]){XCB_EVENT_MASK_STRUCTURE_NOTIFY});
    create(b, guest, top, 8, 16, 0x008000);
    xcb_map_window(b, guest);
    check(event(b, XCB_EXPOSE, guest));
    check(parent_of(guest) == top && children(top) == 1);
    check(shows(top, 10, 0x008000) && shows(top, 40, 0x800000));
    xcb_configure_window(a, top, XCB_CONFIG_WINDOW_WIDTH, (uint32_t[]){SIZE + 8});
    xcb_flush(a);
    check(event(b, XCB_CONFIGURE_NOTIFY, top));

    // The same number at once for a window of its own
    xcb_destroy_window(b, guest);
    create(b, guest, root, 0, 16, 0);
    check(event(b, XCB_DESTROY_NOTIFY, guest));
    check(parent_of(guest) == root && children(top) == 0);
    check(shows(top, 10, 0x800000));
    // and again inside
    xcb_destroy_window(b, guest);
    create(b, guest, top, 8, 32, 0x000080);
    xcb_destroy_window(b, guest);
    create(b, guest, top, 8, 32, 0x000081);
    xcb_map_window(b, guest);
    check(event(b, XCB_EXPOSE, guest));
    check(children(top) == 1 && shows(top, 10, 0x000081));

    // Moved out and in again
    xcb_reparent_window(b, guest, root, 0, 0);
    check(event(b, XCB_REPARENT_NOTIFY, guest));
    check(parent_of(guest) == root && children(top) == 0);
    xcb_reparent_window(b, guest, top, 16, 16);
    check(event(b, XCB_REPARENT_NOTIFY, guest));
    check(parent_of(guest) == top && shows(top, 10, 0x800000) && shows(top, 20, 0x000081));

    // A third connection inside the second one, and no circle
    xcb_window_t inner = xcb_generate_id(c);
    create(c, inner, guest, 4, 8, 0x808000);
    xcb_map_window(c, inner);
    check(event(c, XCB_EXPOSE, inner));
    check(shows(top, 22, 0x808000));
    check(code(a, xcb_reparent_window_checked(a, top, inner, 0, 0)) == XCB_MATCH);
    check(code(b, xcb_create_window_checked(b, XCB_COPY_FROM_PARENT, xcb_generate_id(b), top + 77, 0, 0, 1, 1, 0,
        XCB_WINDOW_CLASS_INPUT_OUTPUT, visual, 0, NULL)) == XCB_WINDOW);

    // A move that fails leaves everything as it was, also the picture.
    xcb_gcontext_t gc = xcb_generate_id(b);
    xcb_create_gc(b, gc, guest, XCB_GC_FOREGROUND, (uint32_t[]){0x123456});
    xcb_poly_fill_rectangle(b, guest, gc, 1, &(xcb_rectangle_t){20, 20, 4, 4});
    xcb_flush(b);
    check(shows(top, 37, 0x123456) && parent_of(guest) == top);
    for (xcb_generic_event_t *e; (e = xcb_poll_for_event(b));) free(e);
    check(code(b, xcb_reparent_window_checked(b, guest, guest, 0, 0)) == XCB_MATCH);
    check(code(b, xcb_reparent_window_checked(b, guest, guest + 77, 0, 0)) == XCB_WINDOW);
    check(parent_of(guest) == top && children(top) == 1);
    for (xcb_generic_event_t *e; (e = xcb_poll_for_event(b)); free(e)) {
        int kind = e->response_type & 0x7f;
        check(kind != XCB_UNMAP_NOTIFY && kind != XCB_MAP_NOTIFY && kind != XCB_REPARENT_NOTIFY);
    }
    check(shows(top, 37, 0x123456));

    // The first connection has a window inside that of the second one, first
    // directly and then in a child that the first one does not know.
    xcb_window_t second = xcb_generate_id(a), child = xcb_generate_id(b);
    create(a, second, guest, 0, 4, 0x008080);
    xcb_map_window(a, second);
    check(event(a, XCB_EXPOSE, second));
    check(parent_of(second) == guest && children_of(b, guest) == 2 && shows(top, 17, 0x008080));
    check(code(a, xcb_reparent_window_checked(a, top, second, 0, 0)) == XCB_MATCH);
    create(b, child, guest, 16, 8, 0x800080);
    xcb_map_window(b, child);
    check(event(b, XCB_EXPOSE, child));
    xcb_reparent_window(a, second, child, 0, 0);
    check(event(a, XCB_REPARENT_NOTIFY, second));
    check(parent_of(second) == child && children_of(b, child) == 1 && children_of(b, guest) == 2);
    check(shows(top, 17, 0x000081) && shows(top, 33, 0x008080) && shows(top, 38, 0x800080));
    check(code(a, xcb_reparent_window_checked(a, top, second, 0, 0)) == XCB_MATCH);
    check(parent_of(second) == child && children(top) == 1);

    // A server can refuse for lack of memory. Then the window stays too.
    xcb_pixmap_t full[3];
    for (int i = 0; i < 3; i++) {
        full[i] = xcb_generate_id(a);
        check(!code(a, xcb_create_pixmap_checked(a, s->root_depth, full[i], root, 4096, i < 2 ? 4096 : 1920)));
    }
    xcb_window_t large = xcb_generate_id(b);
    create(b, large, root, 0, 1000, 0);
    int refused = code(b, xcb_reparent_window_checked(b, large, top, 0, 0));
    check(refused ? refused == XCB_ALLOC && parent_of(large) == root : parent_of(large) == top);
    xcb_destroy_window(b, large);
    for (int i = 0; i < 3; i++) xcb_free_pixmap(a, full[i]);

    // The top window takes all of them along, also if its number comes back.
    xcb_destroy_window(a, top);
    create(a, top, root, 0, SIZE, 0x800000);
    xcb_flush(a);
    check(event(c, XCB_DESTROY_NOTIFY, inner) && event(a, XCB_DESTROY_NOTIFY, second));
    // The order of these two depends on the server.
    int seen = 0;
    xcb_flush(b);
    for (int ms = 0; ms < 5000 && seen != 3; ms += 10) {
        for (xcb_generic_event_t *e; (e = xcb_poll_for_event(b)); free(e)) {
            xcb_destroy_notify_event_t *d = (void *)e;
            if ((e->response_type & 0x7f) == XCB_DESTROY_NOTIFY) seen |= d->window == guest ? 1 : d->window == top ? 2 : 0;
        }
        usleep(10000);
    }
    check(seen == 3);
    check(parent_of(guest) == 0 && parent_of(second) == 0 && children(top) == 0);

    // A connection that ends takes its window out of the others.
    xcb_map_window(a, top);
    check(event(a, XCB_EXPOSE, top));
    xcb_window_t last = xcb_generate_id(c);
    create(c, last, top, 0, 16, 0x808080);
    xcb_map_window(c, last);
    check(event(c, XCB_EXPOSE, last) && shows(top, 4, 0x808080));
    xcb_disconnect(c);
    check(shows(top, 4, 0x800000) && children(top) == 0);
    puts("x11-embed: PASS");
    return 0;
}
