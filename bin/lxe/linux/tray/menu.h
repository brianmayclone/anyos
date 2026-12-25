// SPDX-License-Identifier: MIT
// The menu of a StatusNotifierItem (com.canonical.dbusmenu). The X11 server
// shows it as a native menu; this part reads the rows and reports the choice.
#pragma once
#include "bus.h"

#define MENU_ROWS 64
#define MENU_TEXT 8192

struct tray_menu {
    char owner[256], item[256], path[256];
    sd_bus_slot *call;
    int32_t parent;             // the row whose rows are wanted, 0 for the menu
    int32_t submenus[MENU_ROWS];
    int submenu_count;
    int x, y;
    // One line per row: number, tab, letters, tab, text. The letters are
    // s (separator), d (disabled), c (checked) and m (opens a submenu).
    void (*show)(void *data, const char *rows, size_t size);
    void *data;
};

// Ask the program for its menu. Programs without one get ContextMenu.
void tray_menu_open(sd_bus *bus, struct tray_menu *menu, const char *owner, const char *item, int x, int y);
// Report the chosen row, or show the rows of a submenu.
void tray_menu_choose(sd_bus *bus, struct tray_menu *menu, int32_t row);
void tray_menu_cancel(struct tray_menu *menu);
