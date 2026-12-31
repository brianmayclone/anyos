// SPDX-License-Identifier: MIT
// ReBarWindow32: rows of bands. Each band has a grip, a title and one child
// window, usually a tool bar. The user moves the borders between bands.
// Vertical bars (CCS_VERT) are drawn as horizontal ones.
#include "bar_place.h"
#include "rebar.h"
uintptr_t __stdcall SetParent(uintptr_t, uintptr_t);
uintptr_t __stdcall LoadCursorW(uintptr_t, const u16 *);
uintptr_t __stdcall SetCursor(uintptr_t);
int __stdcall GetCursorPos(int *);
int __stdcall ScreenToClient(uintptr_t, int *);

enum { MOST_BANDS = 64, GRIP = 8, GAP = 2, CHEVRON = 12 };
enum { RBS_VARHEIGHT = 0x200, RBS_BANDBORDERS = 0x400, RBS_FIXEDORDER = 0x800 };
enum { RBBS_BREAK = 1, RBBS_FIXEDSIZE = 2, RBBS_CHILDEDGE = 4, RBBS_HIDDEN = 8, RBBS_VARIABLEHEIGHT = 0x40,
       RBBS_GRIPPERALWAYS = 0x80, RBBS_NOGRIPPER = 0x100, RBBS_USECHEVRON = 0x200, RBBS_HIDETITLE = 0x400 };
enum { RBBIM_STYLE = 1, RBBIM_COLORS = 2, RBBIM_TEXT = 4, RBBIM_IMAGE = 8, RBBIM_CHILD = 16, RBBIM_CHILDSIZE = 32,
       RBBIM_SIZE = 64, RBBIM_BACKGROUND = 128, RBBIM_ID = 256, RBBIM_IDEALSIZE = 512, RBBIM_LPARAM = 1024,
       RBBIM_HEADERSIZE = 2048, RBBIM_CHEVRONLOCATION = 4096, RBBIM_CHEVRONSTATE = 8192 };
enum { RBN_HEIGHTCHANGE = -831, RBN_LAYOUTCHANGED = -833, RBN_DELETINGBAND = -835, RBN_DELETEDBAND = -836,
       RBN_CHILDSIZE = -839, RBN_CHEVRONPUSHED = -841 };
enum { RBHT_NOWHERE = 1, RBHT_CAPTION = 2, RBHT_CLIENT = 3, RBHT_GRABBER = 4, RBHT_CHEVRON = 8 };

typedef struct {
    u32 size, mask, style, fore, back;
    void *text;
    u32 capacity;
    int image;
    uintptr_t child;
    int least_width, least_height, width;
    uintptr_t bitmap;
    u32 id;
    int height, most_height, step, ideal; // since version 4.71
    uintptr_t data;
    int header;
    int chevron[4]; // since Vista
    u32 chevron_state;
} BandInfo; // REBARBANDINFO
typedef struct {
    BandInfo info; // text is a copy of our own
    int rect[4], row, shown;
} Band;
typedef struct {
    Band *bands;
    int count, height, rows, placing, frozen;
    int tracked, start_x, start_width; // the band before the grip that moves, plus one
    uintptr_t font, images;
    u32 fore, back, extended;
} Rebar;
typedef struct { NoticeHeader header; u32 mask, band, style, id; uintptr_t data; } BandNotice; // NMREBAR
typedef struct { NoticeHeader header; u32 band, id; int child[4], whole[4]; } ChildNotice;     // NMREBARCHILDSIZE
typedef struct { NoticeHeader header; u32 band, style, id; uintptr_t data; int rect[4]; uintptr_t more; } ChevronNotice;

