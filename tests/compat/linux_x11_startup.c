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
    // SDL resets the screensaver during active gameplay. Reject invalid
    // modes with BadValue, and leave the display connection usable.
    for (unsigned mode = 0; !status && mode <= 2; mode++) {
        xcb_generic_error_t *e = xcb_request_check(c, xcb_force_screen_saver_checked(c, mode));
        if (mode == 2 ? (!e || e->error_code != XCB_VALUE) : e != NULL)
            status = 7;
        free(e);
    }
    // GTK rings the X keyboard bell on invalid input. A protocol error
    // on a valid percentage would terminate the application.
    const int8_t checks[] = { -100, 0, 100, 101 };
    for (size_t i = 0; !status && i < sizeof(checks) / sizeof(*checks); i++) {
        xcb_generic_error_t *e = xcb_request_check(c, xcb_bell_checked(c, checks[i]));
        if (checks[i] == 101 ? (!e || e->error_code != XCB_VALUE) : e != NULL)
            status = 23;
        free(e);
    }
    xcb_disconnect(c);
    return status;
}

// GTK can close a display with unread replies, then open a fresh one.
// The server must retire that connection without terminating the client.
static int reconnect_with_unread_replies(void) {
    for (int pass = 0; pass < 5; pass++) {
        xcb_connection_t *c = xcb_connect(NULL, NULL);
        int status = sync_display(c);
        if (!status) {
            for (int i = 0; i < 64; i++)
                xcb_get_input_focus(c);
            if (xcb_flush(c) <= 0)
                status = 22;
        }
        if (c)
            xcb_disconnect(c);
        if (status)
            return status;
        usleep(100000);
    }
    puts("LXE_EARLY_CLOSE_OK");
    return 0;
}

static int retained_resources(void) {
    xcb_connection_t *reader = xcb_connect(NULL, NULL);
    if (sync_display(reader))
        return 24;
    for (int mode = 0; mode <= 2; mode++) {
        xcb_connection_t *c = xcb_connect(NULL, NULL);
        if (sync_display(c))
            return 25;
        xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
        xcb_pixmap_t pix = xcb_generate_id(c);
        xcb_create_pixmap(c, s->root_depth, pix, s->root, 28, 19);
        xcb_generic_error_t *e = xcb_request_check(c, xcb_set_close_down_mode_checked(c, mode));
        if (e)
            return 26;
        xcb_disconnect(c);
        usleep(300000);
        xcb_get_geometry_reply_t *r = xcb_get_geometry_reply(
            reader, xcb_get_geometry(reader, pix), NULL);
        if (mode ? (!r || r->width != 28 || r->height != 19) : r != NULL)
            return 27;
        free(r);
        e = xcb_request_check(reader, xcb_kill_client_checked(reader, 0));
        if (e)
            return 28;
        r = xcb_get_geometry_reply(reader, xcb_get_geometry(reader, pix), NULL);
        if ((mode == XCB_CLOSE_DOWN_RETAIN_PERMANENT) != (r != NULL))
            return 29;
        free(r);
    }
    xcb_disconnect(reader);
    puts("LXE_RETAIN_OK");
    return 0;
}

static xcb_window_t map_view(xcb_connection_t *c) {
    xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
    xcb_window_t win = xcb_generate_id(c);
    xcb_create_window(c, s->root_depth, win, s->root, 50, 50, 200, 125, 0,
                      XCB_WINDOW_CLASS_INPUT_OUTPUT, s->root_visual, 0, NULL);
    xcb_map_window(c, win);
    return sync_display(c) ? XCB_NONE : win;
}

static xcb_atom_t find_atom(xcb_connection_t *c, const char *name) {
    xcb_intern_atom_reply_t *r = xcb_intern_atom_reply(
        c, xcb_intern_atom(c, 1, strlen(name), name), NULL);
    xcb_atom_t atom = r ? r->atom : XCB_NONE;
    free(r);
    return atom;
}

static int fullscreen_window(void) {
    xcb_connection_t *c = xcb_connect(NULL, NULL);
    if (sync_display(c))
        return 2;
    xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
    xcb_atom_t state = find_atom(c, "_NET_WM_STATE");
    xcb_atom_t fullscreen = find_atom(c, "_NET_WM_STATE_FULLSCREEN");
    xcb_window_t win = map_view(c);
    if (!state || !fullscreen || !win)
        return 15;
    for (int enter = 1; enter >= 0; --enter) {
        xcb_client_message_event_t event = {
            .response_type = XCB_CLIENT_MESSAGE, .window = win, .type = state,
            .format = 32, .data.data32 = {enter, fullscreen, 0, 1, 0}
        };
        xcb_send_event(c, 0, s->root,
                       XCB_EVENT_MASK_SUBSTRUCTURE_REDIRECT | XCB_EVENT_MASK_SUBSTRUCTURE_NOTIFY,
                       (const char *)&event);
        xcb_flush(c);
        // Wait for the compositor confirmation, not just X11 request parsing.
        int ok = 0;
        for (int i = 0; !ok && i < 80; ++i) {
            usleep(50000);
            xcb_get_geometry_reply_t *g =
                xcb_get_geometry_reply(c, xcb_get_geometry(c, win), NULL);
            xcb_get_property_reply_t *r = xcb_get_property_reply(c,
                xcb_get_property(c, 0, win, state, XCB_ATOM_ATOM, 0, 16), NULL);
            ok = g && g->width == (enter ? s->width_in_pixels : 200) &&
                 g->height == (enter ? s->height_in_pixels : 125) &&
                 r && r->format == 32 && r->value_len == (unsigned)enter &&
                 (!enter || *(xcb_atom_t *)xcb_get_property_value(r) == fullscreen);
            free(g);
            free(r);
        }
        if (!ok)
            return enter ? 16 : 17;
    }
    xcb_disconnect(c);
    puts("LXE_X11_FULLSCREEN_OK");
    return 0;
}

