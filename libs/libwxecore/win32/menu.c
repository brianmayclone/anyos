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
    int allocated, shared; // shared: another menu owns the submenu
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

// A menu has at most one owner, its parent. Further menus can show it as well.
// Serialize tree mutations as well as item access, with no callbacks or heap operations while holding this lock.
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
static u32 shared_links;
// The next entry in any menu that shows this submenu without owning it.
static Entry *sharing_entry(u32 submenu, u32 *owner) {
    for (u32 i = 0; shared_links && i < 256; ++i)
        for (Entry *e = menus[i].handle ? menus[i].items : NULL; e; e = e->next)
            if (e->shared && e->submenu == submenu) {
                *owner = menus[i].handle;
                return e;
            }
    return NULL;
}
static void unshare(Entry *e) {
    e->shared = 0;
    --shared_links;
}
// The root has already been detached. Walk back along ownership links
// to destroy arbitrarily nested submenus without growing the PE stack.
static void destroy_tree(Menu *m, Entry **release) {
    for (;;) {
        Entry *e = m->items;
        if (e) {
            m->items = e->next;
            queue_release(e, release);
            if (e->shared) unshare(e);
            else if (e->submenu) m = &menus[e->submenu & 255];
        } else {
            u32 parent = m->parent, owner;
            for (Entry *other; (other = sharing_entry(m->handle, &owner)); other->submenu = 0) unshare(other);
            m->parent = 0;
            __atomic_store_n(&m->handle, 0, __ATOMIC_RELEASE);
            if (!parent) return;
            m = &menus[parent & 255];
        }
    }
}
// SEEN holds one mark for each menu. Several paths can lead to the same one.
static int reaches(const Menu *from, const Menu *to, unsigned char *seen) {
    if (from == to) return 1;
    if (seen[from - menus]) return 0;
    seen[from - menus] = 1;
    for (const Entry *e = from->items; e; e = e->next)
        if (e->submenu && reaches(&menus[e->submenu & 255], to, seen)) return 1;
    return 0;
}
// Returns 0 if ID is no menu or would contain itself.
static int attach(const Menu *m, Entry *e, uintptr_t id) {
    Menu *child = &menus[id & 255];
    unsigned char seen[256] = {0};
    if (!IsMenu(id) || reaches(child, m, seen)) return 0;
    e->submenu = (u32)id;
    e->shared = child->parent != 0;
    if (e->shared) ++shared_links;
    else child->parent = m->handle;
    return 1;
}
// The entry has left its menu. A submenu that stays goes to the next menu
// that shows it.
static void detach(Entry *e, int destroy, Entry **release) {
    Menu *child = &menus[e->submenu & 255];
    if (e->shared) unshare(e);
    else if (e->submenu) {
        child->parent = 0;
        if (destroy) destroy_tree(child, release);
        else {
            Entry *next = sharing_entry(e->submenu, &child->parent);
            if (next) unshare(next);
        }
    }
    e->submenu = 0;
}
static int destroy_menu(uintptr_t h, int only_root) {
    Menu *m = lock_menu(h);
    if (!m) return 0;
    if (only_root && m->parent) {
        leave_tree();
        return 0;
    }
    Entry *release = NULL;
    if (m->parent) {
        Entry **p = &menus[m->parent & 255].items;
        while (*p && ((*p)->submenu != h || (*p)->shared)) p = &(*p)->next;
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

int WIN(DestroyMenu, 4) DestroyMenu(uintptr_t h) { return destroy_menu(h, 0); }
#ifndef _M_IX86
void wxe_discard_root_menu(uintptr_t h) { destroy_menu(h, 1); }
#endif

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

static Entry **own_item(Menu *m, u32 id, int by_position) {
    Entry **p = &m->items;
    while (*p && !(by_position ? id-- == 0 : (*p)->id == id)) p = &(*p)->next;
    return p;
}
// The number of a command is also looked for in the submenus. *owner becomes
// the menu that holds the item. A title with a submenu only counts if no
// command has the number.
static Entry **find_command(Menu **owner, u32 id) {
    Menu *m = *owner;
    Entry **title = NULL, **p = &m->items;
    for (; *p; p = &(*p)->next) {
        if ((*p)->submenu) {
            Menu *child = &menus[(*p)->submenu & 255];
            Entry **found = find_command(&child, id);
            if (*found) {
                *owner = child;
                return found;
            }
            if ((*p)->id == id && !title) title = p;
        } else if ((*p)->id == id) return p;
    }
    return title ? title : p;
}
static Entry **find_item(Menu **owner, u32 id, int by_position) {
    return by_position ? own_item(*owner, id, 1) : find_command(owner, id);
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
    Entry **p = find_item(&m, before, flags & 0x400);
    if (!*p && (replace || !(flags & 0x400))) {
        leave_tree();
        free(e);
        SetLastError(1456);
        return 0;
    }
    int same = replace && !(flags & 0x10); // keeps its submenu
    if (flags & 0x10) {
        same = replace && id && (*p)->submenu == id;
        if (!same && !attach(m, e, id)) {
            leave_tree();
            free(e);
            SetLastError(1401);
            return 0;
        }
    }
    Entry *release = NULL;
    if (replace) {
        Entry *old = *p;
        // Without MF_POPUP the item keeps its submenu. Programs translate the
        // titles in their menu bar this way.
        if (same) {
            e->submenu = old->submenu;
            e->shared = old->shared;
        }
        e->checked = old->checked;
        e->unchecked = old->unchecked;
        e->data = old->data;
        e->next = old->next;
        *p = e;
        if (!same) detach(old, 1, &release);
        queue_release(old, &release);
    } else {
        e->next = *p;
        *p = e;
    }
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
    Entry *e = *own_item(m, index, 1);
    uintptr_t sub = e ? e->submenu : 0;
    leave_tree();
    return sub;
}
u32 WIN(GetMenuItemID, 8) GetMenuItemID(uintptr_t h, int index) {
    Menu *m = lock_menu(h);
    if (!m) return ~0u;
    Entry *e = *own_item(m, index, 1);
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
    Entry *e = *find_item(&m, item, flags & 0x400);
    if (!e) { leave_tree(); SetLastError(1456); return 0; }
    int length = copy_label(e, out, cap > 0 ? (u32)cap : 0);
    leave_tree();
    return length;
}
u32 WIN(GetMenuState, 12) GetMenuState(uintptr_t h, u32 item, u32 flags) {
    Menu *m = lock_menu(h);
    if (!m) return ~0u;
    Entry *e = *find_item(&m, item, flags & 0x400);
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
    Entry *e = *find_item(&m, command, flags & 0x400);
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
    Entry **p = find_item(&m, command, flags & 0x400);
    Entry *e = *p;
    if (!e) { leave_tree(); SetLastError(1456); return 0; }
    *p = e->next;
    Entry *release = NULL;
    detach(e, destroy, &release);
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

int __stdcall IsWindow(uintptr_t);
uintptr_t __stdcall GetMenu(uintptr_t);
int __stdcall ClientToScreen(uintptr_t, int *);
int __stdcall GetSystemMetrics(int);
DISPATCH_IMPORT uintptr_t __stdcall GetDC(uintptr_t);
DISPATCH_IMPORT int __stdcall ReleaseDC(uintptr_t, uintptr_t);
int __stdcall GetTextExtentPoint32W(uintptr_t, const u16 *, int, int *);

// WXE presents menu titles in the desktop bar. Windows clients use the
// logical bar above the client area to size their own windows.
int WIN(GetMenuItemRect, 16) GetMenuItemRect(uintptr_t window, uintptr_t menu, u32 index, int *rect) {
    if (!rect) { SetLastError(87); return 0; }
    if (!IsWindow(window)) { SetLastError(1400); return 0; }
    if (!menu || GetMenu(window) != menu) { SetLastError(1401); return 0; }
    int origin[2] = {0, 0};
    if (!ClientToScreen(window, origin)) return 0;
    // Snapshot the visible labels before calling GDI outside the tree lock.
    u16 titles[1024];
    u32 used = 0;
    Menu *m = lock_menu(menu);
    if (!m) return 0;
    Entry *item = m->items;
    for (u32 i = 0; i <= index; ++i, item = item->next) {
        if (!item) { leave_tree(); SetLastError(1456); return 0; }
        if ((item->type & 0x800) || !item->text || !*item->text) {
            if (i == index) { leave_tree(); SetLastError(1456); return 0; }
            continue;
        }
        const u16 *s = item->text;
        while (*s && *s != '\t') {
            if (*s == '&' && *++s != '&') continue;
            if (used == 1024) { leave_tree(); SetLastError(122); return 0; }
            titles[used++] = *s++;
        }
        if (used == 1024) { leave_tree(); SetLastError(122); return 0; }
        titles[used++] = 0;
    }
    leave_tree();

    int height = GetSystemMetrics(15); // SM_CYMENU
    uintptr_t dc = GetDC(0);
    if (!dc) return 0;
    int64_t left = origin[0], right = left;
    for (u32 start = 0, end = 0; end < used; ++end) {
        if (titles[end]) continue;
        int extent[2] = {0, 0};
        if (end > start && !GetTextExtentPoint32W(dc, titles + start, end - start, extent)) {
            ReleaseDC(0, dc);
            return 0;
        }
        left = right;
        right += (int64_t)extent[0] + height / 2;
        start = end + 1;
    }
    ReleaseDC(0, dc);
    if (height <= 0 || origin[1] < INT32_MIN + height || right > INT32_MAX) return 0;
    rect[0] = (int)left;
    rect[1] = origin[1] - height;
    rect[2] = (int)right;
    rect[3] = origin[1];
    return 1;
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
    Entry *e = *find_item(&m, item, by_position);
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
    Entry *e = *find_item(&m, item, flags & 0x400);
    if (e) { e->unchecked = unchecked; e->checked = checked; }
    leave_tree();
    if (!e) SetLastError(1456);
    return e != NULL;
}
int WIN(DrawMenuBar, 4) DrawMenuBar(uintptr_t h) {
    if (!h) { SetLastError(1400); return 0; }
    return InvalidateRect(h, NULL, 0);
}

// What the menu bar of the desktop shows, in its own format: "MENU", number of
// menus, then per menu its name, number of items and each item with number,
// flags and text. Bits 8 to 11 of the flags hold the depth of a submenu.
typedef struct { uint8_t *p; u32 at, room; } Out;
static void put32(Out *o, u32 at, u32 v) {
    for (u32 i = 0; i < 4 && at + 4 <= o->room; ++i) o->p[at + i] = (uint8_t)(v >> i * 8);
}
static void number(Out *o, u32 v) { put32(o, o->at, v); o->at += 4; }
static void label(Out *o, const u16 *s) {
    u32 start = o->at, n = 0;
    uint8_t *to = o->p + start + 4;
    while (*s && n < 240) {
        if (*s == '&' && *++s != '&') continue; // access key
        u32 c = *s++;
        if (c >= 0xd800 && c < 0xdc00 && (*s & 0xfc00) == 0xdc00) c = 0x10000 + ((c - 0xd800) << 10) + (*s++ - 0xdc00u);
        else if (c >= 0xd800 && c < 0xe000) c = 0xfffd;
        if (c < 0x80) to[n++] = (uint8_t)c;
        else {
            u32 more = c < 0x800 ? 1 : c < 0x10000 ? 2 : 3;
            static const uint8_t lead[] = {0, 0xc0, 0xe0, 0xf0};
            to[n++] = (uint8_t)(lead[more] | c >> 6 * more);
            while (more--) to[n++] = (uint8_t)(0x80 | (c >> 6 * more & 63));
        }
    }
    number(o, n);
    o->at += n;
    while (o->at & 3) o->p[o->at++] = 0;
}
// The number of an item keeps clear of the numbers that the desktop uses.
static u32 items(Out *o, const Entry *e, u32 depth, u32 n) {
    int line = 0; // only between items
    u32 first = n;
    for (; e && n < 500 && o->at + 600 < o->room; e = e->next) {
        if (e->type & 0x800) {
            line = n > first;
            continue;
        }
        if (!e->text || !*e->text) continue;
        if (line) {
            number(o, 0);
            number(o, 2 | depth << 8);
            number(o, 0);
            ++n;
            line = 0;
        }
        int sub = e->submenu && depth < 15;
        number(o, 0x10000 | (e->id & 0xffff));
        number(o, (e->state & 3 ? 1 : 0) | (e->state & 8 ? 4 : 0) | (sub ? 8 : 0) | depth << 8);
        label(o, e->text);
        ++n;
        if (sub) n = items(o, menus[e->submenu & 255].items, depth + 1, n);
    }
    return n;
}
// An ampersand introduces an access key. A pair prints one ampersand.
static u32 menu_fold(u32 c) {
    return (c >= 'A' && c <= 'Z') || (c >= 0xc0 && c <= 0xde && c != 0xd7) ? c + 32 : c;
}
static int menu_matches(const u16 *s, u32 key) {
    for (; *s && *s != 9; ++s) {
        if (*s != '&') continue;
        if (!s[1]) break;
        if (*++s != '&') return menu_fold(*s) == menu_fold(key);
    }
    return 0;
}
static u32 describe_bar(uintptr_t h, uint8_t *out, u32 room, u32 key, u32 *index) {
    Out o = {out, 0, room};
    u32 count = 0;
    Menu *m = lock_menu(h);
    if (!m) return 0;
    number(&o, 0x4d454e55);
    number(&o, 0);
    for (const Entry *e = m->items; e && count < 31 && o.at + 1200 < room; e = e->next) {
        if ((e->type & 0x800) || !e->text || !*e->text) continue;
        if (key && *index == UINT32_MAX && !(e->state & 3) && menu_matches(e->text, key))
            *index = count;
        label(&o, e->text);
        u32 at = o.at;
        number(&o, 0);
        Entry alone = *e; // a command in the bar itself
        alone.next = NULL;
        put32(&o, at, items(&o, e->submenu ? menus[e->submenu & 255].items : &alone, 0, 0));
        ++count;
    }
    leave_tree();
    put32(&o, 4, count);
    return count ? o.at : 0;
}
// Only an unhandled SC_KEYMENU requests activation. The index refers to
// the transmitted titles, before the desktop inserts its program menu.
#ifdef _M_X64
DISPATCH_IMPORT int WxeWindowMenu(uintptr_t, u32, const void *);
#else
// PE32 has no idle menu refresh. Replace the old bar on SetMenu, including
// the case where the application removes the menu after a keyboard request.
void wxe_set_menu32(uintptr_t hwnd, uintptr_t menu) {
    uint8_t *data = menu ? malloc(60000) : NULL;
    if (menu && !data) return;
    u32 bytes = menu ? describe_bar(menu, data, 60000, 0, NULL) : 0;
    wxe_call(0x189, hwnd, bytes, U(data), 0);
    free(data);
}
#endif
void wxe_menu_activate(uintptr_t hwnd, uintptr_t menu, u32 key) {
    uint8_t *data = malloc(60000);
    if (!data) return;
    u32 index = UINT32_MAX;
    u32 bytes = describe_bar(menu, data + 8, 59992, key, &index);
    if (bytes && (!key || index != UINT32_MAX)) {
        Out prefix = {data, 0, 8};
        number(&prefix, 0x59454b4d); // MKEY
        number(&prefix, index);
#ifdef _M_X64
        WxeWindowMenu(hwnd, bytes + 8, data);
#else
        wxe_call(0x189, hwnd, bytes + 8, U(data), 0);
#endif
    }
    free(data);
}
#ifdef _M_X64
u32 wxe_menu_describe(uintptr_t h, uint8_t *out, u32 room) {
    return describe_bar(h, out, room, 0, NULL);
}
// The popup at a position, 0 for a command, -1 after the last one.
uintptr_t wxe_menu_popup(uintptr_t h, u32 index) {
    Menu *m = lock_menu(h);
    if (!m) return UINTPTR_MAX;
    Entry *e = *own_item(m, index, 1);
    uintptr_t popup = e ? e->submenu : UINTPTR_MAX;
    leave_tree();
    return popup;
}
#endif
#include "menu_item64.h"
int wxe_menu_item(uintptr_t h, u32 index, MenuItem *out) {
    Menu *m = lock_menu(h);
    if (!m) return 0;
    const Entry *e = *own_item(m, index, 1);
    if (e) {
        *out = (MenuItem){e->id, e->type, e->state, e->submenu, e->data, {0}};
        for (u32 i = 0; i < 239 && e->text && e->text[i]; ++i) out->text[i] = e->text[i];
    }
    leave_tree();
    return e != NULL;
}
// One item of a range gets the round mark, the others lose theirs.
int WIN(CheckMenuRadioItem, 20) CheckMenuRadioItem(uintptr_t h, u32 first, u32 last, u32 check, u32 flags) {
    Menu *m = lock_menu(h);
    if (!m) return 0;
    int found = 0;
    u32 index = 0;
    if (!(flags & 0x400)) // the menu that holds the range
        for (u32 id = first; id <= last && !*find_command(&m, id) && id != ~0u; ++id) {}
    for (Entry *e = m->items; e; e = e->next, ++index) {
        u32 at = flags & 0x400 ? index : e->id;
        if (at < first || at > last || (e->type & 0x800)) continue;
        if (at == check) {
            e->type |= 0x200;
            e->state |= 8;
            found = 1;
        } else e->state &= ~8u;
    }
    leave_tree();
    return found;
}
u32 wxe_menu_count(void) {
    u32 count = 0;
    for (unsigned i = 0; i < 256; ++i)
        count += __atomic_load_n(&menus[i].handle, __ATOMIC_RELAXED) != 0;
    return count;
}
#include "menu_info64.h"

// The desktop draws menus in its own colors and scrolls long ones itself.
// Other settings would change what a program is told, so they are refused.
typedef struct { u32 size, mask, style, max_height; void *background; u32 help; uintptr_t data; } MenuInfo;
int WIN(SetMenuInfo, 8) SetMenuInfo(uintptr_t h, const MenuInfo *info) {
    enum { MAX_HEIGHT = 1, BACKGROUND = 2, HELP = 4, SUBMENUS = 0x80000000u };
    if (!IsMenu(h)) return SetLastError(1401), 0;
    if (!info || info->size != sizeof *info) return SetLastError(87), 0;
    if (info->mask & ~(MAX_HEIGHT | BACKGROUND | HELP | SUBMENUS)) return SetLastError(50), 0;
    return 1;
}