enum { OWN_COLOR = (int)0xff000000 }; // CLR_DEFAULT
static u32 color(u32 wanted, int standard) { return wanted == (u32)OWN_COLOR ? GetSysColor(standard) : wanted; }
static int has_grip(const Rebar *r, const Band *b) {
    if (b->info.style & RBBS_NOGRIPPER) return 0;
    return b->info.style & RBBS_GRIPPERALWAYS || (r->count > 1 && !(b->info.style & RBBS_FIXEDSIZE));
}
static int title_width(const Rebar *r, const Band *b) {
    if (b->info.style & RBBS_HIDETITLE) return 0;
    int width = 0, image_x, image_y;
    if (r->images && b->info.mask & RBBIM_IMAGE && b->info.image >= 0 && ImageList_GetIconSize(r->images, &image_x, &image_y))
        width += image_x + GAP;
    const u16 *text = b->info.text;
    if (text && *text) width += text_width(r->font, text, NULL) + 2 * GAP;
    return width;
}
static int header_width(const Rebar *r, const Band *b) {
    if (b->info.mask & RBBIM_HEADERSIZE && b->info.header >= 0) return b->info.header;
    return (has_grip(r, b) ? GRIP : GAP) + title_width(r, b);
}
static int least_width(const Rebar *r, const Band *b) { return header_width(r, b) + b->info.least_width + GAP; }
static int band_height(const Band *b) {
    int height = b->info.child ? b->info.least_height : 0;
    if (b->info.style & RBBS_VARIABLEHEIGHT && b->info.height > height) height = b->info.height;
    return height + (b->info.style & RBBS_CHILDEDGE ? 4 : 0);
}
static int has_chevron(const Band *b, int room) {
    return b->info.style & RBBS_USECHEVRON && b->info.ideal > room;
}
static void child_area(const Rebar *r, const Band *b, int *area) {
    area[0] = b->rect[0] + header_width(r, b), area[2] = b->rect[2] - GAP;
    if (has_chevron(b, area[2] - area[0])) area[2] -= CHEVRON;
    if (area[2] < area[0]) area[2] = area[0];
    area[1] = b->rect[1], area[3] = b->rect[3];
}

// Fills the rows from the left. What is left over goes to the last band that
// may grow. RBBS_FIXEDSIZE only keeps the user from moving the border, so a row
// of such bands is filled by its last one. Returns the height of all rows.
static int arrange(Rebar *r, uintptr_t h, int width) {
    const u32 style = style_of(h);
    int y = 0, row = 0, highest = 0;
    for (int i = 0; i < r->count; ++i)
        if (!(r->bands[i].info.style & RBBS_HIDDEN) && band_height(&r->bands[i]) > highest) highest = band_height(&r->bands[i]);
    for (int first = 0; first < r->count;) {
        int next = first, used = 0, height = 0, grows = -1, last = -1, shown = 0;
        for (; next < r->count; ++next) {
            Band *b = &r->bands[next];
            b->shown = !(b->info.style & RBBS_HIDDEN);
            if (!b->shown) continue;
            const int least = least_width(r, b);
            if (shown && (b->info.style & RBBS_BREAK || used + least > width)) break;
            int wanted = b->info.width > least ? b->info.width : least;
            b->rect[2] = wanted, b->row = row; // widths first, places below
            used += least, ++shown, last = next;
            if (!(b->info.style & RBBS_FIXEDSIZE)) grows = next;
            if (band_height(b) > height) height = band_height(b);
        }
        if (!(style & RBS_VARHEIGHT)) height = highest;
        if (!shown) break;
        // Too wide: the last bands give up space first, down to their minimum.
        int total = 0;
        for (int i = first; i < next; ++i) if (r->bands[i].shown) total += r->bands[i].rect[2];
        for (int i = next - 1; i >= first && total > width; --i) {
            Band *b = &r->bands[i];
            if (!b->shown) continue;
            const int spare = b->rect[2] - least_width(r, b), cut = spare < total - width ? spare : total - width;
            b->rect[2] -= cut, total -= cut;
        }
        if (total < width) r->bands[grows < 0 ? last : grows].rect[2] += width - total;
        for (int i = first, x = 0; i < next; ++i) {
            Band *b = &r->bands[i];
            if (!b->shown) continue;
            const int wide = b->rect[2];
            b->rect[0] = x, b->rect[1] = y + GAP, b->rect[2] = x += wide, b->rect[3] = y + GAP + height;
        }
        y += height + 2 * GAP + (style & RBS_BANDBORDERS ? 1 : 0);
        ++row, first = next;
    }
    r->rows = row;
    return y;
}
static void place_children(uintptr_t h, Rebar *r) {
    for (int i = 0; i < r->count; ++i) {
        const Band *b = &r->bands[i];
        if (!b->info.child) continue;
        if (!b->shown) { ShowWindow(b->info.child, 0); continue; }
        ChildNotice n = {.band = (u32)i, .id = b->info.id};
        child_area(r, b, n.child);
        for (int k = 0; k < 4; ++k) n.whole[k] = b->rect[k];
        const int room = n.child[3] - n.child[1], own = b->info.style & RBBS_VARIABLEHEIGHT ? room : b->info.least_height;
        if (own < room) n.child[1] += (room - own) / 2, n.child[3] = n.child[1] + own;
        const uintptr_t child = b->info.child;
        tell(h, RBN_CHILDSIZE, &n);
        if ((Rebar *)GetWindowLongPtrW(h, 0) != r || i >= r->count) return;
        SetWindowPos(child, 0, n.child[0], n.child[1], n.child[2] - n.child[0], n.child[3] - n.child[1], SWP_KEEP | 0x40);
    }
}
static void layout(uintptr_t h, Rebar *r) {
    int frame_x, frame_y;
    if (r->placing || r->frozen) return;
    r->placing = 1;
    const int height = arrange(r, h, bar_width(h, &frame_x, &frame_y)), changed = height != r->height;
    r->height = height;
    place_bar(h, 0, height);
    place_children(h, r);
    if ((Rebar *)GetWindowLongPtrW(h, 0) != r) return;
    r->placing = 0;
    InvalidateRect(h, NULL, 0);
    if (changed) tell_plain(h, RBN_HEIGHTCHANGE);
}

