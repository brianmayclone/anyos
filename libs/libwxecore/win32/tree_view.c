// SPDX-License-Identifier: MIT
// SysTreeView32: items with a text, a state image and an image, selection,
// closed branches, keyboard and scrolling. It is an ordinary window procedure
// in the process, so programs can replace or derive it.
#include "dispatcher.h"
#include "tree_view.h"

DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(uintptr_t, u32, void *);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT u32 __stdcall GetSysColor(int);
int __stdcall GetClientRect(uintptr_t, int *);
int __stdcall InvalidateRect(uintptr_t, const int *, int);
uintptr_t __stdcall SendMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
uintptr_t __stdcall DefWindowProcW(uintptr_t, u32, uintptr_t, uintptr_t);
uintptr_t __stdcall GetFocus(void);
uintptr_t __stdcall SetFocus(uintptr_t);
uintptr_t __stdcall BeginPaint(uintptr_t, void *);
int __stdcall EndPaint(uintptr_t, const void *);
uintptr_t __stdcall CreateCompatibleDC(uintptr_t);
uintptr_t __stdcall CreateCompatibleBitmap(uintptr_t, int, int);
uintptr_t __stdcall SelectObject(uintptr_t, uintptr_t);
int __stdcall DeleteDC(uintptr_t);
int __stdcall DeleteObject(uintptr_t);
int __stdcall BitBlt(uintptr_t, int, int, int, int, uintptr_t, int, int, u32);
int __stdcall SetBkMode(uintptr_t, int);
u32 __stdcall SetBkColor(uintptr_t, u32);
u32 __stdcall SetTextColor(uintptr_t, u32);
int __stdcall DrawTextW(uintptr_t, const u16 *, int, int *, u32);
int __stdcall ExtTextOutW(uintptr_t, int, int, u32, const int *, const u16 *, u32, const int *);
int __stdcall ImageList_Draw(uintptr_t, int, uintptr_t, int, int, u32);
int __stdcall ImageList_GetIconSize(uintptr_t, int *, int *);
#ifdef _M_X64
uintptr_t GetWindowLongPtrW(uintptr_t, int);
uintptr_t SetWindowLongPtrW(uintptr_t, int, uintptr_t);
#else
u32 __stdcall GetWindowLongW(u32, int);
u32 __stdcall SetWindowLongW(u32, int, u32);
#define GetWindowLongPtrW GetWindowLongW
#define SetWindowLongPtrW SetWindowLongW
#endif

enum { ITEM_LIMIT = 1 << 16, TEXT_LIMIT = 1024, BAR = 8, BUTTON = 9, MARGIN = 3 };
enum { TVS_HASBUTTONS = 1, TVS_LINESATROOT = 4, TVS_SHOWSELALWAYS = 0x20, TVS_CHECKBOXES = 0x100, TVS_FULLROWSELECT = 0x1000 };
enum { TVIF_TEXT = 1, TVIF_IMAGE = 2, TVIF_PARAM = 4, TVIF_STATE = 8, TVIF_HANDLE = 16, TVIF_SELECTEDIMAGE = 32,
       TVIF_CHILDREN = 64 };
enum { TVIS_SELECTED = 2, TVIS_BOLD = 16, TVIS_EXPANDED = 32, TVIS_EXPANDEDONCE = 64, TVIS_STATEIMAGE = 0xf000 };
enum { TVE_COLLAPSE = 1, TVE_EXPAND = 2, TVE_TOGGLE = 3 };
enum { TVC_UNKNOWN, TVC_BYMOUSE, TVC_BYKEYBOARD };
enum { TVHT_NOWHERE = 1, TVHT_ONITEMICON = 2, TVHT_ONITEMLABEL = 4, TVHT_ONITEMINDENT = 8, TVHT_ONITEMBUTTON = 16,
       TVHT_ONITEMRIGHT = 32, TVHT_ONITEMSTATEICON = 64, TVHT_ABOVE = 256, TVHT_BELOW = 512, TVHT_TORIGHT = 1024,
       TVHT_TOLEFT = 2048 };
enum { NM_CLICK = -2, NM_DBLCLK = -3, NM_RETURN = -4, NM_RCLICK = -5, NM_SETFOCUS = -7, NM_KILLFOCUS = -8 };
// The A codes. The W codes lie 49 below.
enum { TVN_SELCHANGING = -401, TVN_SELCHANGED = -402, TVN_ITEMEXPANDING = -405, TVN_ITEMEXPANDED = -406,
       TVN_DELETEITEM = -409, WIDE_CODES = 49 };
