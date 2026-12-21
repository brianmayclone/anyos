// SPDX-License-Identifier: MIT
// Process-local USER32 menus. Each handle names one live generation.
#include "dispatcher.h"

DISPATCH_IMPORT void *malloc(size_t);
DISPATCH_IMPORT void free(void *);
DISPATCH_IMPORT int __stdcall InvalidateRect(uintptr_t, const int *, int);

typedef struct Entry {
    struct Entry *next;
    uintptr_t checked, unchecked;
    const u16 *text;
    u32 id, type, state;
    int allocated;
} Entry;

static const u32 commands[] = {0xf120, 0xf010, 0xf000, 0xf020, 0xf030, 0, 0xf060};
static const u16 *labels[] = {L"&Restore", L"&Move", L"&Size", L"Mi&nimize", L"Ma&ximize", L"", L"&Close"};
#define COMMANDS (sizeof commands / sizeof commands[0])

typedef struct {
    u32 handle, busy;
    Entry *items;
    Entry defaults[COMMANDS];
} Menu;
static Menu menus[256];
static u32 sequence;

uintptr_t WIN(CreateMenu, 0) CreateMenu(void) {
    u32 generation = __atomic_add_fetch(&sequence, 1, __ATOMIC_RELAXED);
    for (u32 i = 0; i < 256; i++) {
        u32 handle = 0x6d000000u | ((generation & 0xffffu) << 8) | i;
        u32 empty = 0;
        if (__atomic_compare_exchange_n(&menus[i].handle, &empty, handle, 0,
                                        __ATOMIC_ACQ_REL, __ATOMIC_RELAXED))
            return handle;
    }
    SetLastError(1158);
    return 0;
}

int WIN(IsMenu, 4) IsMenu(uintptr_t menu) {
    return menu && __atomic_load_n(&menus[menu & 255].handle, __ATOMIC_ACQUIRE) == menu;
}