static void read_info(Band *b, const BandInfo *from, int ansi) {
    // Fields after the id came later; `size` says whether they are there.
    const u32 mask = from->mask;
    const int more = from->size > (u32)__builtin_offsetof(BandInfo, height);
    BandInfo *to = &b->info;
    to->mask |= mask;
    if (mask & RBBIM_STYLE) to->style = from->style;
    if (mask & RBBIM_COLORS) to->fore = from->fore, to->back = from->back;
    if (mask & RBBIM_TEXT) release(to->text), to->text = copy_text(from->text, ansi);
    if (mask & RBBIM_IMAGE) to->image = from->image;
    if (mask & RBBIM_CHILD) to->child = from->child;
    if (mask & RBBIM_CHILDSIZE) {
        to->least_width = from->least_width, to->least_height = from->least_height;
        if (more) to->height = from->height, to->most_height = from->most_height, to->step = from->step;
    }
    if (mask & RBBIM_SIZE) to->width = from->width;
    if (mask & RBBIM_BACKGROUND) to->bitmap = from->bitmap;
    if (mask & RBBIM_ID) to->id = from->id;
    if (more && mask & RBBIM_IDEALSIZE) to->ideal = from->ideal;
    if (more && mask & RBBIM_LPARAM) to->data = from->data;
    if (more && mask & RBBIM_HEADERSIZE) to->header = from->header;
}
static int write_info(const Rebar *r, const Band *b, BandInfo *to, int ansi) {
    const BandInfo *from = &b->info;
    const u32 mask = to->mask;
    const int more = to->size > (u32)__builtin_offsetof(BandInfo, height);
    if (mask & RBBIM_STYLE) to->style = from->style;
    if (mask & RBBIM_COLORS) to->fore = from->fore, to->back = from->back;
    if (mask & RBBIM_TEXT) give_text(from->text, to->text, (int)to->capacity, ansi);
    if (mask & RBBIM_IMAGE) to->image = from->image;
    if (mask & RBBIM_CHILD) to->child = from->child;
    if (mask & RBBIM_CHILDSIZE) {
        to->least_width = from->least_width, to->least_height = from->least_height;
        if (more) to->height = from->height, to->most_height = from->most_height, to->step = from->step;
    }
    if (mask & RBBIM_SIZE) to->width = b->shown ? b->rect[2] - b->rect[0] : from->width;
    if (mask & RBBIM_BACKGROUND) to->bitmap = from->bitmap;
    if (mask & RBBIM_ID) to->id = from->id;
    if (more && mask & RBBIM_IDEALSIZE) to->ideal = from->ideal;
    if (more && mask & RBBIM_LPARAM) to->data = from->data;
    if (more && mask & RBBIM_HEADERSIZE) to->header = header_width(r, b);
    return 1;
}
static void adopt(uintptr_t h, Band *b) {
    if (b->info.child && GetParent(b->info.child) != h) SetParent(b->info.child, h);
}
static int insert(uintptr_t h, Rebar *r, int at, const BandInfo *info, int ansi) {
    if (!info || r->count >= MOST_BANDS) return 0;
    Band *bands = allocate((r->count + 1) * sizeof *bands);
    if (!bands) return 0;
    if (at < 0 || at > r->count) at = r->count;
    for (int i = 0; i < r->count; ++i) bands[i + (i >= at)] = r->bands[i];
    release(r->bands);
    r->bands = bands, ++r->count;
    bands[at].info.fore = bands[at].info.back = (u32)OWN_COLOR, bands[at].info.image = -1;
    read_info(&bands[at], info, ansi);
    bands[at].info.mask &= ~(info->mask & RBBIM_HEADERSIZE && info->size <= __builtin_offsetof(BandInfo, height) ? RBBIM_HEADERSIZE : 0);
    adopt(h, &bands[at]);
    layout(h, r);
    return 1;
}
static BandNotice about(const Rebar *r, int i) {
    const BandInfo *b = &r->bands[i].info;
    return (BandNotice){.mask = 7, .band = (u32)i, .style = b->style, .id = b->id, .data = b->data};
}
static int remove(uintptr_t h, Rebar *r, int i) {
    if (i < 0 || i >= r->count) return 0;
    BandNotice n = about(r, i);
    tell(h, RBN_DELETINGBAND, &n);
    if (i >= r->count) return 0;
    if (r->bands[i].info.child) ShowWindow(r->bands[i].info.child, 0);
    release(r->bands[i].info.text);
    for (--r->count; i < r->count; ++i) r->bands[i] = r->bands[i + 1];
    tell(h, RBN_DELETEDBAND, &n);
    layout(h, r);
    return 1;
}
static int move_band(uintptr_t h, Rebar *r, int from, int to) {
    if (from < 0 || to < 0 || from >= r->count || to >= r->count) return 0;
    const Band moved = r->bands[from];
    for (; from < to; ++from) r->bands[from] = r->bands[from + 1];
    for (; from > to; --from) r->bands[from] = r->bands[from - 1];
    r->bands[to] = moved;
    layout(h, r);
    return 1;
}

