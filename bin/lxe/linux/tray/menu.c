// SPDX-License-Identifier: MIT
#define _POSIX_C_SOURCE 200809L
#include "menu.h"
#include <stdio.h>
#include <string.h>
#include <time.h>

#define SNI "org.kde.StatusNotifierItem"
#define DBUSMENU "com.canonical.dbusmenu"
#define PROPS "org.freedesktop.DBus.Properties"

struct row {
    int32_t id;
    int hidden, separator, disabled, checked, submenu;
    const char *label;
};

static int ignored(sd_bus_message *m, void *data, sd_bus_error *error) {
    (void)m; (void)data; (void)error;
    return 1;
}

// An underscore marks the access key, two of them are one real underscore.
static size_t add_label(char *out, size_t used, const char *label) {
    for (; *label && used < MENU_TEXT - 2; ++label) {
        if (*label == '_' && *++label != '_' && !*label) break;
        out[used++] = (unsigned char)*label < 32 ? ' ' : *label;
    }
    return used;
}

static int read_value(sd_bus_message *m, struct row *row, const char *key) {
    const char *text = "";
    int32_t number = 0;
    int flag = 0;
    if (!strcmp(key, "label") || !strcmp(key, "type") || !strcmp(key, "children-display")) {
        if (sd_bus_message_enter_container(m, 'v', "s") <= 0 || sd_bus_message_read(m, "s", &text) <= 0) return -1;
        if (*key == 'l') row->label = text;
        else if (*key == 't') row->separator = !strcmp(text, "separator");
        else row->submenu = !strcmp(text, "submenu");
    } else if (!strcmp(key, "enabled") || !strcmp(key, "visible")) {
        if (sd_bus_message_enter_container(m, 'v', "b") <= 0 || sd_bus_message_read(m, "b", &flag) <= 0) return -1;
        if (*key == 'e') row->disabled = !flag;
        else row->hidden = !flag;
    } else if (!strcmp(key, "toggle-state")) {
        if (sd_bus_message_enter_container(m, 'v', "i") <= 0 || sd_bus_message_read(m, "i", &number) <= 0) return -1;
        row->checked = number == 1;
    } else {
        return sd_bus_message_skip(m, "v");
    }
    return sd_bus_message_exit_container(m);
}

static int read_row(sd_bus_message *m, struct row *row) {
    *row = (struct row){.label = ""};
    if (sd_bus_message_enter_container(m, 'v', "(ia{sv}av)") <= 0 ||
        sd_bus_message_enter_container(m, 'r', "ia{sv}av") <= 0 ||
        sd_bus_message_read(m, "i", &row->id) <= 0 ||
        sd_bus_message_enter_container(m, 'a', "{sv}") <= 0) return -1;
    int more;
    while ((more = sd_bus_message_enter_container(m, 'e', "sv")) > 0) {
        const char *key;
        if (sd_bus_message_read(m, "s", &key) <= 0 || read_value(m, row, key) < 0 ||
            sd_bus_message_exit_container(m) < 0) return -1;
    }
    if (more < 0 || sd_bus_message_exit_container(m) < 0 || sd_bus_message_skip(m, "av") < 0 ||
        sd_bus_message_exit_container(m) < 0 || sd_bus_message_exit_container(m) < 0) return -1;
    return 0;
}