#define TVI_ROOT ((uintptr_t)-65536)
#define TVI_FIRST ((uintptr_t)-65535)
#define TVI_LAST ((uintptr_t)-65534)
#define TVI_SORT ((uintptr_t)-65533)

// Items stand in the order of the open tree, children behind their parent.
typedef struct {
    uintptr_t id, data;
    int depth, image, selected_image, children;
    u32 state;
    u16 *text;
} Node;
typedef struct {
    Node *items;
    int count, room, top, line, height, indent, frozen;
    u32 ansi, text_color, back_color; // colors as their complement, 0 is the default
    uintptr_t sequence, selected, dropped, font, images, state_images;
} Tree;
typedef struct {
    u32 mask;
    uintptr_t item;
    u32 state, state_mask;
    u16 *text;
    int capacity, image, selected_image, children;
    uintptr_t data;
} TreeItem; // TVITEMW
typedef struct { uintptr_t hwnd, id; int code; } Header; // NMHDR
typedef struct { Header header; u32 action; TreeItem old, current; int x, y; } TreeNotice; // NMTREEVIEWW
typedef struct { int x, y; u32 flags; uintptr_t item; } TreeHit; // TVHITTESTINFO

static Tree *tree_of(uintptr_t h) { return (Tree *)GetWindowLongPtrW(h, 0); }
static u32 style_of(uintptr_t h) { return (u32)GetWindowLongPtrW(h, -16); }
static void *allocate(size_t bytes) { return HeapAlloc(GetProcessHeap(), 8, bytes); }
static void release(void *p) { if (p) HeapFree(GetProcessHeap(), 0, p); }

static int find(const Tree *t, uintptr_t id) {
    for (int i = 0; id && i < t->count; ++i)
        if (t->items[i].id == id) return i;
    return -1;
}
static int branch_end(const Tree *t, int i) {
    int end = i + 1;
    while (end < t->count && t->items[end].depth > t->items[i].depth) ++end;
    return end;
}
static int parent_of(const Tree *t, int i) {
    int depth = t->items[i].depth;
    while (--i >= 0)
        if (t->items[i].depth < depth) return i;
    return -1;
}
// The next item that no closed branch hides.
static int next_shown(const Tree *t, int i) {
    return t->items[i].state & TVIS_EXPANDED ? i + 1 : branch_end(t, i);
}
static int row_of(const Tree *t, int item) {
    int row = 0;
    for (int i = 0; i < t->count; i = next_shown(t, i), ++row) {
        if (i == item) return row;
        if (i > item) break;
    }
    return -1;
}
static int at_row(const Tree *t, int row) {
    for (int i = 0; row >= 0 && i < t->count; i = next_shown(t, i))
        if (!row--) return i;
    return -1;
}
static int row_count(const Tree *t) {
    int rows = 0;
    for (int i = 0; i < t->count; i = next_shown(t, i)) ++rows;
    return rows;
}
static int has_children(const Tree *t, int i) { return branch_end(t, i) > i + 1 || t->items[i].children > 0; }

static void client(uintptr_t h, int *width, int *height) {
    int r[4] = {0};
    GetClientRect(h, r);
    if (width) *width = r[2];
    if (height) *height = r[3];
}
static int page_rows(uintptr_t h, const Tree *t) {
    int height;
    client(h, NULL, &height);
    return height > t->height ? height / t->height : 1;
}
static void scroll(uintptr_t h, Tree *t, int top) {
    int last = row_count(t) - page_rows(h, t);
    if (top > last) top = last;
    t->top = top < 0 ? 0 : top;
}
static void refresh(uintptr_t h, const Tree *t) {
    if (!t->frozen) InvalidateRect(h, NULL, 0);
}

static int text_width(const Tree *t, const u16 *text) {
    uintptr_t dc = CreateCompatibleDC(0), old = dc && t->font ? SelectObject(dc, t->font) : 0;
    int r[4] = {0};
    if (dc && text) DrawTextW(dc, text, -1, r, 0xc20); // single line, no prefix, measure only
    if (old) SelectObject(dc, old);
    if (dc) DeleteDC(dc);
    return r[2];
}
static void measure(Tree *t) {
    static const u16 sample[] = {'X', 'g', 0};
    uintptr_t dc = CreateCompatibleDC(0), old = dc && t->font ? SelectObject(dc, t->font) : 0;
    int r[4] = {0};
    if (dc) DrawTextW(dc, sample, 2, r, 0x420);
    if (old) SelectObject(dc, old);
    if (dc) DeleteDC(dc);
    t->line = r[3] > 0 ? r[3] : 16;
    if (t->height < t->line + 2) t->height = t->line + 2;
    if (t->height < 18) t->height = 18;
}

