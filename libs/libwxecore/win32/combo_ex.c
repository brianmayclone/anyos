// SPDX-License-Identifier: MIT
// ComboBoxEx32: a window around an ordinary combo box. It keeps what the
// program stores with each item. Images and indents are kept, not drawn.
#include "control_kit.h"
#include "combo_ex.h"
uintptr_t __stdcall GetParent(uintptr_t);
int __stdcall GetWindowRect(uintptr_t, int *);
uintptr_t __stdcall CallWindowProcW(uintptr_t, uintptr_t, u32, uintptr_t, uintptr_t);

enum { CB_ADDSTRING = 0x143, CB_DELETESTRING, CB_DIR, CB_GETCOUNT, CB_GETCURSEL, CB_GETLBTEXT, CB_GETLBTEXTLEN, CB_INSERTSTRING,
       CB_RESETCONTENT, CB_FINDSTRING, CB_SELECTSTRING, CB_SETCURSEL, CB_GETITEMDATA = 0x150, CB_SETITEMDATA = 0x151 };
enum { CBEIF_TEXT = 1, CBEIF_IMAGE = 2, CBEIF_SELECTED = 4, CBEIF_OVERLAY = 8, CBEIF_INDENT = 16, CBEIF_LPARAM = 32 };
enum { CBEN_INSERTITEM = -801, CBEN_DELETEITEM = -802, CBEN_ENDEDITA = -805, CBEN_ENDEDITW = -806 };
enum { CBENF_RETURN = 2, CBENF_ESCAPE = 3, FIELD_LIMIT = 260 };
enum { WS_CHILD_VISIBLE = 0x50000000, COMBO_STYLES = 0x0020ffff, CB_LAST = 0x166 };
typedef struct {
    u32 mask;
    intptr_t index;
    void *text;
    int capacity, image, selected, overlay, indent;
    uintptr_t data;
} Item; // COMBOBOXEXITEM
typedef struct { NoticeHeader header; Item item; } ItemNotice; // NMCOMBOBOXEX
typedef struct { NoticeHeader header; int changed, selection; u16 text[FIELD_LIMIT]; int why; } EditNoticeW; // NMCBEENDEDITW
typedef struct { NoticeHeader header; int changed, selection; char text[FIELD_LIMIT]; int why; } EditNoticeA;
typedef struct {
    uintptr_t combo, images, combo_proc;
    Item *items;
    int count, room, placing, ansi;
    u32 extended;
} ComboEx;