static int hit_test(const Rebar *r, int x, int y, u32 *flags) {
    *flags = RBHT_NOWHERE;
    for (int i = 0; i < r->count; ++i) {
        const Band *b = &r->bands[i];
        int area[4];
        if (!b->shown || x < b->rect[0] || x >= b->rect[2] || y < b->rect[1] || y >= b->rect[3]) continue;
        child_area(r, b, area);
        *flags = has_grip(r, b) && x < b->rect[0] + GRIP ? RBHT_GRABBER
               : x < area[0] ? RBHT_CAPTION
               : x >= area[2] && area[2] + CHEVRON <= b->rect[2] ? RBHT_CHEVRON : RBHT_CLIENT;
        return i;
    }
    return -1;
}
// The band to the left in the same row, which a grip makes wider or narrower.
static int before(const Rebar *r, int i) {
    for (int k = i - 1; k >= 0 && r->bands[k].row == r->bands[i].row; --k)
        if (r->bands[k].shown) return r->bands[k].info.style & RBBS_FIXEDSIZE ? -1 : k;
    return -1;
}
// Give every band of the row the width it has now, so that only the two at
// the moved border change.
static void keep_widths(Rebar *r, int row) {
    for (int i = 0; i < r->count; ++i)
        if (r->bands[i].shown && r->bands[i].row == row) r->bands[i].info.width = r->bands[i].rect[2] - r->bands[i].rect[0];
}
static void resize(uintptr_t h, Rebar *r, int i, int width) {
    if (i < 0 || i >= r->count) return;
    Band *b = &r->bands[i];
    keep_widths(r, b->row);
    int room = b->info.width; // up to the minimum of all that follow
    for (int k = i + 1; k < r->count && r->bands[k].row == b->row; ++k)
        if (r->bands[k].shown) room += r->bands[k].info.width - least_width(r, &r->bands[k]);
    const int least = least_width(r, b);
    if (width > room) width = room;
    if (width < least) width = least;
    int change = width - b->info.width;
    b->info.width = width;
    for (int k = i + 1; k < r->count && r->bands[k].row == b->row && change; ++k) {
        Band *next = &r->bands[k];
        if (!next->shown || next->info.style & RBBS_FIXEDSIZE) continue;
        const int spare = next->info.width - least_width(r, next), cut = change > spare ? spare : change;
        next->info.width -= cut, change -= cut;
    }
    layout(h, r);
    tell_plain(h, RBN_LAYOUTCHANGED);
}
static void chevron(uintptr_t h, Rebar *r, int i, uintptr_t more) {
    const BandInfo *b = &r->bands[i].info;
    ChevronNotice n = {.band = (u32)i, .style = b->style, .id = b->id, .data = b->data, .more = more};
    int area[4];
    child_area(r, &r->bands[i], area);
    n.rect[0] = area[2], n.rect[1] = area[1], n.rect[2] = area[2] + CHEVRON, n.rect[3] = area[3];
    tell(h, RBN_CHEVRONPUSHED, &n);
}
static void pointer(uintptr_t h, Rebar *r, u32 m, uintptr_t l) {
    const int x = (int16_t)l, y = (int16_t)(l >> 16);
    u32 flags;
    if (m == 0x200) {
        if (r->tracked) resize(h, r, r->tracked - 1, r->start_width + x - r->start_x);
        return;
    }
    if (m == 0x202) {
        if (r->tracked && GetCapture() == h) ReleaseCapture();
        r->tracked = 0;
        return;
    }
    const int i = hit_test(r, x, y, &flags);
    if (i < 0) return;
    if (flags == RBHT_CHEVRON) { chevron(h, r, i, 0); return; }
    if (flags != RBHT_GRABBER) return;
    const int left = before(r, i);
    if (m == 0x203) { // as wide as the program finds best
        if (r->bands[i].info.ideal) resize(h, r, i, r->bands[i].info.ideal + header_width(r, &r->bands[i]) + GAP);
        return;
    }
    if (left < 0) return;
    r->tracked = left + 1, r->start_x = x;
    r->start_width = r->bands[left].rect[2] - r->bands[left].rect[0];
    SetCapture(h);
}