// Where the parts of an item lie. A part that is missing has no width.
typedef struct { int button, state, state_width, image, image_width, label; } Parts;
static Parts parts(uintptr_t h, const Tree *t, int i) {
    const Node *item = t->items + i;
    u32 style = style_of(h);
    int x = item->depth * t->indent, height;
    Parts p = {.button = -1};
    if (style & TVS_LINESATROOT) x += t->indent;
    if (style & TVS_HASBUTTONS && (item->depth || style & TVS_LINESATROOT) && has_children(t, i))
        p.button = x - t->indent + (t->indent - BUTTON) / 2;
    p.state = x;
    if (item->state & TVIS_STATEIMAGE &&
        (!t->state_images || !ImageList_GetIconSize(t->state_images, &p.state_width, &height)))
        p.state_width = style & TVS_CHECKBOXES ? 16 : 0;
    p.image = p.state + p.state_width;
    if (t->images && ImageList_GetIconSize(t->images, &p.image_width, &height)) p.image_width += 2;
    p.label = p.image + p.image_width;
    return p;
}

static void box(uintptr_t dc, int x, int y, int w, int h, u32 color) {
    int r[] = {x, y, x + w, y + h};
    SetBkColor(dc, color);
    ExtTextOutW(dc, 0, 0, 2, r, NULL, 0, NULL);
}
static void frame(uintptr_t dc, int x, int y, int side, u32 color, u32 inside) {
    box(dc, x, y, side, side, color);
    box(dc, x + 1, y + 1, side - 2, side - 2, inside);
}
static void draw_item(uintptr_t h, const Tree *t, uintptr_t dc, int i, int y, int width) {
    const Node *item = t->items + i;
    Parts p = parts(h, t, i);
    u32 back = t->back_color ? ~t->back_color : GetSysColor(5);
    u32 front = t->text_color ? ~t->text_color : GetSysColor(8), line = GetSysColor(16);
    int middle = y + t->height / 2;
    if (p.button >= 0) {
        int top = middle - BUTTON / 2;
        frame(dc, p.button, top, BUTTON, line, back);
        box(dc, p.button + 2, middle, BUTTON - 4, 1, front);
        if (!(item->state & TVIS_EXPANDED)) box(dc, p.button + BUTTON / 2, top + 2, 1, BUTTON - 4, front);
    }
    int state = item->state >> 12 & 15;
    if (p.state_width && t->state_images) {
        ImageList_Draw(t->state_images, state, dc, p.state, y + (t->height - 16) / 2, 1);
    } else if (p.state_width) {
        frame(dc, p.state + 1, middle - 6, 13, line, back);
        if (state == 2) box(dc, p.state + 4, middle - 3, 7, 7, front);
    }
    int chosen = item->id == t->selected;
    if (p.image_width)
        ImageList_Draw(t->images, chosen ? item->selected_image : item->image, dc, p.image, y + (t->height - 16) / 2, 1);
    int focus = GetFocus() == h, lit = item->id == t->dropped || (chosen && (focus || style_of(h) & TVS_SHOWSELALWAYS));
    if (lit) {
        int full = style_of(h) & TVS_FULLROWSELECT, x = full ? 0 : p.label;
        box(dc, x, y, full ? width : text_width(t, item->text) + 2 * MARGIN, t->height, GetSysColor(focus ? 13 : 15));
    }
    if (!item->text) return;
    SetTextColor(dc, lit && focus ? GetSysColor(14) : front);
    for (int bold = !!(item->state & TVIS_BOLD); bold >= 0; --bold) {
        int r[] = {p.label + MARGIN + bold, y, width, y + t->height};
        DrawTextW(dc, item->text, -1, r, 0x824); // single line, centred, no prefix
    }
}
static void draw(uintptr_t h, uintptr_t target, const Tree *t) {
    int width, height;
    client(h, &width, &height);
    if (width <= 0 || height <= 0 || width > 8192 || height > 8192) return;
    uintptr_t dc = CreateCompatibleDC(target), bitmap = dc ? CreateCompatibleBitmap(target, width, height) : 0;
    uintptr_t old = bitmap ? SelectObject(dc, bitmap) : 0;
    if (old) {
        uintptr_t font = t->font ? SelectObject(dc, t->font) : 0;
        SetBkMode(dc, 1);
        box(dc, 0, 0, width, height, t->back_color ? ~t->back_color : GetSysColor(5));
        int rows = row_count(t), page = page_rows(h, t), y = 0;
        int right = rows > page ? width - BAR : width;
        for (int i = at_row(t, t->top); i >= 0 && i < t->count && y < height; i = next_shown(t, i), y += t->height)
            draw_item(h, t, dc, i, y, right);
        if (rows > page) {
            int size = (int)((double)height * page / rows);
            if (size < 16) size = 16;
            box(dc, right, 0, BAR, height, t->back_color ? ~t->back_color : GetSysColor(5));
            box(dc, right + 2, (int)((double)(height - size) * t->top / (rows - page)), BAR - 4, size, GetSysColor(16));
        }
        BitBlt(target, 0, 0, width, height, dc, 0, 0, 0xcc0020);
        if (font) SelectObject(dc, font);
        SelectObject(dc, old);
    }
    if (bitmap) DeleteObject(bitmap);
    if (dc) DeleteDC(dc);
}