// Never call the allocator or window manager with a menu slot locked.
static void unlock_menu(Menu *m) { __atomic_store_n(&m->busy, 0, __ATOMIC_RELEASE); }
static Menu *lock_menu(uintptr_t h) {
    Menu *m = &menus[h & 255];
    while (__atomic_exchange_n(&m->busy, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
    if (IsMenu(h)) return m;
    unlock_menu(m);
    SetLastError(1401);
    return NULL;
}
int WIN(DestroyMenu, 4) DestroyMenu(uintptr_t h) {
    Menu *m = lock_menu(h);
    if (!m) return 0;
    Entry *release = NULL;
    for (Entry *e = m->items, *next; e; e = next) {
        next = e->next;
        if (e->allocated) {
            e->next = release;
            release = e;
        }
    }
    m->items = NULL;
    __atomic_store_n(&m->handle, 0, __ATOMIC_RELEASE);
    unlock_menu(m);
    while (release) {
        Entry *next = release->next;
        free(release);
        release = next;
    }
    return 1;
}

void wxe_init_system_menu(uintptr_t menu, u32 style) {
    Menu *m = lock_menu(menu);
    if (!m) return;
    if (!m->items) {
        for (unsigned i = COMMANDS; i-- > 0;) {
            m->defaults[i] = (Entry){.next = m->items, .id = commands[i], .text = labels[i],
                                     .type = commands[i] ? 0 : 0x800};
            m->items = &m->defaults[i];
        }
        if (!(style & 0x21000000)) m->defaults[0].state = 3;
        if (style & 0x01000000) m->defaults[1].state = 3;
        if (!(style & 0x40000) || (style & 0x21000000)) m->defaults[2].state = 3;
        if (!(style & 0x20000) || (style & 0x20000000)) m->defaults[3].state = 3;
        if (!(style & 0x10000) || (style & 0x01000000)) m->defaults[4].state = 3;
    }
    unlock_menu(m);
}

static Entry **find_item(Menu *m, u32 id, int by_position) {
    Entry **p = &m->items;
    while (*p && !(by_position ? id-- == 0 : (*p)->id == id)) p = &(*p)->next;
    return p;
}
int WIN(InsertMenuW, 20) InsertMenuW(uintptr_t h, u32 before, u32 flags, uintptr_t id, const u16 *text) {
    if (flags & (4 | 0x10 | 0x100)) { // bitmap, submenu or owner-drawn
        SetLastError(50);
        return 0;
    }
    if (!text || flags & 0x800) {
        flags |= 0x800;
        text = L"";
        id = 0;
    }
    u32 len = 0;
    while (len < 32768 && text[len]) ++len;
    if (len == 32768) { SetLastError(87); return 0; }
    Entry *e = malloc(sizeof *e + (len + 1) * sizeof(u16));
    if (!e) { SetLastError(8); return 0; }
    u16 *copy = (u16 *)(e + 1);
    for (u32 i = 0; i <= len; ++i) copy[i] = text[i];
    *e = (Entry){.text = copy, .id = (u32)id, .type = flags & 0x4860, .state = flags & 11, .allocated = 1};
    Menu *m = lock_menu(h);
    if (!m) { free(e); return 0; }
    Entry **p = find_item(m, before, flags & 0x400);
    if (!*p && !(flags & 0x400)) {
        unlock_menu(m);
        free(e);
        SetLastError(1456);
        return 0;
    }
    e->next = *p;
    *p = e;
    unlock_menu(m);
    return 1;
}

u32 WIN(GetMenuItemID, 8) GetMenuItemID(uintptr_t h, int index) {
    Menu *m = lock_menu(h);
    if (!m) return ~0u;
    Entry *e = *find_item(m, index, 1);
    u32 id = e ? e->id : ~0u;
    unlock_menu(m);
    return id;
}
int WIN(EnableMenuItem, 12) EnableMenuItem(uintptr_t h, u32 command, u32 flags) {
    Menu *m = lock_menu(h);
    if (!m) return -1;
    Entry *e = *find_item(m, command, flags & 0x400);
    int old = -1;
    if (e) {
        old = e->state & 3;
        e->state = (e->state & ~3u) | (flags & 3);
    }
    unlock_menu(m);
    if (old < 0) SetLastError(1456);
    return old;
}
int WIN(DeleteMenu, 12) DeleteMenu(uintptr_t h, u32 command, u32 flags) {
    Menu *m = lock_menu(h);
    if (!m) return 0;
    Entry **p = find_item(m, command, flags & 0x400);
    Entry *e = *p;
    if (e) *p = e->next;
    int allocated = e && e->allocated;
    unlock_menu(m);
    if (!e) { SetLastError(1456); return 0; }
    if (allocated) free(e);
    return 1;
}
int WIN(GetMenuItemCount, 4) GetMenuItemCount(uintptr_t h) {
    Menu *m = lock_menu(h);
    if (!m) return -1;
    int count = 0;
    for (Entry *e = m->items; e; e = e->next) ++count;
    unlock_menu(m);
    return count;
}

typedef struct {
    u32 size, mask, type, state, id;
    uintptr_t submenu, checked, unchecked, data;
    u16 *text;
    u32 length;
    uintptr_t bitmap;
} MenuItemInfo;
int WIN(GetMenuItemInfoW, 16) GetMenuItemInfoW(uintptr_t h, u32 item, int by_position, MenuItemInfo *info) {
    if (!info || (info->size != sizeof *info && info->size != offsetof(MenuItemInfo, bitmap))) {
        SetLastError(87);
        return 0;
    }
    Menu *m = lock_menu(h);
    if (!m) return 0;
    Entry *e = *find_item(m, item, by_position);
    if (!e) { unlock_menu(m); SetLastError(1456); return 0; }
    u32 mask = info->mask;
    if (mask & 1) info->state = e->state;
    if (mask & 2) info->id = e->id;
    if (mask & 4) info->submenu = 0;
    if (mask & 8) { info->checked = e->checked; info->unchecked = e->unchecked; }
    if (mask & 0x110) info->type = e->type;
    if (mask & 0x20) info->data = 0;
    if (mask & 0x50) {
        u32 n = 0;
        if (info->text && info->length) {
            while (n + 1 < info->length && e->text[n]) {
                info->text[n] = e->text[n];
                ++n;
            }
            info->text[n] = 0;
        } else while (e->text[n]) ++n;
        info->length = n;
    }
    if ((mask & 0x80) && info->size == sizeof *info) info->bitmap = 0;
    unlock_menu(m);
    return 1;
}
int WIN(SetMenuItemBitmaps, 20) SetMenuItemBitmaps(uintptr_t h, u32 item, u32 flags,
                                                   uintptr_t unchecked, uintptr_t checked) {
    Menu *m = lock_menu(h);
    if (!m) return 0;
    Entry *e = *find_item(m, item, flags & 0x400);
    if (e) { e->unchecked = unchecked; e->checked = checked; }
    unlock_menu(m);
    if (!e) SetLastError(1456);
    return e != NULL;
}
int WIN(DrawMenuBar, 4) DrawMenuBar(uintptr_t h) {
    if (!h) { SetLastError(1400); return 0; }
    return InvalidateRect(h, NULL, 0);
}

#ifdef _M_X64
u32 wxe_menu_count(void) {
    u32 count = 0;
    for (unsigned i = 0; i < 256; ++i)
        count += __atomic_load_n(&menus[i].handle, __ATOMIC_RELAXED) != 0;
    return count;
}
#endif
