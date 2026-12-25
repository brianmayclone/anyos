// SPDX-License-Identifier: MIT
// One watcher per LXE desktop session. Convert the KDE StatusNotifierItem
// pixmap and Activate method to the private X11 server's native XEmbed path.
#define _POSIX_C_SOURCE 200809L
#include "menu.h"
#include <limits.h>
#include <time.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <xcb/xcb.h>

#define WATCHER "org.kde.StatusNotifierWatcher"
#define PATH "/StatusNotifierWatcher"
#define SNI "org.kde.StatusNotifierItem"
#define PROPS "org.freedesktop.DBus.Properties"
#define LIMIT 8
#define EDGE 16

static sd_bus *bus;
static xcb_connection_t *x;
static xcb_screen_t *screen;
static xcb_atom_t opcode, menu_atom;
static xcb_visualid_t visual;

struct item {
    char owner[256], name[256], path[256], id[512];
    xcb_window_t window;
    xcb_gcontext_t gc;
    xcb_colormap_t map;
    sd_bus_slot *pending, *status;
    int refresh, passive;
    struct tray_menu menu;
};
static struct item items[LIMIT];

static void hide(struct item *item) {
    item->pending = sd_bus_slot_unref(item->pending);
    item->refresh = 0;
    tray_menu_cancel(&item->menu);
    if (item->window) {
        xcb_destroy_window(x, item->window);
        xcb_free_gc(x, item->gc);
        xcb_free_colormap(x, item->map);
        item->window = 0;
    }
}

static void remove_item(struct item *item) {
    sd_bus_slot_unref(item->status);
    hide(item);
    sd_bus_emit_signal(bus, PATH, WATCHER, "StatusNotifierItemUnregistered", "s", item->id);
    memset(item, 0, sizeof *item);
}

static int init_x(void);
static void send_root(xcb_window_t window, xcb_atom_t type, uint32_t value);

static void paint(struct item *item, const uint8_t *argb, int size) {
    if (!x && init_x() < 0) _exit(1);
    if (!item->window) {
        item->window = xcb_generate_id(x);
        item->map = xcb_generate_id(x);
        item->gc = xcb_generate_id(x);
        xcb_create_colormap(x, XCB_COLORMAP_ALLOC_NONE, item->map, screen->root, visual);
        uint32_t attrs[] = {0, XCB_EVENT_MASK_BUTTON_RELEASE, item->map};
        xcb_create_window(x, 32, item->window, screen->root, 0, 0, EDGE, EDGE, 0,
            XCB_WINDOW_CLASS_INPUT_OUTPUT, visual,
            XCB_CW_BORDER_PIXEL | XCB_CW_EVENT_MASK | XCB_CW_COLORMAP, attrs);
        xcb_create_gc(x, item->gc, item->window, 0, NULL);
        send_root(screen->root, opcode, item->window);
    }
    // StatusNotifierItem uses network-order ARGB. XRender expects
    // premultiplied native-order pixels. Average all covered source pixels.
    uint32_t pixels[EDGE * EDGE];
    for (int j = 0; j < EDGE; ++j) {
        for (int i = 0; i < EDGE; ++i) {
            unsigned a = 0, r = 0, g = 0, b = 0, n = 0;
            for (int y = j * size / EDGE; y < ((j + 1) * size + EDGE - 1) / EDGE; ++y) {
                for (int u = i * size / EDGE; u < ((i + 1) * size + EDGE - 1) / EDGE; ++u) {
                    const uint8_t *p = argb + 4 * (y * size + u);
                    a += p[0]; r += p[1]*p[0]; g += p[2]*p[0]; b += p[3]*p[0]; ++n;
                }
            }
            pixels[j * EDGE + i] = (a/n << 24) | (r/(255*n) << 16) | (g/(255*n) << 8) | b/(255*n);
        }
    }
    xcb_put_image(x, XCB_IMAGE_FORMAT_Z_PIXMAP, item->window, item->gc,
                  EDGE, EDGE, 0, 0, 0, 32, sizeof pixels, (const uint8_t *)pixels);
    xcb_flush(x);
}

static void refresh(struct item *item);