static uintptr_t tell(uintptr_t h, int code, void *notice) {
    Header *header = notice;
    *header = (Header){h, GetWindowLongPtrW(h, -12), code};
    return SendMessageW(GetWindowLongPtrW(h, -8), 0x4e, header->id, (uintptr_t)notice);
}
static uintptr_t tell_plain(uintptr_t h, int code) {
    Header header;
    return tell(h, code, &header);
}
static TreeItem described(const Tree *t, int i) {
    if (i < 0) return (TreeItem){0};
    const Node *item = t->items + i;
    return (TreeItem){.mask = TVIF_HANDLE | TVIF_PARAM | TVIF_STATE, .item = item->id, .state_mask = 0xffff,
                      .state = item->state | (item->id == t->selected ? TVIS_SELECTED : 0), .data = item->data};
}
static uintptr_t tell_tree(uintptr_t h, const Tree *t, int code, u32 action, TreeItem old, TreeItem current) {
    TreeNotice n = {.action = action, .old = old, .current = current};
    return tell(h, t->ansi ? code : code - WIDE_CODES, &n);
}
// A handler may change or destroy the tree. Callers look items up again.
static int select_item(uintptr_t h, uintptr_t id, u32 action) {
    Tree *t = tree_of(h);
    if (id == t->selected) return 1;
    TreeItem old = described(t, find(t, t->selected)), current = described(t, find(t, id));
    if (id && !current.item) return 0;
    if (tell_tree(h, t, TVN_SELCHANGING, action, old, current) || !(t = tree_of(h)) || (id && find(t, id) < 0)) return 0;
    t->selected = id;
    old.state &= ~TVIS_SELECTED;
    current.state |= id ? TVIS_SELECTED : 0;
    // Open the branches around the selection and move it into view.
    for (int i = find(t, id); i >= 0 && (i = parent_of(t, i)) >= 0;) t->items[i].state |= TVIS_EXPANDED;
    int row = row_of(t, find(t, id)), page = page_rows(h, t);
    if (row >= 0 && row < t->top) scroll(h, t, row);
    if (row >= t->top + page) scroll(h, t, row - page + 1);
    refresh(h, t);
    tell_tree(h, t, TVN_SELCHANGED, action, old, current);
    return 1;
}
static int expand(uintptr_t h, uintptr_t id, u32 action) {
    Tree *t = tree_of(h);
    int i = find(t, id);
    if (i < 0) return 0;
    u32 how = action & 3, open = t->items[i].state & TVIS_EXPANDED;
    if (how == TVE_TOGGLE) how = open ? TVE_COLLAPSE : TVE_EXPAND;
    if (!how || !has_children(t, i) || (how == TVE_EXPAND) == !!open) return 0;
    if (tell_tree(h, t, TVN_ITEMEXPANDING, how, (TreeItem){0}, described(t, i)) || !(t = tree_of(h)) ||
        (i = find(t, id)) < 0) return 0;
    if (how == TVE_EXPAND) t->items[i].state |= TVIS_EXPANDED | TVIS_EXPANDEDONCE;
    else t->items[i].state &= ~TVIS_EXPANDED;
    TreeItem now = described(t, i);
    int hidden = find(t, t->selected);
    if (how == TVE_COLLAPSE && hidden > i && hidden < branch_end(t, i)) {
        select_item(h, id, TVC_UNKNOWN);
        if (!(t = tree_of(h))) return 1;
    }
    scroll(h, t, t->top);
    refresh(h, t);
    tell_tree(h, t, TVN_ITEMEXPANDED, how, (TreeItem){0}, now);
    return 1;
}

