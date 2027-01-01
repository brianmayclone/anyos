// SPDX-License-Identifier: MIT
// X11 recipient for the desktop transfer test. Only respond to a drop or
// a keyboard shortcut. Log matches against the fixture, never clipboard data.
// With --large, copy in one guest process and paste in another after closing
// the first to test the desktop clipboard rather than a local X11 selection.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <xcb/xcb.h>

static xcb_connection_t *c;
static xcb_window_t window, source;
static xcb_atom_t clip, targets, utf8, html, files, result, selection;
static xcb_atom_t enter, position, status, leave, drop, finished, copy;
static const char text[] = "Grüße 🐧";
static const char *plain = text;
static int overflow;
static const char rich[] = "<b>Grüße 🐧</b>";
static const char uri[] = "file:///home/lxe-0/Documents/Gr%C3%BCne%20Wiese.txt\r\n";
static const char path[] = "/home/lxe-0/Documents/Grüne Wiese.txt";
static int accepted;

static xcb_atom_t atom(const char *name) {
    xcb_intern_atom_reply_t *r = xcb_intern_atom_reply(
        c, xcb_intern_atom(c, 0, strlen(name), name), NULL);
    if (!r || !r->atom) exit(2);
    xcb_atom_t a = r->atom;
    free(r);
    return a;
}

static void answer(xcb_atom_t type, int success) {
    xcb_client_message_event_t reply = {
        .response_type = XCB_CLIENT_MESSAGE, .window = source, .format = 32, .type = type,
    };
    reply.data.data32[0] = window;
    reply.data.data32[1] = success | (type == status ? 2 : 0);
    reply.data.data32[type == status ? 4 : 2] = success ? copy : 0;
    xcb_send_event(c, 0, source, 0, (const char *)&reply);
}

static void message(xcb_client_message_event_t *e) {
    uint32_t *d = e->data.data32;
    if (e->format != 32 || e->window != window) return;
    if (e->type == enter) {
        source = d[0];
        accepted = d[2] == files || d[3] == files || d[4] == files;
        printf("TRANSFER enter files=%d\n", accepted);
    } else if (source && source == d[0]) {
        if (e->type == position) {
            answer(status, accepted);
        } else if (e->type == leave) {
            source = 0;
            puts("TRANSFER leave");
        } else if (e->type == drop) {
            puts("TRANSFER drop");
            if (accepted)
                xcb_convert_selection(c, window, selection, files, result, d[2]);
            else
                answer(finished, 0);
        }
    }
}

static int file_ok(void) {
    char data[sizeof text + 1];
    FILE *f = fopen(path, "rb");
    if (!f) return 0;
    size_t n = fread(data, 1, sizeof data, f);
    int ok = feof(f) && !ferror(f) && n == sizeof text - 1 && !memcmp(data, text, n);
    fclose(f);
    return ok;
}

static void received(xcb_selection_notify_event_t *e) {
    if (e->target == targets) {
        xcb_get_property_reply_t *r = xcb_get_property_reply(c,
            xcb_get_property(c, 1, window, result, XCB_ATOM_ATOM, 0, 256), NULL);
        xcb_atom_t target = XCB_NONE;
        if (e->property == result && r && r->format == 32 && !r->bytes_after) {
            uint32_t *types = xcb_get_property_value(r);
            for (unsigned i = 0; i < r->value_len; ++i) {
                if (types[i] == files) { target = files; break; }
                if (types[i] == utf8) target = utf8;
            }
        }
        free(r);
        if (target)
            xcb_convert_selection(c, window, clip, target, result, e->time);
        else
            puts("TRANSFER paste unavailable match=0 ok=0");
        return;
    }
    int drag = e->selection == selection;
    const char *want = e->target == files ? uri : e->target == html ? rich : plain;
    int match = 0;
    if (e->property == result) {
        xcb_get_property_reply_t *r = xcb_get_property_reply(c,
            xcb_get_property(c, 1, window, result, XCB_ATOM_ANY, 0, (strlen(want) + 3) / 4), NULL);
        match = r && r->format == 8 && r->type == e->target && !r->bytes_after &&
            xcb_get_property_value_length(r) == (int)strlen(want) &&
            !memcmp(xcb_get_property_value(r), want, strlen(want));
        free(r);
    }
    int ok = match && (e->target != files || file_ok());
    printf("TRANSFER %s %s match=%d ok=%d\n", drag ? "drag" : "paste",
           e->target == files ? "files" : e->target == html ? "html" : "text", match, ok);
    if (drag && source) {
        answer(finished, ok);
        source = 0;
    }
}