static void paint(uintptr_t h, const Rebar *r, uintptr_t target) {
    Sheet sheet;
    if (!open_sheet(&sheet, h, target, r->font)) return;
    const u32 line = GetSysColor(COLOR_LINE);
    box(sheet.dc, 0, 0, sheet.width, sheet.height, color(r->back, COLOR_FACE));
    for (int i = 0; i < r->count; ++i) {
        const Band *b = &r->bands[i];
        if (!b->shown) continue;
        const int top = b->rect[1], bottom = b->rect[3];
        int area[4], x = b->rect[0] + GAP;
        child_area(r, b, area);
        if (b->info.back != (u32)OWN_COLOR) box(sheet.dc, b->rect[0], top - GAP, b->rect[2] - b->rect[0], bottom - top + 2 * GAP, b->info.back);
        if (has_grip(r, b)) {
            for (int y = top + 3; y + 2 <= bottom - 2; y += 4) box(sheet.dc, x + 1, y, 2, 2, line);
            x = b->rect[0] + GRIP;
        }
        if (!(b->info.style & RBBS_HIDETITLE)) {
            int wide, high;
            if (r->images && b->info.mask & RBBIM_IMAGE && b->info.image >= 0 && ImageList_GetIconSize(r->images, &wide, &high)) {
                ImageList_Draw(r->images, b->info.image, sheet.dc, x, (top + bottom - high) / 2, 1);
                x += wide + GAP;
            }
            int text[] = {x + GAP, top, area[0], bottom};
            SetBkMode(sheet.dc, 1);
            SetTextColor(sheet.dc, b->info.fore != (u32)OWN_COLOR ? b->info.fore : color(r->fore, COLOR_TEXT));
            if (b->info.text && *(const u16 *)b->info.text) DrawTextW(sheet.dc, b->info.text, -1, text, DRAW_LINE);
        }
        if (area[2] + CHEVRON <= b->rect[2]) {
            int text[] = {area[2], top, area[2] + CHEVRON, bottom};
            SetBkMode(sheet.dc, 1);
            SetTextColor(sheet.dc, color(r->fore, COLOR_TEXT));
            DrawTextW(sheet.dc, L"\x00bb", 1, text, 0x25 | 0x800); // »
        }
        if (style_of(h) & RBS_BANDBORDERS && !b->rect[0]) box(sheet.dc, 0, bottom + GAP, sheet.width, 1, line);
    }
    close_sheet(&sheet);
}