static u16 *copy_text(const void *source, int ansi) {
    static const u16 empty[] = {0};
    if (!source || (uintptr_t)source == UINTPTR_MAX) source = empty, ansi = 0; // LPSTR_TEXTCALLBACK
    const u16 *s = source;
    int n = 0;
    if (ansi) n = MultiByteToWideChar(0, 0, source, -1, NULL, 0);
    else while (s[n++]) {}
    if (n <= 0) return NULL;
    u16 *text = allocate(n * sizeof *text);
    if (!text) return NULL;
    if (ansi) MultiByteToWideChar(0, 0, source, -1, text, n);
    else for (int i = 0; i < n; ++i) text[i] = s[i];
    return text;
}
static int assign(Node *item, const TreeItem *from, int ansi) {
    if (from->mask & TVIF_TEXT) {
        u16 *text = copy_text(from->text, ansi);
        if (!text) return 0;
        release(item->text);
        item->text = text;
    }
    if (from->mask & TVIF_IMAGE) item->image = from->image;
    if (from->mask & TVIF_SELECTEDIMAGE) item->selected_image = from->selected_image;
    if (from->mask & TVIF_CHILDREN) item->children = from->children;
    if (from->mask & TVIF_PARAM) item->data = from->data;
    if (from->mask & TVIF_STATE) item->state = (item->state & ~from->state_mask) | (from->state & from->state_mask);
    item->state &= ~TVIS_SELECTED;
    return 1;
}
static int compare(const u16 *a, const u16 *b) {
    for (;; ++a, ++b) {
        u32 x = *a >= 'A' && *a <= 'Z' ? *a + 32 : *a, y = *b >= 'A' && *b <= 'Z' ? *b + 32 : *b;
        if (x != y || !x) return (int)x - (int)y;
    }
}
static uintptr_t insert(uintptr_t h, Tree *t, const uintptr_t *request, int ansi) {
    uintptr_t parent = request[0] == TVI_ROOT ? 0 : request[0], after = request[1];
    int above = find(t, parent), at = above + 1, end = above < 0 ? t->count : branch_end(t, above);
    if ((parent && above < 0) || t->count >= ITEM_LIMIT) return 0;
    if (t->count == t->room) {
        int room = t->room ? t->room * 2 : 64;
        Node *items = allocate(room * sizeof *items);
        if (!items) return 0;
        for (int i = 0; i < t->count; ++i) items[i] = t->items[i];
        release(t->items);
        t->items = items, t->room = room;
    }
    Node item = {.id = t->sequence + 1, .depth = above < 0 ? 0 : t->items[above].depth + 1};
    if (style_of(h) & TVS_CHECKBOXES) item.state = 0x1000;
    if (!t->sequence) t->ansi = ansi;
    if (!assign(&item, (const TreeItem *)(request + 2), ansi)) return 0;
    if (!item.text && !(item.text = copy_text(NULL, 0))) return 0;
    if (after == TVI_SORT) {
        while (at < end && compare(t->items[at].text, item.text) <= 0) at = branch_end(t, at);
    } else if (after != TVI_FIRST) {
        int before = after && after != TVI_LAST ? find(t, after) : -1;
        at = before >= 0 && before < end && parent_of(t, before) == above ? branch_end(t, before) : end;
    }
    for (int i = t->count; i > at; --i) t->items[i] = t->items[i - 1];
    t->items[at] = item;
    ++t->count;
    return ++t->sequence;
}
static void remove_branch(uintptr_t h, uintptr_t id) {
    for (;;) { // The last item of the branch first, one at a time.
        Tree *t = tree_of(h);
        int i = t ? id ? find(t, id) : 0 : -1;
        if (i < 0 || !t->count) return;
        int last = id ? branch_end(t, i) - 1 : t->count - 1;
        Node gone = t->items[last];
        TreeItem old = described(t, last);
        if (gone.id == t->selected) t->selected = 0;
        if (gone.id == t->dropped) t->dropped = 0;
        --t->count;
        for (int k = last; k < t->count; ++k) t->items[k] = t->items[k + 1];
        release(gone.text);
        tell_tree(h, t, TVN_DELETEITEM, 0, old, (TreeItem){0});
        if (gone.id == id) return;
    }
}
static int query(const Tree *t, TreeItem *out, int ansi) {
    int i = out ? find(t, out->item) : -1;
    if (i < 0) return 0;
    const Node *item = t->items + i;
    if (out->mask & TVIF_IMAGE) out->image = item->image;
    if (out->mask & TVIF_SELECTEDIMAGE) out->selected_image = item->selected_image;
    if (out->mask & TVIF_CHILDREN) out->children = has_children(t, i);
    if (out->mask & TVIF_PARAM) out->data = item->data;
    if (out->mask & TVIF_STATE) out->state = item->state | (item->id == t->selected ? TVIS_SELECTED : 0);
    if (!(out->mask & TVIF_TEXT) || !out->text || out->capacity <= 0) return 1;
    if (!ansi) {
        int n = 0;
        for (; n + 1 < out->capacity && item->text[n]; ++n) out->text[n] = item->text[n];
        out->text[n] = 0;
        return 1;
    }
    char text[TEXT_LIMIT], *to = (char *)out->text;
    int units = 0, n;
    while (item->text[units] && units < TEXT_LIMIT / 3) ++units;
    n = WideCharToMultiByte(0, 0, item->text, units, text, sizeof text, NULL, NULL);
    if (n >= out->capacity) n = out->capacity - 1;
    for (int k = 0; k < n; ++k) to[k] = text[k];
    to[n] = 0;
    return 1;
}
static uintptr_t hit_test(uintptr_t h, const Tree *t, TreeHit *hit) {
    int width, height, x = hit->x;
    client(h, &width, &height);
    hit->item = 0;
    hit->flags = (hit->y < 0 ? TVHT_ABOVE : hit->y >= height ? TVHT_BELOW : 0) |
                 (x < 0 ? TVHT_TOLEFT : x >= width ? TVHT_TORIGHT : 0);
    if (hit->flags) return 0;
    int i = at_row(t, t->top + hit->y / t->height);
    if (i < 0) { hit->flags = TVHT_NOWHERE; return 0; }
    Parts p = parts(h, t, i);
    if (p.button >= 0 && x >= p.button - 2 && x < p.button + BUTTON + 2) hit->flags = TVHT_ONITEMBUTTON;
    else if (x < p.state) hit->flags = TVHT_ONITEMINDENT;
    else if (x < p.image) hit->flags = TVHT_ONITEMSTATEICON;
    else if (x < p.label) hit->flags = TVHT_ONITEMICON;
    else hit->flags = x < p.label + text_width(t, t->items[i].text) + 2 * MARGIN ? TVHT_ONITEMLABEL : TVHT_ONITEMRIGHT;
    return hit->item = t->items[i].id;
}
static uintptr_t neighbour(uintptr_t h, const Tree *t, u32 which, uintptr_t from) {
    int i = find(t, from), to = -1, row;
    switch (which) {
    case 0: to = 0; break;
    case 5: to = at_row(t, t->top); break;                       // first visible
    case 8: return t->dropped;
    case 9: return t->selected;
    case 10: to = at_row(t, row_count(t) - 1); break;            // last visible
    case 4: // child, of the root without an item
        if (!from || from == TVI_ROOT) to = 0;
        else if (i >= 0 && branch_end(t, i) > i + 1) to = i + 1;
        break;
    default:
        if (i < 0) return 0;
        if (which == 1) {
            to = branch_end(t, i);
            if (to < t->count && t->items[to].depth < t->items[i].depth) to = -1;
        } else if (which == 2) {
            to = i - 1;
            while (to >= 0 && t->items[to].depth > t->items[i].depth) --to;
            if (to >= 0 && t->items[to].depth < t->items[i].depth) to = -1;
        } else if (which == 3) to = parent_of(t, i);
        else if ((which == 6 || which == 7) && (row = row_of(t, i)) >= 0) to = at_row(t, which == 6 ? row + 1 : row - 1);
    }
    (void)h;
    return to >= 0 && to < t->count ? t->items[to].id : 0;
}
static int item_rect(uintptr_t h, const Tree *t, int label, int *r) {
    int i = r ? find(t, *(uintptr_t *)r) : -1, row = i < 0 ? -1 : row_of(t, i), width;
    if (row < 0) return 0;
    client(h, &width, NULL);
    r[0] = 0, r[2] = width;
    r[1] = (row - t->top) * t->height, r[3] = r[1] + t->height;
    if (label) {
        r[0] = parts(h, t, i).label;
        r[2] = r[0] + text_width(t, t->items[i].text) + 2 * MARGIN;
    }
    return 1;
}
static uintptr_t swap(uintptr_t *slot, uintptr_t value) {
    uintptr_t old = *slot;
    *slot = value;
    return old;
}
static u32 recolor(u32 *slot, u32 color) {
    u32 old = *slot ? ~*slot : UINT32_MAX;
    *slot = ~color;
    return old;
}