static void provide(xcb_selection_request_event_t *e) {
    xcb_selection_notify_event_t reply = {
        .response_type = XCB_SELECTION_NOTIFY, .time = e->time, .requestor = e->requestor,
        .selection = e->selection, .target = e->target, .property = e->property,
    };
    uint32_t types[] = {targets, utf8, html};
    if (e->target == targets) {
        xcb_change_property(c, 0, e->requestor, e->property, XCB_ATOM_ATOM, 32,
                            plain == text ? 3 : 2, types);
    } else if (e->target == utf8 || (e->target == html && plain == text)) {
        const char *bytes = e->target == utf8 ? plain : rich;
        xcb_change_property(c, 0, e->requestor, e->property, e->target, 8, strlen(bytes), bytes);
        if (e->target == utf8) {
            size_t total = strlen(bytes);
            // Append in ordinary X11 requests, without requiring BIG-REQUESTS.
            while (overflow && total < 1024 * 1024 + 1) {
                size_t n = 1024 * 1024 + 1 - total;
                if (n > strlen(bytes)) n = strlen(bytes);
                xcb_change_property(c, XCB_PROP_MODE_APPEND, e->requestor, e->property, utf8, 8, n, bytes);
                total += n;
            }
            printf("TRANSFER provided text bytes=%zu\n", total);
        }
    } else {
        reply.property = XCB_NONE;
    }
    // SendEvent takes exactly 32 bytes, even for shorter events.
    char wire[32] = {0};
    memcpy(wire, &reply, sizeof reply);
    xcb_send_event(c, 0, e->requestor, 0, wire);
}

int main(int argc, char **argv) {
    overflow = argc == 2 && !strcmp(argv[1], "--overflow");
    if (overflow || (argc == 2 && !strcmp(argv[1], "--large"))) {
        static char sample[200 * 1024 + 1];
        for (size_t i = 0; i < sizeof sample - 1; ++i) sample[i] = 'a' + i % 26;
        if (overflow) sample[0] = '!';
        memcpy(sample + 65535, "🐧", sizeof "🐧" - 1);
        memcpy(sample + sizeof sample - sizeof text, text, sizeof text);
        plain = sample;
    } else if (argc != 1) {
        return 3;
    }
    setbuf(stdout, NULL);
    c = xcb_connect(NULL, NULL);
    if (xcb_connection_has_error(c)) return 1;
    xcb_screen_t *s = xcb_setup_roots_iterator(xcb_get_setup(c)).data;
    window = xcb_generate_id(c);
    uint32_t values[] = {0x3366aa, XCB_EVENT_MASK_BUTTON_PRESS | XCB_EVENT_MASK_KEY_PRESS};
    xcb_create_window(c, s->root_depth, window, s->root, 0, 0, 300, 160, 0,
        XCB_WINDOW_CLASS_INPUT_OUTPUT, s->root_visual, XCB_CW_BACK_PIXEL | XCB_CW_EVENT_MASK, values);
    clip = atom("CLIPBOARD"); targets = atom("TARGETS"); utf8 = atom("UTF8_STRING");
    html = atom("text/html"); files = atom("text/uri-list"); result = atom("TRANSFER_RESULT");
    selection = atom("XdndSelection"); enter = atom("XdndEnter"); position = atom("XdndPosition");
    status = atom("XdndStatus"); leave = atom("XdndLeave"); drop = atom("XdndDrop");
    finished = atom("XdndFinished"); copy = atom("XdndActionCopy");
    uint32_t version = 5;
    xcb_change_property(c, 0, window, atom("XdndAware"), XCB_ATOM_ATOM, 32, 1, &version);
    xcb_change_property(c, 0, window, XCB_ATOM_WM_NAME, XCB_ATOM_STRING, 8, 8, "Transfer");
    xcb_map_window(c, window);
    xcb_flush(c);
    printf("TRANSFER ready fixture=%d\n", file_ok());
    xcb_generic_event_t *event;
    while ((event = xcb_wait_for_event(c))) {
        switch (event->response_type & 127) {
        case XCB_CLIENT_MESSAGE: message((void *)event); break;
        case XCB_SELECTION_NOTIFY: received((void *)event); break;
        case XCB_SELECTION_REQUEST: provide((void *)event); break;
        case XCB_BUTTON_PRESS: puts("TRANSFER click"); break;
        case XCB_KEY_PRESS: {
            xcb_key_press_event_t *key = (void *)event;
            if (!(key->state & XCB_MOD_MASK_CONTROL)) break;
            if (key->detail == 24 && plain != text) { // Ctrl+Q in the large-text test
                free(event);
                xcb_disconnect(c);
                return 0;
            }
            if (key->detail == 54) {
                xcb_set_selection_owner(c, window, clip, key->time);
                puts("TRANSFER copy");
            } else if (key->detail == 55) {
                xcb_atom_t target = key->state & XCB_MOD_MASK_SHIFT ? files :
                                    key->state & XCB_MOD_MASK_1 ? html : targets;
                puts("TRANSFER request");
                xcb_convert_selection(c, window, clip, target, result, key->time);
            }
            break;
        }
        }
        free(event);
        xcb_flush(c);
    }
    return 0;
}
