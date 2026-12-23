// SPDX-License-Identifier: MIT
// A copy of one menu item, taken under the lock of the menus.
typedef struct {
    u32 id, type, state;
    uintptr_t submenu, data;
    u16 text[240];
} MenuItem;
int wxe_menu_item(uintptr_t menu, u32 index, MenuItem *out);