static int pixmap(sd_bus_message *m, void *data, sd_bus_error *error) {
    (void)error;
    struct item *item = data;
    item->pending = sd_bus_slot_unref(item->pending);
    if (item->refresh) {
        item->refresh = 0;
        refresh(item);
    }
    if (sd_bus_message_enter_container(m, 'v', "a(iiay)") <= 0 ||
        sd_bus_message_enter_container(m, 'a', "(iiay)") <= 0) return 1;
    const void *best = NULL;
    int size = 0;
    for (int i = 0; i < 32 && sd_bus_message_enter_container(m, 'r', "iiay") > 0; ++i) {
        int32_t w, h;
        const void *pixels;
        size_t bytes;
        if (sd_bus_message_read(m, "ii", &w, &h) <= 0 ||
            sd_bus_message_read_array(m, 'y', &pixels, &bytes) <= 0 ||
            sd_bus_message_exit_container(m) < 0) break;
        if (w != h || w < 1 || w > 512 || bytes != 4u * w * w) continue;
        if (size < EDGE ? w > size : (w >= EDGE && w < size)) {
            size = w;
            best = pixels;
        }
    }
    if (best) paint(item, best, size);
    return 1;
}

static void refresh(struct item *item) {
    if (item->passive || item->status) return;
    if (item->pending) {
        item->refresh = 1;
        return;
    }
    sd_bus_call_method_async(bus, &item->pending, item->owner, item->path,
                             PROPS, "Get", pixmap, item, "ss", SNI, "IconPixmap");
}

static void visibility(struct item *item, const char *status) {
    item->status = sd_bus_slot_unref(item->status);
    item->passive = status && !strcmp(status, "Passive");
    if (item->passive) hide(item);
    else refresh(item);
}

static int initial_status(sd_bus_message *m, void *data, sd_bus_error *error) {
    (void)error;
    const char *value = NULL;
    if (sd_bus_message_enter_container(m, 'v', "s") > 0)
        sd_bus_message_read(m, "s", &value);
    visibility(data, value);
    return 1;
}

static int item_signal(sd_bus_message *m, void *data, sd_bus_error *error) {
    (void)data; (void)error;
    const char *sender = sd_bus_message_get_sender(m);
    const char *path = sd_bus_message_get_path(m);
    const char *status = NULL;
    if (sd_bus_message_is_signal(m, SNI, "NewStatus") > 0 &&
        sd_bus_message_read(m, "s", &status) <= 0) return 0;
    for (int i = 0; sender && path && i < LIMIT; ++i) {
        if (strcmp(items[i].owner, sender) || strcmp(items[i].path, path)) continue;
        if (status) visibility(&items[i], status);
        else refresh(&items[i]);
    }
    return 0;
}

static int changed(sd_bus_message *m, void *data, sd_bus_error *error) {
    (void)data; (void)error;
    const char *name, *old, *next;
    if (sd_bus_message_read(m, "sss", &name, &old, &next) <= 0 || !*old) return 0;
    for (int i = 0; i < LIMIT; ++i) {
        struct item *item = &items[i];
        if (!strcmp(item->owner, old) && (!strcmp(item->name, name) || !strcmp(name, old)))
            remove_item(item);
    }
    return 0;
}

static int invalid(sd_bus_message *m) {
    return sd_bus_reply_method_errorf(m, "org.freedesktop.DBus.Error.InvalidArgs", "Invalid tray item");
}

static int properties(sd_bus_message *m, int all) {
    const char *interface, *key = NULL;
    if ((all ? sd_bus_message_read(m, "s", &interface) :
               sd_bus_message_read(m, "ss", &interface, &key)) <= 0 ||
        strcmp(interface, WATCHER)) return invalid(m);

    sd_bus_message *reply = NULL;
    int rc = sd_bus_message_new_method_return(m, &reply);
    if (rc < 0) return rc;
#define ADD(call) do { rc = (call); if (rc < 0) goto finish; } while (0)
    if (all) ADD(sd_bus_message_open_container(reply, 'a', "{sv}"));
    const char *keys[] = {"IsStatusNotifierHostRegistered", "ProtocolVersion", "RegisteredStatusNotifierItems"};
    int matched = 0;
    for (int i = 0; i < 3; ++i) {
        if (key && strcmp(key, keys[i])) continue;
        matched = 1;
        if (all) {
            ADD(sd_bus_message_open_container(reply, 'e', "sv"));
            ADD(sd_bus_message_append(reply, "s", keys[i]));
        }
        if (i == 0) ADD(sd_bus_message_append(reply, "v", "b", 1));
        if (i == 1) ADD(sd_bus_message_append(reply, "v", "i", 0));
        if (i == 2) {
            ADD(sd_bus_message_open_container(reply, 'v', "as"));
            ADD(sd_bus_message_open_container(reply, 'a', "s"));
            for (int j = 0; j < LIMIT; ++j)
                if (items[j].id[0]) ADD(sd_bus_message_append(reply, "s", items[j].id));
            ADD(sd_bus_message_close_container(reply));
            ADD(sd_bus_message_close_container(reply));
        }
        if (all) ADD(sd_bus_message_close_container(reply));
    }
    if (all) ADD(sd_bus_message_close_container(reply));
    rc = matched ? sd_bus_send(bus, reply, NULL) :
         sd_bus_reply_method_errorf(m, "org.freedesktop.DBus.Error.UnknownProperty", "Unknown tray property");
finish:
    sd_bus_message_unref(reply);
    return rc;
#undef ADD
}