static int layout(sd_bus_message *m, void *data, sd_bus_error *error) {
    (void)error;
    struct tray_menu *menu = data;
    char rows[MENU_TEXT];
    size_t used = 0;
    uint32_t revision;
    int32_t root;
    menu->call = sd_bus_slot_unref(menu->call);
    menu->submenu_count = 0;
    if (sd_bus_message_is_method_error(m, NULL) ||
        sd_bus_message_read(m, "u", &revision) <= 0 ||
        sd_bus_message_enter_container(m, 'r', "ia{sv}av") <= 0 ||
        sd_bus_message_read(m, "i", &root) <= 0 || sd_bus_message_skip(m, "a{sv}") < 0 ||
        sd_bus_message_enter_container(m, 'a', "v") <= 0) return 1;
    for (int count = 0; count < MENU_ROWS && sd_bus_message_at_end(m, 0) == 0;) {
        struct row row;
        if (read_row(m, &row) < 0) return 1;
        if (row.hidden || used > MENU_TEXT - 64) continue;
        if (row.submenu) menu->submenus[menu->submenu_count++] = row.id;
        used += snprintf(rows + used, MENU_TEXT - used, "%d\t%s%s%s%s\t", row.id, row.separator ? "s" : "",
                         row.disabled ? "d" : "", row.checked ? "c" : "", row.submenu ? "m" : "");
        used = add_label(rows, used, row.label);
        rows[used++] = '\n';
        ++count;
    }
    if (used) menu->show(menu->data, rows, used);
    return 1;
}

// Programs may fill the menu only now. Those that need not may answer with an error.
static int prepared(sd_bus_message *m, void *data, sd_bus_error *error) {
    (void)m; (void)error;
    struct tray_menu *menu = data;
    sd_bus *bus = sd_bus_message_get_bus(m);
    menu->call = sd_bus_slot_unref(menu->call);
    sd_bus_call_method_async(bus, &menu->call, menu->owner, menu->path, DBUSMENU, "GetLayout",
                             layout, menu, "iias", menu->parent, 1, 0);
    return 1;
}

static void load(sd_bus *bus, struct tray_menu *menu, int32_t parent) {
    menu->parent = parent;
    menu->call = sd_bus_slot_unref(menu->call);
    sd_bus_call_method_async(bus, &menu->call, menu->owner, menu->path, DBUSMENU, "AboutToShow",
                             prepared, menu, "i", parent);
}

static int found(sd_bus_message *m, void *data, sd_bus_error *error) {
    (void)error;
    struct tray_menu *menu = data;
    sd_bus *bus = sd_bus_message_get_bus(m);
    const char *path = NULL;
    menu->call = sd_bus_slot_unref(menu->call);
    if (!sd_bus_message_is_method_error(m, NULL) &&
        sd_bus_message_enter_container(m, 'v', "o") > 0 && sd_bus_message_read(m, "o", &path) > 0 &&
        strlen(path) > 1 && strlen(path) < sizeof menu->path && strcmp(path, "/NO_DBUSMENU")) {
        strcpy(menu->path, path);
        load(bus, menu, 0);
    } else {
        sd_bus_call_method_async(bus, NULL, menu->owner, menu->item, SNI, "ContextMenu",
                                 ignored, NULL, "ii", menu->x, menu->y);
    }
    return 1;
}

void tray_menu_open(sd_bus *bus, struct tray_menu *menu, const char *owner, const char *item, int x, int y) {
    tray_menu_cancel(menu);
    snprintf(menu->owner, sizeof menu->owner, "%s", owner);
    snprintf(menu->item, sizeof menu->item, "%s", item);
    menu->x = x;
    menu->y = y;
    sd_bus_call_method_async(bus, &menu->call, owner, item, PROPS, "Get", found, menu, "ss", SNI, "Menu");
}

void tray_menu_choose(sd_bus *bus, struct tray_menu *menu, int32_t row) {
    if (!menu->path[0]) return;
    for (int i = 0; i < menu->submenu_count; ++i) {
        if (menu->submenus[i] == row) {
            load(bus, menu, row);
            return;
        }
    }
    sd_bus_call_method_async(bus, NULL, menu->owner, menu->path, DBUSMENU, "Event", ignored, NULL,
                             "isvu", row, "clicked", "i", 0, (uint32_t)time(NULL));
}

void tray_menu_cancel(struct tray_menu *menu) {
    menu->call = sd_bus_slot_unref(menu->call);
    menu->path[0] = 0;
    menu->submenu_count = 0;
}