static uintptr_t message(uintptr_t h, Tree *t, u32 m, uintptr_t w, uintptr_t l) {
    uintptr_t result = 1;
    int i;
    switch (m) {
    case 0x1105: return t->count;
    case 0x1106: return t->indent;
    case 0x1108: return w == 2 ? t->state_images : t->images;
    case 0x110a: return neighbour(h, t, (u32)w, l);
    case 0x110c: case 0x113e: return query(t, (TreeItem *)l, m == 0x110c);
    case 0x1104: return item_rect(h, t, (int)w, (int *)l);
    case 0x1110: return page_rows(h, t);
    case 0x1111: return l ? hit_test(h, t, (TreeHit *)l) : 0;
    case 0x111c: return t->height;
    case 0x111f: return t->back_color ? ~t->back_color : UINT32_MAX;
    case 0x1120: return t->text_color ? ~t->text_color : UINT32_MAX;
    case 0x1127: // TVM_GETITEMSTATE
        i = find(t, w);
        return i < 0 ? 0 : (t->items[i].state | (w == t->selected ? TVIS_SELECTED : 0)) & (u32)l;
    case 0x2005: result = !t->ansi; t->ansi = !w; return result;
    case 0x2006: return !t->ansi;
    case 0x1102: return expand(h, l, (u32)w);
    case 0x110b:
        if (w == 9) return select_item(h, l, TVC_UNKNOWN);
        i = find(t, l);
        if (l && i < 0) return 0;
        if (w == 8) t->dropped = l;
        else if (w == 5 && i >= 0) scroll(h, t, row_of(t, i));
        else return 0;
        break;
    case 0x1114: { // TVM_ENSUREVISIBLE
        if ((i = find(t, l)) < 0) return 0;
        for (int up = i; (up = parent_of(t, up)) >= 0;) t->items[up].state |= TVIS_EXPANDED;
        int row = row_of(t, i), page = page_rows(h, t), top = t->top;
        if (row < top) scroll(h, t, row);
        if (row >= top + page) scroll(h, t, row - page + 1);
        result = t->top != top;
        break;
    }
    case 0x1100: case 0x1132:
        if (!l || !(result = insert(h, t, (const uintptr_t *)l, m == 0x1100))) return 0;
        break;
    case 0x1101:
        if (l && l != TVI_ROOT && find(t, l) < 0) return 0;
        remove_branch(h, l == TVI_ROOT ? 0 : l);
        if (!(t = tree_of(h))) return 1;
        scroll(h, t, t->top);
        break;
    case 0x110d: case 0x113f:
        i = l ? find(t, ((const TreeItem *)l)->item) : -1;
        if (i < 0 || !assign(t->items + i, (const TreeItem *)l, m == 0x110d)) return 0;
        break;
    case 0x1107: t->indent = (int)w < 16 ? 16 : (int)w; break;
    case 0x1109: result = swap(w == 2 ? &t->state_images : &t->images, l); break;
    case 0x111b: // TVM_SETITEMHEIGHT
        result = t->height;
        if ((int16_t)w > 0) t->height = (int16_t)w;
        else t->height = 0, measure(t);
        break;
    case 0x111d: result = recolor(&t->back_color, (u32)l); break;
    case 0x111e: result = recolor(&t->text_color, (u32)l); break;
    default: return 0;
    }
    refresh(h, t);
    return result;
}