static int insert(uintptr_t h, ComboEx *c, const Item *from, int ansi) {
    static const u16 empty[] = {0};
    if (!from) return -1;
    const int at = from->index < 0 || from->index > c->count ? c->count : (int)from->index;
    if (c->count == c->room) {
        Item *more = allocate((c->room + 16) * sizeof *more);
        if (!more) return -1;
        for (int i = 0; i < c->count; ++i) more[i] = c->items[i];
        release(c->items);
        c->items = more, c->room += 16;
    }
    u16 *text = copy_text(from->mask & CBEIF_TEXT ? from->text : empty, ansi && from->mask & CBEIF_TEXT);
    const int made = text ? (int)SendMessageW(c->combo, CB_INSERTSTRING, (uintptr_t)at, (uintptr_t)text) : -1;
    release(text);
    if (made != at) return -1;
    for (int i = c->count++; i > at; --i) c->items[i] = c->items[i - 1];
    c->items[at] = (Item){.image = -1, .selected = -1};
    if (from->mask & CBEIF_IMAGE) c->items[at].image = from->image;
    if (from->mask & CBEIF_SELECTED) c->items[at].selected = from->selected;
    if (from->mask & CBEIF_OVERLAY) c->items[at].overlay = from->overlay;
    if (from->mask & CBEIF_INDENT) c->items[at].indent = from->indent;
    if (from->mask & CBEIF_LPARAM) c->items[at].data = from->data;
    ItemNotice n = {.item = *from};
    n.item.index = at;
    tell(h, CBEN_INSERTITEM, &n);
    return at;
}
static int remove(uintptr_t h, ComboEx *c, int at) {
    if (at < 0 || at >= c->count) return -1;
    ItemNotice n = {.item = c->items[at]};
    n.item.index = at, n.item.mask = CBEIF_LPARAM;
    tell(h, CBEN_DELETEITEM, &n);
    if (at >= c->count) return -1;
    SendMessageW(c->combo, CB_DELETESTRING, (uintptr_t)at, 0);
    for (--c->count; at < c->count; ++at) c->items[at] = c->items[at + 1];
    return c->count;
}
static void read_text(const ComboEx *c, intptr_t index, void *to, int capacity, int ansi) {
    u16 text[TEXT_LIMIT];
    text[0] = 0;
    if (index < 0) SendMessageW(c->combo, 0x0d, TEXT_LIMIT, (uintptr_t)text);
    else if ((intptr_t)SendMessageW(c->combo, CB_GETLBTEXTLEN, (uintptr_t)index, 0) < TEXT_LIMIT)
        SendMessageW(c->combo, CB_GETLBTEXT, (uintptr_t)index, (uintptr_t)text);
    give_text(text, to, capacity, ansi);
}
// The item -1 is what stands in the field.
static int get(const ComboEx *c, Item *to, int ansi) {
    static const Item field = {.image = -1, .selected = -1};
    if (!to || to->index < -1 || to->index >= c->count) return 0;
    const Item *from = to->index < 0 ? &field : &c->items[to->index];
    if (to->mask & CBEIF_TEXT) read_text(c, to->index, to->text, to->capacity, ansi);
    if (to->mask & CBEIF_IMAGE) to->image = from->image;
    if (to->mask & CBEIF_SELECTED) to->selected = from->selected;
    if (to->mask & CBEIF_OVERLAY) to->overlay = from->overlay;
    if (to->mask & CBEIF_INDENT) to->indent = from->indent;
    if (to->mask & CBEIF_LPARAM) to->data = from->data;
    return 1;
}
static int set(ComboEx *c, const Item *from, int ansi) {
    if (!from || from->index < -1 || from->index >= c->count) return 0;
    if (from->mask & CBEIF_TEXT) {
        u16 *text = copy_text(from->text, ansi);
        if (!text) return 0;
        if (from->index < 0) SendMessageW(c->combo, 0x0c, 0, (uintptr_t)text);
        else {
            const intptr_t selected = (int)SendMessageW(c->combo, CB_GETCURSEL, 0, 0);
            SendMessageW(c->combo, CB_DELETESTRING, (uintptr_t)from->index, 0);
            SendMessageW(c->combo, CB_INSERTSTRING, (uintptr_t)from->index, (uintptr_t)text);
            if (selected == from->index) SendMessageW(c->combo, CB_SETCURSEL, (uintptr_t)selected, 0);
        }
        release(text);
    }
    if (from->index < 0) return 1;
    Item *to = &c->items[from->index];
    if (from->mask & CBEIF_IMAGE) to->image = from->image;
    if (from->mask & CBEIF_SELECTED) to->selected = from->selected;
    if (from->mask & CBEIF_OVERLAY) to->overlay = from->overlay;
    if (from->mask & CBEIF_INDENT) to->indent = from->indent;
    if (from->mask & CBEIF_LPARAM) to->data = from->data;
    return 1;
}

// Enter and Escape end the editing of the field. True if the program does not
// want the key to do anything else.
static int end_edit(uintptr_t h, ComboEx *c, int why) {
    const int selection = why == CBENF_RETURN ? (int)SendMessageW(c->combo, CB_GETCURSEL, 0, 0) : -1;
    union { EditNoticeA narrow; EditNoticeW wide; } *n = allocate(sizeof *n);
    if (!n) return 0;
    uintptr_t handled;
    if (c->ansi) {
        n->narrow.selection = selection, n->narrow.why = why;
        read_text(c, -1, n->narrow.text, FIELD_LIMIT, 1);
        handled = tell(h, CBEN_ENDEDITA, n);
    } else {
        n->wide.selection = selection, n->wide.why = why;
        read_text(c, -1, n->wide.text, FIELD_LIMIT, 0);
        handled = tell(h, CBEN_ENDEDITW, n);
    }
    release(n);
    return handled != 0;
}
// Before the procedure of the combo box inside.
static uintptr_t __stdcall field_proc(uintptr_t combo, u32 m, uintptr_t w, uintptr_t l) {
    const uintptr_t h = GetParent(combo);
    ComboEx *c = h ? (ComboEx *)GetWindowLongPtrW(h, 0) : NULL;
    if (!c || c->combo != combo) return DefWindowProcW(combo, m, w, l);
    const uintptr_t next = c->combo_proc;
    if (m == 0x100 && (w == 13 || w == 27) && (style_of(combo) & 3) != 3 &&
        end_edit(h, c, w == 13 ? CBENF_RETURN : CBENF_ESCAPE)) return 0;
    return CallWindowProcW(next, combo, m, w, l);
}

