// SPDX-License-Identifier: MIT
// Process-local USER32 menus. Each handle names one live generation.
#include "dispatcher.h"

DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT void *malloc(size_t);
DISPATCH_IMPORT void free(void *);
DISPATCH_IMPORT int __stdcall InvalidateRect(uintptr_t, const int *, int);

typedef struct Entry {
    struct Entry *next;
    uintptr_t checked, unchecked;
    const u16 *text;
    u32 id, type, state, submenu;
    int allocated;
    uintptr_t data, bitmap;
} Entry;

static const u32 commands[] = {0xf120, 0xf010, 0xf000, 0xf020, 0xf030, 0, 0xf060};
static const u16 *labels[] = {L"&Restore", L"&Move", L"&Size", L"Mi&nimize", L"Ma&ximize", L"", L"&Close"};
#define COMMANDS (sizeof commands / sizeof commands[0])

typedef struct {
    u32 handle, parent;
    Entry *items;
    Entry defaults[COMMANDS];
} Menu;
static Menu menus[256];
static u32 sequence;

// A menu has at most one owner. Serialize tree mutations as well as item
// access, with no callbacks or heap operations while holding this lock.
static u32 tree_lock;
static void enter_tree(void) {
    while (__atomic_exchange_n(&tree_lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void leave_tree(void) { __atomic_store_n(&tree_lock, 0, __ATOMIC_RELEASE); }

uintptr_t WIN(CreateMenu, 0) CreateMenu(void) {
    enter_tree();
    u32 generation = ++sequence;
    for (u32 i = 0; i < 256; i++) {
        if (__atomic_load_n(&menus[i].handle, __ATOMIC_RELAXED)) continue;
        u32 handle = 0x6d000000u | ((generation & 0xffffu) << 8) | i;
        __atomic_store_n(&menus[i].handle, handle, __ATOMIC_RELEASE);
        leave_tree();
        return handle;
    }
    leave_tree();
    SetLastError(1158);
    return 0;
}
uintptr_t WIN(CreatePopupMenu, 0) CreatePopupMenu(void) { return CreateMenu(); }

int WIN(IsMenu, 4) IsMenu(uintptr_t menu) {
    return menu && __atomic_load_n(&menus[menu & 255].handle, __ATOMIC_ACQUIRE) == menu;
}

static Menu *lock_menu(uintptr_t h) {
    enter_tree();
    if (IsMenu(h)) return &menus[h & 255];
    leave_tree();
    SetLastError(1401);
    return NULL;
}
static void queue_release(Entry *e, Entry **release) {
    if (e->allocated) {
        e->next = *release;
        *release = e;
    }
}
static void free_entries(Entry *release) {
    while (release) {
        Entry *next = release->next;
        free(release);
        release = next;
    }
}
// The root has already been detached. Walk back along ownership links
// to destroy arbitrarily nested submenus without growing the PE stack.
static void destroy_tree(Menu *m, Entry **release) {
    for (;;) {
        Entry *e = m->items;
        if (e) {
            m->items = e->next;
            queue_release(e, release);
            if (e->submenu) m = &menus[e->submenu & 255];
        } else {
            u32 parent = m->parent;
            m->parent = 0;
            __atomic_store_n(&m->handle, 0, __ATOMIC_RELEASE);
            if (!parent) return;
            m = &menus[parent & 255];
        }
    }
}
int WIN(DestroyMenu, 4) DestroyMenu(uintptr_t h) {
    Menu *m = lock_menu(h);
    if (!m) return 0;
    Entry *release = NULL;
    if (m->parent) {
        Entry **p = &menus[m->parent & 255].items;
        while (*p && (*p)->submenu != h) p = &(*p)->next;
        if (*p) {
            Entry *e = *p;
            *p = e->next;
            queue_release(e, &release);
        }
        m->parent = 0;
    }
    destroy_tree(m, &release);
    leave_tree();
    free_entries(release);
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
    leave_tree();
}

static Entry **find_item(Menu *m, u32 id, int by_position) {
    Entry **p = &m->items;
    while (*p && !(by_position ? id-- == 0 : (*p)->id == id)) p = &(*p)->next;
    return p;
}
static int put_item(uintptr_t h, u32 before, u32 flags, uintptr_t id, const u16 *text, int replace) {
    if (flags & (4 | 0x100)) { // bitmap or owner-drawn
        SetLastError(50);
        return 0;
    }
    if (flags & 0x10 && flags & 0x800) { SetLastError(87); return 0; }
    if (!text && (flags & 0x10)) text = L"";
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
    if (!*p && (replace || !(flags & 0x400))) {
        leave_tree();
        free(e);
        SetLastError(1456);
        return 0;
    }
    if (flags & 0x10) {
        Menu *child = &menus[id & 255];
        int same = replace && (*p)->submenu == id && child->parent == h;
        int valid = IsMenu(id) && (!child->parent || same);
        for (u32 ancestor = (u32)h; valid && ancestor; ancestor = menus[ancestor & 255].parent)
            if (ancestor == id) valid = 0;
        if (!valid) {
            leave_tree();
            free(e);
            SetLastError(1401);
            return 0;
        }
        child->parent = (u32)h;
        e->submenu = (u32)id;
    }
    Entry *release = NULL;
    if (replace) {
        Entry *old = *p;
        if (old->submenu && old->submenu != e->submenu) {
            Menu *child = &menus[old->submenu & 255];
            child->parent = 0;
            destroy_tree(child, &release);
        }
        e->next = old->next;
        queue_release(old, &release);
    } else e->next = *p;
    *p = e;
    leave_tree();
    free_entries(release);
    return 1;
}
int WIN(InsertMenuW, 20) InsertMenuW(uintptr_t h, u32 before, u32 flags, uintptr_t id, const u16 *text) {
    return put_item(h, before, flags, id, text, 0);
}
int WIN(ModifyMenuW, 20) ModifyMenuW(uintptr_t h, u32 item, u32 flags, uintptr_t id, const u16 *text) {
    return put_item(h, item, flags, id, text, 1);
}

int WIN(AppendMenuW, 16) AppendMenuW(uintptr_t h, u32 flags, uintptr_t id, const u16 *text) {
    return InsertMenuW(h, ~0u, flags | 0x400, id, text);
}
// A bitmap or owner-drawn item can supply an opaque value instead of text.
static int put_ansi(uintptr_t h, u32 before, u32 flags, uintptr_t id, const char *text, int replace) {
    if (!text || flags & (4 | 0x100 | 0x800))
        return put_item(h, before, flags, id, 0, replace);
    int len = 0;
    while (len < 32768 && text[len]) ++len;
    if (len == 32768) { SetLastError(87); return 0; }
    u16 *wide = malloc((len + 1) * sizeof(u16));
    if (!wide) { SetLastError(8); return 0; }
    int count = MultiByteToWideChar(0, 0, text, len + 1, wide, len + 1);
    int ok = count > 0 && put_item(h, before, flags, id, wide, replace);
    free(wide);
    return ok;
}
int WIN(InsertMenuA, 20) InsertMenuA(uintptr_t h, u32 before, u32 flags, uintptr_t id, const char *text) {
    return put_ansi(h, before, flags, id, text, 0);
}
int WIN(ModifyMenuA, 20) ModifyMenuA(uintptr_t h, u32 item, u32 flags, uintptr_t id, const char *text) {
    return put_ansi(h, item, flags, id, text, 1);
}
int WIN(AppendMenuA, 16) AppendMenuA(uintptr_t h, u32 flags, uintptr_t id, const char *text) {
    return InsertMenuA(h, ~0u, flags | 0x400, id, text);
}
uintptr_t WIN(GetSubMenu, 8) GetSubMenu(uintptr_t h, int index) {
    Menu *m = lock_menu(h);
    if (!m) return 0;
    Entry *e = *find_item(m, index, 1);
    uintptr_t sub = e ? e->submenu : 0;
    leave_tree();
    return sub;
}
u32 WIN(GetMenuItemID, 8) GetMenuItemID(uintptr_t h, int index) {
    Menu *m = lock_menu(h);
    if (!m) return ~0u;
    Entry *e = *find_item(m, index, 1);
    u32 id = e && !e->submenu ? e->id : ~0u;
    leave_tree();
    return id;
}
static u32 copy_label(const Entry *e, u16 *out, u32 cap) {
    u32 n = 0;
    if (out && cap) {
        while (n + 1 < cap && e->text[n]) {
            out[n] = e->text[n];
            ++n;
        }
        out[n] = 0;
    } else while (e->text[n]) ++n;
    return n;
}
int WIN(GetMenuStringW, 20) GetMenuStringW(uintptr_t h, u32 item, u16 *out, int cap, u32 flags) {
    Menu *m = lock_menu(h);
    if (!m) return 0;
    Entry *e = *find_item(m, item, flags & 0x400);
    if (!e) { leave_tree(); SetLastError(1456); return 0; }
    int length = copy_label(e, out, cap > 0 ? (u32)cap : 0);
    leave_tree();
    return length;
}
u32 WIN(GetMenuState, 12) GetMenuState(uintptr_t h, u32 item, u32 flags) {
    Menu *m = lock_menu(h);
    if (!m) return ~0u;
    Entry *e = *find_item(m, item, flags & 0x400);
    if (!e) { leave_tree(); SetLastError(1456); return ~0u; }
    u32 state = e->type | e->state;
    if (e->submenu) {
        u32 count = 0;
        for (Entry *i = menus[e->submenu & 255].items; i; i = i->next) ++count;
        state = (state & 255) | 0x10 | ((count & 255) << 8);
    }
    leave_tree();
    return state;
}
static int update_state(uintptr_t h, u32 command, u32 flags, u32 mask) {
    Menu *m = lock_menu(h);
    if (!m) return -1;
    Entry *e = *find_item(m, command, flags & 0x400);
    int old = -1;
    if (e) {
        old = e->state & mask;
        e->state = (e->state & ~mask) | (flags & mask);
    }
    leave_tree();
    if (old < 0) SetLastError(1456);
    return old;
}
int WIN(EnableMenuItem, 12) EnableMenuItem(uintptr_t h, u32 command, u32 flags) {
    return update_state(h, command, flags, 3);
}
u32 WIN(CheckMenuItem, 12) CheckMenuItem(uintptr_t h, u32 command, u32 flags) {
    return update_state(h, command, flags, 8);
}
static int remove_item(uintptr_t h, u32 command, u32 flags, int destroy) {
    Menu *m = lock_menu(h);
    if (!m) return 0;
    Entry **p = find_item(m, command, flags & 0x400);
    Entry *e = *p;
    if (!e) { leave_tree(); SetLastError(1456); return 0; }
    *p = e->next;
    Entry *release = NULL;
    if (e->submenu) {
        Menu *child = &menus[e->submenu & 255];
        child->parent = 0;
        if (destroy) destroy_tree(child, &release);
    }
    queue_release(e, &release);
    leave_tree();
    free_entries(release);
    return 1;
}
int WIN(DeleteMenu, 12) DeleteMenu(uintptr_t h, u32 command, u32 flags) {
    return remove_item(h, command, flags, 1);
}
int WIN(RemoveMenu, 12) RemoveMenu(uintptr_t h, u32 command, u32 flags) {
    return remove_item(h, command, flags, 0);
}
int WIN(GetMenuItemCount, 4) GetMenuItemCount(uintptr_t h) {
    Menu *m = lock_menu(h);
    if (!m) return -1;
    int count = 0;
    for (Entry *e = m->items; e; e = e->next) ++count;
    leave_tree();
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
    if (!e) { leave_tree(); SetLastError(1456); return 0; }
    u32 mask = info->mask;
    if (mask & 1) info->state = e->state;
    if (mask & 2) info->id = e->id;
    if (mask & 4) info->submenu = e->submenu;
    if (mask & 8) { info->checked = e->checked; info->unchecked = e->unchecked; }
    if (mask & 0x110) info->type = e->type;
    if (mask & 0x20) info->data = e->data;
    if (mask & 0x50) info->length = copy_label(e, info->text, info->length);
    if ((mask & 0x80) && info->size == sizeof *info) info->bitmap = e->bitmap;
    leave_tree();
    return 1;
}
int WIN(SetMenuItemBitmaps, 20) SetMenuItemBitmaps(uintptr_t h, u32 item, u32 flags,
                                                   uintptr_t unchecked, uintptr_t checked) {
    Menu *m = lock_menu(h);
    if (!m) return 0;
    Entry *e = *find_item(m, item, flags & 0x400);
    if (e) { e->unchecked = unchecked; e->checked = checked; }
    leave_tree();
    if (!e) SetLastError(1456);
    return e != NULL;
}
int WIN(DrawMenuBar, 4) DrawMenuBar(uintptr_t h) {
    if (!h) { SetLastError(1400); return 0; }
    return InvalidateRect(h, NULL, 0);
}

#ifdef _M_X64
#include "menu_info64.h"
u32 wxe_menu_count(void) {
    u32 count = 0;
    for (unsigned i = 0; i < 256; ++i)
        count += __atomic_load_n(&menus[i].handle, __ATOMIC_RELAXED) != 0;
    return count;
}
#endif