static uintptr_t command(uintptr_t h, Rebar *r, u32 m, uintptr_t w, uintptr_t l) {
    const int i = (int)w;
    const int valid = i >= 0 && i < r->count;
    Band *b = valid ? &r->bands[i] : NULL;
    switch (m) {
    case 0x401: case 0x40a: return insert(h, r, i, (const BandInfo *)l, m == 0x401);
    case 0x402: return remove(h, r, i);
    case 0x403: // RB_GETBARINFO
        if (!l) return 0;
        *(uintptr_t *)(l + 8) = r->images;
        return 1;
    case 0x404:
        if (!l) return 0;
        if (((const u32 *)l)[1] & 1) r->images = *(const uintptr_t *)(l + 8);
        layout(h, r);
        return 1;
    case 0x406: case 0x40b:
        if (!b || !l) return 0;
        read_info(b, (const BandInfo *)l, m == 0x406);
        if (((const BandInfo *)l)->mask & RBBIM_CHILD) adopt(h, b);
        layout(h, r);
        return 1;
    case 0x408: { // RB_HITTEST
        struct { int x, y; u32 flags; int band; } *hit = (void *)l;
        if (!hit) return UINTPTR_MAX;
        hit->band = hit_test(r, hit->x, hit->y, &hit->flags);
        return (uintptr_t)(intptr_t)hit->band;
    }
    case 0x409: // RB_GETRECT
        if (!b || !l) return 0;
        for (int k = 0; k < 4; ++k) ((int *)l)[k] = b->rect[k];
        return 1;
    case 0x40c: return (uintptr_t)r->count;
    case 0x40d: return (uintptr_t)r->rows;
    case 0x40e: return b ? (uintptr_t)(b->rect[3] - b->rect[1] + 2 * GAP) : 0;
    case 0x410: // RB_IDTOINDEX
        for (int k = 0; k < r->count; ++k) if (r->bands[k].info.id == (u32)w) return (uintptr_t)k;
        return UINTPTR_MAX;
    case 0x413: case 0x415: { // RB_SETBKCOLOR, RB_SETTEXTCOLOR
        u32 *value = m == 0x413 ? &r->back : &r->fore;
        const u32 old = *value;
        *value = (u32)l;
        InvalidateRect(h, NULL, 0);
        return old;
    }
    case 0x414: return r->back;
    case 0x416: return r->fore;
    case 0x417: layout(h, r); return 1; // RB_SIZETORECT: the height follows from the bands
    case 0x41b: return (uintptr_t)r->height;
    case 0x41c: case 0x41d: return b && l ? (uintptr_t)write_info(r, b, (BandInfo *)l, m == 0x41d) : 0;
    case 0x41e: resize(h, r, i, 0); return 0;
    case 0x41f: if (b) resize(h, r, i, l && b->info.ideal ? b->info.ideal + header_width(r, b) + GAP : 32767); return 0;
    case 0x422: // RB_GETBANDBORDERS
        if (!b || !l) return 0;
        ((int *)l)[0] = header_width(r, b), ((int *)l)[1] = GAP, ((int *)l)[2] = GAP, ((int *)l)[3] = GAP;
        return 0;
    case 0x423:
        if (!b) return 0;
        b->info.style = l ? b->info.style & ~RBBS_HIDDEN : b->info.style | RBBS_HIDDEN;
        layout(h, r);
        return 1;
    case 0x427: return move_band(h, r, i, (int)l);
    case 0x428: if (l) for (int k = 0; k < 4; ++k) ((int *)l)[k] = 0; return 0; // RB_GETBANDMARGINS
    case 0x429: { const u32 old = r->extended; r->extended = w ? (old & ~(u32)w) | ((u32)l & (u32)w) : (u32)l; return old; }
    case 0x42a: return r->extended;
    case 0x42b: if (b) chevron(h, r, i, l); return 0; // RB_PUSHCHEVRON
    case 0x42c: if (!b) return 0; resize(h, r, i, (int)l); return 1;
    }
    return DefWindowProcW(h, m, w, l);
}