static void toggle_check(uintptr_t h, Tree *t, uintptr_t id) {
    int i = find(t, id);
    u32 state = i < 0 ? 0 : t->items[i].state >> 12 & 15;
    if (!(style_of(h) & TVS_CHECKBOXES) || (state != 1 && state != 2)) return;
    t->items[i].state ^= 0x3000;
    refresh(h, t);
}
static void press(uintptr_t h, Tree *t, u32 m, uintptr_t l) {
    TreeHit hit = {.x = (int16_t)l, .y = (int16_t)(l >> 16)};
    int width, height, rows = row_count(t), page = page_rows(h, t);
    client(h, &width, &height);
    if (m == 0x201 && rows > page && hit.x >= width - BAR) {
        scroll(h, t, (int)((double)hit.y * (rows - page) / (height > 1 ? height - 1 : 1)));
        refresh(h, t);
        return;
    }
    if (GetFocus() != h) SetFocus(h);
    uintptr_t id = hit_test(h, t, &hit);
    if (m == 0x201 && hit.flags == TVHT_ONITEMBUTTON) {
        expand(h, id, TVE_TOGGLE);
        return;
    }
    if (tell_plain(h, m == 0x201 ? NM_CLICK : m == 0x203 ? NM_DBLCLK : NM_RCLICK)) return;
    if (!(t = tree_of(h)) || !id || find(t, id) < 0 || m == 0x204) return;
    if (hit.flags == TVHT_ONITEMSTATEICON) {
        toggle_check(h, t, id);
        return;
    }
    if (m == 0x203) expand(h, id, TVE_TOGGLE);
    else if (hit.flags & (TVHT_ONITEMICON | TVHT_ONITEMLABEL) || style_of(h) & TVS_FULLROWSELECT)
        select_item(h, id, TVC_BYMOUSE);
}
static void key(uintptr_t h, Tree *t, u32 code) {
    int i = find(t, t->selected), row = i < 0 ? -1 : row_of(t, i), rows = row_count(t), page = page_rows(h, t);
    int open = i >= 0 && t->items[i].state & TVIS_EXPANDED && has_children(t, i);
    switch (code) {
    case 13: tell_plain(h, NM_RETURN); return;
    case 32: toggle_check(h, t, t->selected); return;
    case 33: row -= page; break;
    case 34: row += page; break;
    case 35: row = rows - 1; break;
    case 36: row = 0; break;
    case 37:
        if (open) { expand(h, t->selected, TVE_COLLAPSE); return; }
        if (i < 0 || (i = parent_of(t, i)) < 0) return;
        row = row_of(t, i);
        break;
    case 39:
        if (i >= 0 && !has_children(t, i)) return;
        if (i >= 0 && !open) { expand(h, t->selected, TVE_EXPAND); return; }
        ++row;
        break;
    case 38: --row; break;
    case 40: ++row; break;
    case 107: case 109: expand(h, t->selected, code == 107 ? TVE_EXPAND : TVE_COLLAPSE); return;
    default: return;
    }
    if (row >= rows) row = rows - 1;
    if (row < 0) row = 0;
    if ((i = at_row(t, row)) >= 0) select_item(h, t->items[i].id, TVC_BYKEYBOARD);
}