static int argb_window(void) {
    xcb_connection_t *c = xcb_connect(NULL, NULL);
    if (sync_display(c))
        return 2;
    const xcb_setup_t *setup = xcb_get_setup(c);
    xcb_screen_t *s = xcb_setup_roots_iterator(setup).data;
    xcb_visualid_t visual = XCB_NONE;
    for (xcb_depth_iterator_t d = xcb_screen_allowed_depths_iterator(s); d.rem; xcb_depth_next(&d)) {
        if (d.data->depth != 32)
            continue;
        for (xcb_visualtype_iterator_t v = xcb_depth_visuals_iterator(d.data); v.rem; xcb_visualtype_next(&v)) {
            if (v.data->_class == XCB_VISUAL_CLASS_TRUE_COLOR && v.data->red_mask == 0xff0000 &&
                v.data->green_mask == 0xff00 && v.data->blue_mask == 0xff) {
                visual = v.data->visual_id;
                break;
            }
        }
    }
    if (!visual || visual == s->root_visual || s->root_depth != 24)
        return 12;

    xcb_colormap_t map = xcb_generate_id(c);
    xcb_create_colormap(c, XCB_COLORMAP_ALLOC_NONE, map, s->root, visual);
    xcb_window_t win = xcb_generate_id(c);
    const uint32_t attrs[] = {0, 0, map};
    xcb_create_window(c, 32, win, s->root, 50, 50, 200, 125, 0,
                      XCB_WINDOW_CLASS_INPUT_OUTPUT, visual,
                      XCB_CW_BACK_PIXEL | XCB_CW_BORDER_PIXEL | XCB_CW_COLORMAP, attrs);
    xcb_map_window(c, win);
    xcb_get_window_attributes_reply_t *r =
        xcb_get_window_attributes_reply(c, xcb_get_window_attributes(c, win), NULL);
    if (!r || r->visual != visual || r->colormap != map)
        return 13;
    free(r);
    xcb_pixmap_t pix = xcb_generate_id(c);
    xcb_create_pixmap(c, 32, pix, win, 4, 1);
    xcb_gcontext_t gc = xcb_generate_id(c);
    xcb_create_gc(c, gc, pix, 0, NULL);
    const uint32_t pixels[] = {0, 0x40102030, 0x80553311, 0xff102030};
    xcb_put_image(c, XCB_IMAGE_FORMAT_Z_PIXMAP, pix, gc, 4, 1, 0, 0, 0, 32,
                  sizeof pixels, (const uint8_t *)pixels);
    xcb_copy_area(c, pix, win, gc, 0, 0, 0, 0, 4, 1);
    xcb_get_image_reply_t *img = xcb_get_image_reply(c,
        xcb_get_image(c, XCB_IMAGE_FORMAT_Z_PIXMAP, win, 0, 0, 4, 1, UINT32_MAX), NULL);
    if (!img || img->depth != 32 || img->visual != visual ||
        xcb_get_image_data_length(img) != sizeof pixels ||
        memcmp(xcb_get_image_data(img), pixels, sizeof pixels))
        return 14;
    free(img);

    // A renderer connection can reuse an existing TrueColor colormap
    // owned by the UI connection on the same display.
    xcb_connection_t *helper = xcb_connect(NULL, NULL);
    if (sync_display(helper))
        return 15;
    xcb_window_t other = xcb_generate_id(helper);
    xcb_generic_error_t *e = xcb_request_check(helper,
        xcb_create_window_checked(helper, 32, other, s->root, 50, 50, 700, 440, 0,
            XCB_WINDOW_CLASS_INPUT_OUTPUT, visual,
            XCB_CW_BACK_PIXEL | XCB_CW_BORDER_PIXEL | XCB_CW_COLORMAP, attrs));
    if (e) {
        printf("LXE_X11_PEER_CREATE_ERROR %u\n", e->error_code);
        return 16;
    }
    r = xcb_get_window_attributes_reply(helper, xcb_get_window_attributes(helper, other), NULL);
    if (!r || r->colormap != map || r->visual != visual)
        return 17;
    free(r);
    const uint32_t wrong[] = {s->default_colormap};
    e = xcb_request_check(helper, xcb_change_window_attributes_checked(
        helper, other, XCB_CW_COLORMAP, wrong));
    if (!e || e->error_code != XCB_MATCH)
        return 18;
    free(e);
    xcb_free_colormap(c, map);
    if (sync_display(c))
        return 19;
    r = xcb_get_window_attributes_reply(helper, xcb_get_window_attributes(helper, other), NULL);
    if (!r || r->colormap != XCB_NONE)
        return 20;
    free(r);
    e = xcb_request_check(helper, xcb_change_window_attributes_checked(
        helper, other, XCB_CW_COLORMAP, &map));
    if (!e || e->error_code != XCB_COLORMAP)
        return 21;
    free(e);
    xcb_disconnect(helper);
    xcb_disconnect(c);
    puts("LXE_X11_ARGB_OK");
    return 0;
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
    if (!strcmp(argv[1], "retain"))
        return retained_resources();
    if (!strcmp(argv[1], "reconnect"))
        return reconnect_with_unread_replies();
    if (!strcmp(argv[1], "many"))
        return concurrent_displays();
    if (!strcmp(argv[1], "fullscreen"))
        return fullscreen_window();
    if (!strcmp(argv[1], "argb"))
        return argb_window();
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