uintptr_t __stdcall wxe_rebar_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    Rebar *r = (Rebar *)GetWindowLongPtrW(h, 0);
    if (m == 1) {
        if (!r && !(r = allocate(sizeof *r))) return UINTPTR_MAX;
        r->fore = r->back = (u32)OWN_COLOR;
        SetWindowLongPtrW(h, 0, (uintptr_t)r);
        layout(h, r);
        return 0;
    }
    if (!r) return DefWindowProcW(h, m, w, l);
    if (m >= 0x401 && m <= 0x42c) return command(h, r, m, w, l);
    switch (m) {
    case 0x82:
        SetWindowLongPtrW(h, 0, 0);
        for (int i = 0; i < r->count; ++i) release(r->bands[i].info.text);
        release(r->bands), release(r);
        return 0;
    case 5: layout(h, r); return 0;
    case 0x0b: r->frozen = !w; if (w) layout(h, r); return 0;
    case 0x0f: {
        uint8_t ps[80];
        const uintptr_t dc = w ? w : BeginPaint(h, ps);
        if (dc) paint(h, r, dc);
        if (!w) EndPaint(h, ps);
        return 0;
    }
    case 0x318: paint(h, r, w); return 0;
    case 0x14: return 1;
    case 0x20: { // WM_SETCURSOR
        int at[2];
        u32 flags;
        if (w != h || !GetCursorPos(at) || !ScreenToClient(h, at)) break;
        const int i = hit_test(r, at[0], at[1], &flags);
        if (i < 0 || flags != RBHT_GRABBER || before(r, i) < 0) break;
        SetCursor(LoadCursorW(0, (const u16 *)32644)); // IDC_SIZEWE
        return 1;
    }
    case 0x30: r->font = w; layout(h, r); return 0;
    case 0x31: return r->font;
    case 0x200: case 0x201: case 0x202: case 0x203: pointer(h, r, m, l); return 0;
    case 0x215: r->tracked = 0; return 0;
    // What the children say is meant for the program.
    case 0x111: case 0x4e: case 0x2b: case 0x2c: case 0x2d: case 0x39: case 0x2e: case 0x2f:
        return SendMessageW(GetParent(h), m, w, l);
    }
    return DefWindowProcW(h, m, w, l);
}
