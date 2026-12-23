// SPDX-License-Identifier: MIT
// The menu of a PE32+ window in the menu bar of the desktop. The desktop does
// not ask when a menu opens, so the program is told in the idle time after an
// input, and the menu is only sent again when something in it changed.
u32 wxe_menu_describe(uintptr_t menu, u8 *out, u32 room);
uintptr_t wxe_menu_popup(uintptr_t menu, u32 index);
DISPATCH_IMPORT int WxeWindowMenu(uintptr_t, u32, const void *);
uintptr_t LoadMenuW(uintptr_t, const u16 *);
uintptr_t GetClassLongPtrW(uintptr_t, int);
enum { MENU_ROOM = 60000, MENU_PAUSE = 150 };
static u32 menus_due, menus_sent; // an input since the last look, tick of the last look

static void menu_input(u32 message) {
    // Not for moves, timers and painting: they come all the time.
    if (message == 0x0f || message == 0x113 || message == 0x200 || message == 0xa0) return;
    __atomic_store_n(&menus_due, 1, __ATOMIC_RELAXED);
}
// A window without a menu of its own shows the one of its class.
static void class_menu(uintptr_t h) {
    uintptr_t name = GetClassLongPtrW(h, -8), menu = name ? LoadMenuW(GetClassLongPtrW(h, -16), (const u16 *)name) : 0;
    if (!menu) return;
    enter();
    Window64 *b = binding(h);
    if (b && !b->id) b->id = menu, menu = 0;
    leave();
    if (menu) DestroyMenu(menu);
}
static void send_menu(uintptr_t h, u32 serial, uintptr_t menu) {
    if (menu) {
        call_bound(h, serial, 0x116, menu, 0); // WM_INITMENU
        uintptr_t popup;
        for (u32 i = 0; i < 32 && (popup = wxe_menu_popup(menu, i)) != UINTPTR_MAX; ++i) {
            if (!popup) continue;
            call_bound(h, serial, 0x117, popup, i);     // WM_INITMENUPOPUP
            call_bound(h, serial, 0x125, popup, 0);     // WM_UNINITMENUPOPUP
        }
    }
    u8 *data = malloc(MENU_ROOM);
    if (!data) return;
    u32 size = menu ? wxe_menu_describe(menu, data, MENU_ROOM) : 0, hash = 2166136261u;
    for (u32 i = 0; i < size; ++i) hash = (hash ^ data[i]) * 16777619u;
    if (!size) hash = 0;
    enter();
    Window64 *b = binding(h);
    int changed = b && b->serial == serial && b->menu_hash != hash;
    leave();
    if (changed && WxeWindowMenu(h, size, data)) {
        enter();
        b = binding(h);
        if (b && b->serial == serial) b->menu_hash = hash;
        leave();
    }
    free(data);
}
static void refresh_menus(void) {
    if (!__atomic_load_n(&menus_due, __ATOMIC_RELAXED) || GetTickCount() - menus_sent < MENU_PAUSE) return;
    static u32 busy; // the window procedures may pump messages
    if (__atomic_exchange_n(&busy, 1, __ATOMIC_ACQUIRE)) return;
    __atomic_store_n(&menus_due, 0, __ATOMIC_RELAXED);
    int mine = 0;
    for (unsigned i = 0; i < WINDOWS; ++i) {
        enter();
        Window64 *b = &bindings[i];
        uintptr_t h = b->h, menu = b->id;
        u32 serial = b->serial, sent = b->menu_hash;
        int root = h && !child_parent(b), shown = b->shown || (b->style & 0x10000000);
        int own = b->tid == me();
        leave();
        if (!root || !shown || (!menu && !sent)) continue;
        if (!own) {
            mine = 1; // its own thread still has to look
            continue;
        }
        send_menu(h, serial, IsMenu(menu) ? menu : 0);
    }
    if (mine) __atomic_store_n(&menus_due, 1, __ATOMIC_RELAXED);
    menus_sent = GetTickCount();
    __atomic_store_n(&busy, 0, __ATOMIC_RELEASE);
}
