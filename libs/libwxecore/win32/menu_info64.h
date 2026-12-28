// SPDX-License-Identifier: MIT
// MENUITEMINFO updates, default items and menu templates.
enum { MF_BY_POSITION = 0x400, MFS_DEFAULT_ITEM = 0x1000, MIIM_STATE_ = 1, MIIM_ID_ = 2, MIIM_SUBMENU_ = 4, MIIM_CHECKS_ = 8,
       MIIM_TYPE_ = 0x10, MIIM_DATA_ = 0x20, MIIM_STRING_ = 0x40, MIIM_BITMAP_ = 0x80, MIIM_FTYPE_ = 0x100 };
static int put_info(uintptr_t h, u32 item, int by_position, const MenuItemInfo *info, int insert) {
    if (!info || (info->size != sizeof *info && info->size != offsetof(MenuItemInfo, bitmap)) ||
        ((info->mask & MIIM_TYPE_) && (info->mask & (MIIM_STRING_ | MIIM_BITMAP_ | MIIM_FTYPE_)))) {
        SetLastError(87);
        return 0;
    }
    u32 mask = info->mask, type = info->type & ~4u;
    int kinds = mask & (MIIM_TYPE_ | MIIM_FTYPE_);
    // A bitmap, separator or owner-drawn item uses the text field for data.
    const u16 *text = ((mask & MIIM_STRING_) || ((mask & MIIM_TYPE_) && !(info->type & 0x904))) ? info->text : NULL;
    u32 len = 0;
    while (text && len < 32768 && text[len]) ++len;
    if (len == 32768) { SetLastError(87); return 0; }
    // Take the old label under the lock and retry when it grew meanwhile.
    u32 room = len;
    Entry *e;
    Menu *m;
    Entry **p;
    for (;;) {
        e = malloc(sizeof *e + ((size_t)room + 1) * sizeof(u16));
        if (!e) { SetLastError(8); return 0; }
        if (!(m = lock_menu(h))) { free(e); return 0; }
        p = find_item(&m, item, by_position);
        if (!*p && !insert) {
            leave_tree();
            free(e);
            SetLastError(1456);
            return 0;
        }
        u32 old = insert || text ? 0 : copy_label(*p, NULL, 0);
        if (old <= room) break;
        leave_tree();
        free(e);
        room = old;
    }
    h = m->handle;
    u16 *copy = (u16 *)(e + 1);
    const Entry *source = insert ? NULL : *p;
    const u16 *label = text ? text : source ? source->text : L"";
    for (len = 0; label[len]; ++len) copy[len] = label[len];
    copy[len] = 0;
    *e = source ? *source : (Entry){0};
    e->text = copy;
    e->allocated = 1;
    if (kinds) e->type = type;
    if (mask & MIIM_STATE_) e->state = info->state;
    if (mask & MIIM_ID_) e->id = info->id;
    if (mask & MIIM_CHECKS_) { e->checked = info->checked; e->unchecked = info->unchecked; }
    if (mask & MIIM_DATA_) e->data = info->data;
    if ((mask & MIIM_BITMAP_) && info->size == sizeof *info) e->bitmap = info->bitmap;
    Entry *release = NULL;
    if (mask & MIIM_SUBMENU_) {
        uintptr_t id = info->submenu, old = e->submenu;
        if (id && id != old) {
            Menu *child = &menus[id & 255];
            int valid = IsMenu(id) && !child->parent;
            for (u32 a = (u32)h; valid && a; a = menus[a & 255].parent) if (a == id) valid = 0;
            if (!valid) {
                leave_tree();
                free(e);
                SetLastError(1401);
                return 0;
            }
            child->parent = (u32)h;
        }
        if (old && old != id) {
            Menu *child = &menus[old & 255];
            child->parent = 0;
            destroy_tree(child, &release);
        }
        e->submenu = (u32)id;
    }
    e->next = *p;
    if (!insert) {
        e->next = (*p)->next;
        queue_release(*p, &release);
    }
    *p = e;
    leave_tree();
    free_entries(release);
    return 1;
}
int WIN(InsertMenuItemW, 16) InsertMenuItemW(uintptr_t h, u32 item, int by_position, const MenuItemInfo *info) {
    return put_info(h, item, by_position, info, 1);
}
int WIN(SetMenuItemInfoW, 16) SetMenuItemInfoW(uintptr_t h, u32 item, int by_position, const MenuItemInfo *info) {
    return put_info(h, item, by_position, info, 0);
}
static int put_info_ansi(uintptr_t h, u32 item, int by_position, const MenuItemInfo *info, int insert) {
    if (!info || info->size < offsetof(MenuItemInfo, bitmap) || info->size > sizeof *info) { SetLastError(87); return 0; }
    MenuItemInfo copy = {0};
    __builtin_memcpy(&copy, info, info->size);
    u16 *wide = NULL;
    if (copy.text && ((copy.mask & MIIM_STRING_) || ((copy.mask & MIIM_TYPE_) && !(copy.type & 0x904)))) {
        int n = MultiByteToWideChar(0, 0, (const char *)copy.text, -1, NULL, 0);
        if (n < 1 || !(wide = malloc((size_t)n * 2))) { SetLastError(8); return 0; }
        MultiByteToWideChar(0, 0, (const char *)copy.text, -1, wide, n);
        copy.text = wide;
    }
    int ok = put_info(h, item, by_position, &copy, insert);
    free(wide);
    return ok;
}
int WIN(InsertMenuItemA, 16) InsertMenuItemA(uintptr_t h, u32 item, int by_position, const MenuItemInfo *info) {
    return put_info_ansi(h, item, by_position, info, 1);
}
int WIN(SetMenuItemInfoA, 16) SetMenuItemInfoA(uintptr_t h, u32 item, int by_position, const MenuItemInfo *info) {
    return put_info_ansi(h, item, by_position, info, 0);
}
#ifdef _M_IX86
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
#else
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
#endif
int WIN(GetMenuStringA, 20) GetMenuStringA(uintptr_t h, u32 item, char *out, int cap, u32 flags) {
    int n = GetMenuStringW(h, item, NULL, 0, flags);
    u16 *wide = malloc(((size_t)n + 1) * 2);
    if (!wide) return 0;
    n = GetMenuStringW(h, item, wide, n + 1, flags);
    int bytes = n ? WideCharToMultiByte(0, 0, wide, n, NULL, 0, NULL, NULL) : 0;
    if (out && cap > 0) {
        char *all = malloc((size_t)bytes + 1);
        if (!all) { free(wide); return 0; }
        if (bytes) WideCharToMultiByte(0, 0, wide, n, all, bytes, NULL, NULL);
        if (bytes >= cap) bytes = cap - 1;
        __builtin_memcpy(out, all, (size_t)bytes);
        out[bytes] = 0;
        free(all);
    }
    free(wide);
    return bytes;
}
int WIN(GetMenuItemInfoA, 16) GetMenuItemInfoA(uintptr_t h, u32 item, int by_position, MenuItemInfo *info) {
    if (!info || info->size < offsetof(MenuItemInfo, bitmap) || info->size > sizeof *info) { SetLastError(87); return 0; }
    char *out = (char *)info->text;
    u32 cap = info->length;
    int wanted = info->mask & (MIIM_STRING_ | MIIM_TYPE_);
    info->text = NULL;
    int ok = GetMenuItemInfoW(h, item, by_position, info);
    info->text = (u16 *)out;
    if (ok && wanted) info->length = (u32)GetMenuStringA(h, item, out, (int)cap, by_position ? MF_BY_POSITION : 0);
    return ok;
}
int WIN(SetMenuDefaultItem, 12) SetMenuDefaultItem(uintptr_t h, u32 item, u32 by_position) {
    Menu *m = lock_menu(h);
    if (!m) return 0;
    Entry *chosen = item == ~0u ? NULL : *own_item(m, item, (int)by_position);
    int ok = chosen || item == ~0u;
    if (ok) for (Entry *e = m->items; e; e = e->next)
        e->state = (e->state & ~(u32)MFS_DEFAULT_ITEM) | (e == chosen ? MFS_DEFAULT_ITEM : 0);
    leave_tree();
    if (!ok) SetLastError(1456);
    return ok;
}
u32 WIN(GetMenuDefaultItem, 12) GetMenuDefaultItem(uintptr_t h, u32 by_position, u32 flags) {
    Menu *m = lock_menu(h);
    if (!m) return ~0u;
    u32 index = 0, result = ~0u;
    for (Entry *e = m->items; e; e = e->next, ++index)
        if ((e->state & MFS_DEFAULT_ITEM) && ((flags & 1) || !(e->state & 3))) { // GMDI_USEDISABLED
            result = by_position ? index : e->id;
            break;
        }
    leave_tree();
    return result;
}