// As high as the closed combo box. The height that the program gave is that
// of the open list.
static void place(uintptr_t h, ComboEx *c) {
    int own[4] = {0}, whole[4] = {0}, combo[4] = {0};
    if (c->placing || !c->combo) return;
    c->placing = 1;
    GetClientRect(h, own);
    GetWindowRect(h, whole);
    GetWindowRect(c->combo, combo);
    const int height = combo[3] - combo[1], frame = whole[3] - whole[1] - own[3];
    if (own[2] != combo[2] - combo[0]) SetWindowPos(c->combo, 0, 0, 0, own[2], height, 0x14);
    if (height > 0 && own[3] != height) SetWindowPos(h, 0, 0, 0, whole[2] - whole[0], height + frame, 0x16);
    c->placing = 0;
}
static int create(uintptr_t h, uintptr_t l) {
    const struct { void *data; uintptr_t module, menu, parent; int height, width, y, x; u32 style; } *made = (const void *)l;
    ComboEx *c = allocate(sizeof *c);
    if (!c) return 0;
    c->combo = CreateWindowExW(0, L"ComboBox", NULL, WS_CHILD_VISIBLE | (made->style & COMBO_STYLES), 0, 0, made->width,
                               made->height, h, GetWindowLongPtrW(h, -12), 0, NULL);
    if (!c->combo) return release(c), 0;
    SetWindowLongPtrW(h, 0, (uintptr_t)c);
    c->combo_proc = SetWindowLongPtrW(c->combo, -4, (uintptr_t)field_proc);
    place(h, c);
    return 1;
}

uintptr_t __stdcall wxe_combo_ex_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    ComboEx *c = (ComboEx *)GetWindowLongPtrW(h, 0);
    if (m == 1) return create(h, l) ? 0 : UINTPTR_MAX;
    if (!c) return DefWindowProcW(h, m, w, l);
    uintptr_t before;
    switch (m) {
    case 0x82:
        SetWindowLongPtrW(h, 0, 0);
        release(c->items), release(c);
        return 0;
    case 5: place(h, c); return 0;
    case 7: SetFocus(c->combo); return 0;
    case 0x0c: case 0x0d: case 0x0e: case 0x30: case 0x31:
        return SendMessageW(c->combo, m, w, l);
    case 0x111: // CBN_ codes come from this window, not from the one inside
        if (l == c->combo) return SendMessageW(GetParent(h), m, (w & 0xffff0000u) | ((u32)GetWindowLongPtrW(h, -12) & 0xffff), h);
        break;
    case 0x401: case 0x40b: return (uintptr_t)(intptr_t)insert(h, c, (const Item *)l, m == 0x401);
    case 0x402: before = c->images; c->images = l; return before;
    case 0x403: return c->images;
    case 0x404: case 0x40d: return (uintptr_t)get(c, (Item *)l, m == 0x404);
    case 0x405: case 0x40c: return (uintptr_t)set(c, (const Item *)l, m == 0x405);
    case 0x406: return c->combo;
    // The combo box of anyOS has no window of its own for its field.
    case 0x407: return (style_of(c->combo) & 3) == 3 ? 0 : c->combo;
    case 0x408: before = c->extended; c->extended = (u32)l; return before;
    case 0x40e: before = c->extended; c->extended = w ? ((u32)before & ~(u32)w) | ((u32)l & (u32)w) : (u32)l; return before;
    case 0x409: return c->extended;
    case 0x40a: return 0; // CBEM_HASEDITCHANGED
    case 0x2005: before = !c->ansi; c->ansi = !w; return before;
    case 0x2006: return !c->ansi;
    case CB_ADDSTRING: case CB_INSERTSTRING: {
        const Item item = {.mask = CBEIF_TEXT, .index = m == CB_ADDSTRING ? -1 : (int)w, .text = (void *)l};
        return (uintptr_t)(intptr_t)insert(h, c, &item, 0);
    }
    case CB_DELETESTRING: return (uintptr_t)(intptr_t)remove(h, c, (int)w);
    case CB_RESETCONTENT: c->count = 0; return SendMessageW(c->combo, m, w, l);
    case CB_GETITEMDATA: return w < (uintptr_t)c->count ? c->items[w].data : UINTPTR_MAX;
    case CB_SETITEMDATA: if (w >= (uintptr_t)c->count) return UINTPTR_MAX; c->items[w].data = l; return 1;
    }
    if (m >= 0x140 && m <= CB_LAST) return SendMessageW(c->combo, m, w, l);
    return DefWindowProcW(h, m, w, l);
}
