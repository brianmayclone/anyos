// SPDX-License-Identifier: MIT
// List views can request text from a PE parent at display time. Keep
// LVITEM.lParam local. Only copied text crosses the native widget bridge.
typedef struct {
    u32 mask;
    int index, sub;
    u32 state, state_mask;
    u16 *text;
    int capacity, image;
    uintptr_t data;
    int indent, group;
    u32 columns;
    void *column_ids, *formats;
    int group_index;
} ListItem64;
_Static_assert(sizeof(ListItem64) == 88, "LVITEMW size");

typedef struct {
    uintptr_t data;
    int callback;
} ListRow64;

// The native list owns the indices. Mirror inserts and removals only
// after the host accepts them. The caller owns this window on this thread.
static uintptr_t list_message(Window64 *b, u32 m, uintptr_t w, uintptr_t l) {
    uintptr_t h = b->h;
    ListRow64 *rows = b->list_rows;
    ListItem64 *item = (ListItem64 *)l;
    if (m == 0xb) { // WM_SETREDRAW
        b->list_paused = !w;
        return 0;
    }
    if (m == 0x104b && item && item->mask == 4) { // LVM_GETITEMW, LVIF_PARAM
        if ((u32)item->index >= b->list_count) return 0;
        item->data = rows[item->index].data;
        return 1;
    }
    if (m == 0x104d) { // LVM_INSERTITEMW
        if (!item || item->sub || b->list_count == 65536) return UINTPTR_MAX;
        if (b->list_count == b->list_capacity) {
            u32 cap = b->list_capacity ? b->list_capacity * 2 : 32;
            ListRow64 *next = malloc(cap * sizeof *next);
            if (!next) return UINTPTR_MAX;
            if (rows) {
                __builtin_memcpy(next, rows, b->list_count * sizeof *next);
                free(rows);
            }
            b->list_capacity = cap;
            b->list_rows = rows = next;
        }
        int callback = (item->mask & 1) && (uintptr_t)item->text == UINTPTR_MAX;
        ListItem64 native = {.mask = item->mask & 1, .index = item->index};
        if (native.mask) native.text = callback ? (u16 *)L"" : item->text;
        uintptr_t index = WxeSendMessageW(h, m, w, (uintptr_t)&native);
        if (index > b->list_count) return UINTPTR_MAX;
        for (u32 j = b->list_count; j > index; --j) rows[j] = rows[j - 1];
        rows[index] = (ListRow64){(item->mask & 4) ? item->data : 0, callback};
        b->list_count++;
        b->list_version++;
        if (callback) list_dirty(b, 1);
        return index;
    }
    uintptr_t result = WxeSendMessageW(h, m, w, l);
    if (result && m == 0x1009) {
        list_dirty(b, 0);
        b->list_count = 0;
        b->list_version++;
    } else if (result && m == 0x1008 && w < b->list_count) {
        for (u32 i = w + 1; i < b->list_count; ++i) rows[i - 1] = rows[i];
        b->list_count--;
        b->list_version++;
    } else if (result && m == 0x1074 && w < b->list_count) {
        rows[w].callback = 0;
        b->list_version++;
    }
    return result;
}

// Never notify from inside an insert. Applications often suppress parent
// notifications until population is complete and redraw has resumed.
static void refresh_list_labels(void) {
    if (!__atomic_load_n(&pending_lists, __ATOMIC_RELAXED)) return;
    u32 tid = me();
    enter();
    for (unsigned i = 0; i < WINDOWS; ++i) {
        Window64 *b = bindings + i;
        if (b->tid != tid || !b->list_dirty || b->list_paused || b->list_busy) continue;
        uintptr_t h = b->h, parent = b->parent, id = b->id;
        u32 serial = b->serial, version = b->list_version;
        b->list_busy = 1;
        list_dirty(b, 0);
        leave();
        for (u32 j = 0; j < b->list_count; ++j) {
            ListRow64 *rows = b->list_rows;
            if (!rows[j].callback) continue;
            u16 text[1024] = {0};
            struct {
                uintptr_t hwnd, id;
                u32 code;
                ListItem64 item;
            } n = {h, id, -177u, {.mask = 1, .index = (int)j, .text = text,
                                  .capacity = 1024, .data = rows[j].data}};
            SendMessageW(parent, 0x4e, id, (uintptr_t)&n); // LVN_GETDISPINFOW
            // The parent may have destroyed the window or changed the rows.
            if (b->serial != serial || b->h != h) break;
            if (b->list_version != version || b->list_paused) {
                list_dirty(b, 1);
                break;
            }
            text[1023] = 0;
            if (n.item.text && (uintptr_t)n.item.text != UINTPTR_MAX) {
                n.item.sub = 0;
                WxeSendMessageW(h, 0x1074, j, (uintptr_t)&n.item);
            }
        }
        enter();
        if (b->serial == serial && b->h == h) b->list_busy = 0;
    }
    leave();
}