// ---- RT_MENU templates, both the classic and the extended form
#ifdef _M_IX86
void *__stdcall FindResourceW(uintptr_t, const u16 *, const u16 *);
void *__stdcall LoadResource(uintptr_t, void *);
u32 __stdcall SizeofResource(uintptr_t, void *);
#else
void *FindResourceW(uintptr_t, const u16 *, const u16 *);
void *LoadResource(uintptr_t, void *);
u32 SizeofResource(uintptr_t, void *);
#endif
typedef struct { const u16 *at, *end, *base; } Template;
static const u16 *template_text(Template *t) {
    const u16 *s = t->at;
    while (t->at < t->end && *t->at) ++t->at;
    if (t->at >= t->end) return NULL;
    ++t->at;
    return s;
}
static uintptr_t menu_items(Template *t, int extended, int depth) {
    uintptr_t h = depth < 16 ? CreateMenu() : 0;
    for (int last = 0; h && !last;) {
        MenuItemInfo info = {.size = sizeof info, .mask = MIIM_FTYPE_ | MIIM_STATE_ | MIIM_ID_ | MIIM_STRING_};
        int popup;
        if (extended) {
            if ((t->at - t->base) & 1) ++t->at;
            if (t->end - t->at < 7) goto bad;
            info.type = t->at[0] | (u32)t->at[1] << 16;
            info.state = t->at[2] | (u32)t->at[3] << 16;
            info.id = t->at[4] | (u32)t->at[5] << 16;
            last = t->at[6] & 0x80;
            popup = t->at[6] & 1;
            t->at += 7;
        } else {
            if (t->end - t->at < 2) goto bad;
            u32 flags = *t->at++;
            last = flags & 0x80;
            popup = flags & 0x10;
            if (!popup) info.id = *t->at++;
            info.type = flags & 0x4960;
            info.state = flags & 11;
        }
        const u16 *text = template_text(t);
        if (!text) goto bad;
        info.text = (u16 *)text;
        if (!*text && !popup && !info.id) info.type |= 0x800;
        if (popup) {
            if (extended) {
                if ((t->at - t->base) & 1) ++t->at;
                t->at += 2; // help identifier
            }
            info.submenu = menu_items(t, extended, depth + 1);
            info.mask |= MIIM_SUBMENU_;
            if (!info.submenu) goto bad;
        }
        if (!InsertMenuItemW(h, ~0u, 1, &info)) goto bad;
        continue;
    bad:
        DestroyMenu(h);
        h = 0;
    }
    return h;
}
static uintptr_t load_template(const u16 *data, u32 bytes) {
    if (!data || bytes < 8) { SetLastError(87); return 0; }
    Template t = {data, data + bytes / 2, data};
    u32 version = data[0], offset = data[1];
    if (version > 1 || offset > bytes - 4) { SetLastError(87); return 0; }
    t.at += 2 + offset / 2;
    return menu_items(&t, (int)version, 0);
}
uintptr_t WIN(LoadMenuW, 8) LoadMenuW(uintptr_t module, const u16 *name) {
    void *entry = FindResourceW(module, name, (const u16 *)4);
    void *data = entry ? LoadResource(module, entry) : NULL;
    return data ? load_template(data, SizeofResource(module, entry)) : 0;
}
uintptr_t WIN(LoadMenuA, 8) LoadMenuA(uintptr_t module, const char *name) {
    u16 wide[256];
    if ((uintptr_t)name <= UINT16_MAX) return LoadMenuW(module, (const u16 *)name);
    return MultiByteToWideChar(0, 0, name, -1, wide, 256) ? LoadMenuW(module, wide) : 0;
}