static int watcher(sd_bus_message *m, void *data, sd_bus_error *error) {
    (void)data; (void)error;
    if (sd_bus_message_is_method_call(m, PROPS, "Get")) return properties(m, 0);
    if (sd_bus_message_is_method_call(m, PROPS, "GetAll")) return properties(m, 1);
    if (!sd_bus_message_is_method_call(m, WATCHER, "RegisterStatusNotifierItem")) return 0;
    const char *arg, *owner = sd_bus_message_get_sender(m);
    if (!owner || sd_bus_message_read(m, "s", &arg) <= 0) return invalid(m);
    const char *path = *arg == '/' ? arg : "/StatusNotifierItem";
    const char *name = *arg == '/' ? owner : arg;
    if (!sd_bus_object_path_is_valid(path) || !sd_bus_service_name_is_valid(name) ||
        strlen(path) >= 256 || strlen(name) >= 256 || strlen(owner) >= 256) return invalid(m);
    if (strcmp(owner, name)) {
        const char *unique;
        sd_bus_creds *creds = NULL;
        int valid = sd_bus_get_name_creds(bus, name, SD_BUS_CREDS_UNIQUE_NAME, &creds) >= 0 &&
                    sd_bus_creds_get_unique_name(creds, &unique) >= 0 && !strcmp(owner, unique);
        sd_bus_creds_unref(creds);
        if (!valid) return invalid(m);
    }
    struct item *slot = NULL;
    for (int i = 0; i < LIMIT; ++i) {
        if (!items[i].owner[0]) slot = &items[i];
        else if (!strcmp(items[i].owner, owner) && !strcmp(items[i].path, path))
            return sd_bus_reply_method_return(m, "");
    }
    if (!slot) return sd_bus_reply_method_errorf(m, "org.freedesktop.DBus.Error.LimitsExceeded", "Tray full");
    strcpy(slot->owner, owner);
    strcpy(slot->name, name);
    strcpy(slot->path, path);
    snprintf(slot->id, sizeof slot->id, "%s%s", name, path);
    int rc = sd_bus_reply_method_return(m, "");
    sd_bus_emit_signal(bus, PATH, WATCHER, "StatusNotifierItemRegistered", "s", slot->id);
    if (sd_bus_call_method_async(bus, &slot->status, slot->owner, slot->path,
                                 PROPS, "Get", initial_status, slot, "ss", SNI, "Status") < 0)
        refresh(slot);
    return rc;
}

static void send_root(xcb_window_t window, xcb_atom_t type, uint32_t value) {
    xcb_client_message_event_t request = {
        .response_type = XCB_CLIENT_MESSAGE, .format = 32, .window = window, .type = type,
    };
    request.data.data32[2] = value;
    xcb_send_event(x, 0, screen->root, 0, (const char *)&request);
    xcb_flush(x);
}

// The X11 server shows the rows as a native menu below the icon.
static void show_menu(void *data, const char *rows, size_t size) {
    struct item *item = data;
    if (!item->window) return;
    xcb_change_property(x, XCB_PROP_MODE_REPLACE, item->window, menu_atom, XCB_ATOM_STRING, 8, size, rows);
    send_root(item->window, menu_atom, 0);
}

static void open_menu(struct item *item, int px, int py) {
    item->menu.show = show_menu;
    item->menu.data = item;
    tray_menu_open(bus, &item->menu, item->owner, item->path, px, py);
}

// Some programs have only a menu and no action for a click.
static int activated(sd_bus_message *m, void *data, sd_bus_error *error) {
    (void)error;
    struct item *item = data;
    const char *sender = sd_bus_message_get_sender(m);
    if (sd_bus_message_is_method_error(m, NULL) && sender && !strcmp(sender, item->owner))
        open_menu(item, 0, 0);
    return 1;
}