uintptr_t __stdcall wxe_tree_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    Tree *t = tree_of(h);
    if (m == 1) {
        if (!t && !(t = allocate(sizeof *t))) return UINTPTR_MAX;
        t->indent = 19;
        measure(t);
        SetWindowLongPtrW(h, 0, (uintptr_t)t);
        return 0;
    }
    if (!t) return DefWindowProcW(h, m, w, l);
    if ((m >= 0x1100 && m < 0x1150) || m == 0x2005 || m == 0x2006) return message(h, t, m, w, l);
    switch (m) {
    case 2: remove_branch(h, 0); return 0;
    case 0x82:
        SetWindowLongPtrW(h, 0, 0);
        for (int i = 0; i < t->count; ++i) release(t->items[i].text);
        release(t->items);
        release(t);
        return 0;
    case 5: scroll(h, t, t->top); refresh(h, t); return 0;
    case 7: case 8: refresh(h, t); tell_plain(h, m == 7 ? NM_SETFOCUS : NM_KILLFOCUS); return 0;
    case 0x0a: refresh(h, t); return 0;
    case 0x0b: t->frozen = !w; refresh(h, t); return 0;
    case 0x0f: case 0x318: {
        uintptr_t paint[32], dc = w ? w : BeginPaint(h, paint);
        if (dc) draw(h, dc, t);
        if (dc && !w) EndPaint(h, paint);
        return 0;
    }
    case 0x14: return 1;
    case 0x30: t->font = w; measure(t); refresh(h, t); return 0;
    case 0x31: return t->font;
    case 0x87: return 0x81; // DLGC_WANTARROWS | DLGC_WANTCHARS
    case 0x100: key(h, t, (u32)w); return 0;
    case 0x201: case 0x203: case 0x204: press(h, t, m, l); return 0;
    case 0x20a: scroll(h, t, t->top - (int16_t)(w >> 16) / 40); refresh(h, t); return 0;
    }
    return DefWindowProcW(h, m, w, l);
}