static void clicked(const xcb_button_release_event_t *btn) {
    for (int i = 0; i < LIMIT; ++i) {
        struct item *item = &items[i];
        if (!item->window || item->window != btn->event) continue;
        if (btn->detail == 1)
            sd_bus_call_method_async(bus, NULL, item->owner, item->path, SNI, "Activate",
                                     activated, item, "ii", (int)btn->root_x, (int)btn->root_y);
        else if (btn->detail == 3)
            open_menu(item, btn->root_x, btn->root_y);
    }
}

static void chosen(const xcb_client_message_event_t *event) {
    for (int i = 0; i < LIMIT; ++i)
        if (items[i].window && items[i].window == event->window && event->type == menu_atom)
            tray_menu_choose(bus, &items[i].menu, (int32_t)event->data.data32[0]);
}

static xcb_atom_t atom(const char *name) {
    xcb_intern_atom_reply_t *r = xcb_intern_atom_reply(x, xcb_intern_atom(x, 0, strlen(name), name), NULL);
    xcb_atom_t value = r ? r->atom : 0;
    free(r);
    return value;
}

static int init_x(void) {
    x = xcb_connect(NULL, NULL);
    if (!x || xcb_connection_has_error(x)) return -1;
    screen = xcb_setup_roots_iterator(xcb_get_setup(x)).data;
    if (!screen) return -1;
    xcb_depth_iterator_t dep = xcb_screen_allowed_depths_iterator(screen);
    for (; dep.rem; xcb_depth_next(&dep)) {
        if (dep.data->depth != 32) continue;
        xcb_visualtype_iterator_t v = xcb_depth_visuals_iterator(dep.data);
        if (v.rem) visual = v.data->visual_id;
    }
    opcode = atom("_NET_SYSTEM_TRAY_OPCODE");
    menu_atom = atom("_ANYOS_TRAY_MENU");
    return opcode && menu_atom && visual ? 0 : -1;
}

int main(void) {
    if (sd_bus_open_user(&bus) < 0 ||
        sd_bus_add_object(bus, NULL, PATH, watcher, NULL) < 0 ||
        sd_bus_add_match(bus, NULL, "type='signal',sender='org.freedesktop.DBus',"
                         "interface='org.freedesktop.DBus',member='NameOwnerChanged'", changed, NULL) < 0 ||
        sd_bus_add_match(bus, NULL, "type='signal',interface='" SNI "',member='NewIcon'", item_signal, NULL) < 0 ||
        sd_bus_add_match(bus, NULL, "type='signal',interface='" SNI "',member='NewStatus'", item_signal, NULL) < 0 ||
        sd_bus_request_name(bus, WATCHER, 0) < 0) return 1;
    signal(SIGPIPE, SIG_IGN);
    (void)write(STDOUT_FILENO, "1", 1);
    close(STDOUT_FILENO);
    // Keep an idle watcher off the X11 connection list until an icon arrives.
    while (1) {
        int more = sd_bus_process(bus, NULL);
        if (more < 0) break;
        if (x) {
            xcb_generic_event_t *event;
            while ((event = xcb_poll_for_event(x))) {
                if ((event->response_type & 127) == XCB_BUTTON_RELEASE) clicked((void *)event);
                if ((event->response_type & 127) == XCB_CLIENT_MESSAGE) chosen((void *)event);
                free(event);
            }
            if (xcb_connection_has_error(x)) break;
            xcb_flush(x);
        }
        if (more) continue;
        struct pollfd fds[] = {
            {sd_bus_get_fd(bus), sd_bus_get_events(bus), 0},
            {x ? xcb_get_file_descriptor(x) : -1, POLLIN, 0},
        };
        // An unresponsive item must expire even if no more bus events
        // arrive. sd-bus reports absolute deadlines in monotonic usec.
        uint64_t deadline;
        if (sd_bus_get_timeout(bus, &deadline) < 0) break;
        int wait = -1;
        if (deadline != UINT64_MAX) {
            struct timespec ts;
            if (clock_gettime(CLOCK_MONOTONIC, &ts)) break;
            uint64_t now = (uint64_t)ts.tv_sec * 1000000 + ts.tv_nsec / 1000;
            uint64_t us = deadline <= now ? 0 : deadline - now;
            wait = us > (uint64_t)INT_MAX * 1000 ? INT_MAX : (int)((us + 999) / 1000);
        }
        if (fds[0].fd < 0 || fds[0].events < 0 || poll(fds, 2, wait) < 0) break;
    }
    return 0;
}
