// SPDX-License-Identifier: MIT
// ToolbarWindow32: buttons with pictures and texts in one or more rows. The
// program owns its image lists, texts are copied.
#include "bar_place.h"
#include "list_toolbar_metrics.h"
#include "std_images.h"
#include "tool_bar.h"
int __stdcall TrackMouseEvent(void *);
int __stdcall IsWindowEnabled(uintptr_t);
int __stdcall ImageList_AddMasked(uintptr_t, uintptr_t, u32);
uintptr_t __stdcall ImageList_Create(int, int, u32, int, int);
int __stdcall ImageList_Destroy(uintptr_t);
int __stdcall ImageList_GetImageCount(uintptr_t);
uintptr_t __stdcall LoadBitmapW(uintptr_t, const u16 *);
int __stdcall LoadStringW(uintptr_t, u32, u16 *, int);
int __stdcall wxe_draw_faded(uintptr_t list, int index, uintptr_t dc, int x, int y);

enum { MOST_BUTTONS = 512, SEPARATOR = 8, ARROW = 13, PAD_X = 7, PAD_Y = 6, MOST_LISTS = 8 };
enum { TBSTYLE_TOOLTIPS = 0x100, TBSTYLE_WRAPABLE = 0x200, TBSTYLE_LIST = 0x1000, TBSTYLE_CUSTOMERASE = 0x2000 };
enum { EX_ARROWS = 1, EX_MIXED = 8, EX_HIDECLIPPED = 16 };
enum { IS_SEP = 1, IS_CHECK = 2, IS_GROUP = 4, IS_DROPDOWN = 8, IS_AUTOSIZE = 16, IS_SHOWTEXT = 64, IS_WHOLEDROPDOWN = 128 };
enum { CHECKED = 1, PRESSED = 2, ENABLED = 4, HIDDEN = 8, UNDECIDED = 16, WRAP = 32, MARKED = 128 };
enum { TBN_BEGINDRAG = -701, TBN_DROPDOWN = -710, TBN_HOTITEMCHANGE = -713, TBN_GETINFOTIPA = -718, TBN_GETINFOTIPW = -719,
       TTN_NEEDTEXTA = -520, TTN_NEEDTEXTW = -530, NM_TOOLTIPSCREATED = -19 };
enum { CDDS_PREPAINT = 1, CDDS_POSTPAINT = 2, CDDS_ITEMPREPAINT = 0x10001, CDDS_ITEMPOSTPAINT = 0x10002 };
enum { CDRF_SKIPDEFAULT = 4, CDRF_NOTIFYPOSTPAINT = 16, CDRF_NOTIFYITEMDRAW = 32, TBCDRF_NOEDGES = 0x10000,
       TBCDRF_NOBACKGROUND = 0x400000, TBCDRF_USECDCOLORS = 0x800000 };
enum { TIP_WIDTH = 260 };

typedef struct {
    int image, command;
    uint8_t state, style, reserved[sizeof(uintptr_t) == 8 ? 6 : 2];
    uintptr_t data, text;
} Record; // TBBUTTON
_Static_assert(sizeof(Record) == (sizeof(uintptr_t) == 8 ? 32 : 20), "TBBUTTON");
typedef struct {
    Record is;
    u16 *text;
    int width; // set by the program, else 0
    int rect[4];
} Button;
typedef struct {
    Button *buttons;
    int count, room;
    u16 **strings; // TB_ADDSTRING
    int string_count;
    uintptr_t lists[4][MOST_LISTS], owned; // normal, hot, disabled, pressed
    int own_images;                        // so many are in `owned`
    int image_x, image_y, pad_x, pad_y;
    int wanted_x, wanted_y;  // TB_SETBUTTONSIZE
    int cell_x, cell_y;      // what follows from everything
    int least_x, most_x;     // TB_SETBUTTONWIDTH
    int text_rows, indent, gap, rows, line;
    int hot, pressed, on_arrow, tracking, placing, frozen, ansi, anchored;
    u32 extended;
    ControlScale scale;
    uintptr_t font, tips, owner;
} Bar;
typedef struct { NoticeHeader header; int item; Record button; int length; u16 *text; int rect[4]; } BarNotice; // NMTOOLBAR
typedef struct { NoticeHeader header; int before, now; u32 flags; } HotNotice;                                 // NMTBHOTITEM
typedef struct { NoticeHeader header; void *text; int capacity, item; uintptr_t data; } TipNotice;             // NMTBGETINFOTIP
typedef struct { NoticeHeader header; void *text; u16 own[80]; uintptr_t module; u32 flags; uintptr_t data; } NeedText;
typedef struct { NoticeHeader header; uintptr_t item, data; int x, y; intptr_t hit; } MouseNotice;             // NMMOUSE
typedef struct {
    NoticeHeader header;
    u32 stage;
    uintptr_t dc;
    int rect[4];
    uintptr_t item;
    u32 state;
    uintptr_t data, dither, lines, pen; // then NMTBCUSTOMDRAW
    u32 text, mark, lit_text, face, lit, hot;
    int text_rect[4], mode, lit_mode, gap;
} DrawNotice;
typedef struct {
    u32 size, mask;
    int command, image;
    uint8_t state, style;
    uint16_t width;
    uintptr_t data;
    void *text;
    int capacity;
} ButtonInfo; // TBBUTTONINFO
enum { BY_INDEX = (int)0x80000000 };

static Bar *bar_of(uintptr_t h) { return (Bar *)GetWindowLongPtrW(h, 0); }
static uintptr_t notify(uintptr_t h, const Bar *t, int code, void *notice) {
    NoticeHeader *header = notice;
    *header = (NoticeHeader){h, GetWindowLongPtrW(h, -12), code};
    return SendMessageW(t->owner ? t->owner : GetParent(h), 0x4e, header->id, (uintptr_t)notice);
}
static int find(const Bar *t, int command) {
    for (int i = 0; i < t->count; ++i)
        if (t->buttons[i].is.command == command) return i;
    return -1;
}
static Button *button_at(const Bar *t, intptr_t i) { return i >= 0 && i < t->count ? &t->buttons[i] : NULL; }
static int shows_text(uintptr_t h, const Bar *t, const Button *b) {
    if (b->is.style & IS_SEP || !b->text || !*b->text || !t->text_rows) return 0;
    if (t->extended & EX_MIXED && style_of(h) & TBSTYLE_LIST) return b->is.style & IS_SHOWTEXT;
    return 1;
}
static int arrow_width(const Bar *t, const Button *b) {
    if (b->is.style & IS_SEP) return 0;
    return b->is.style & IS_WHOLEDROPDOWN || (b->is.style & IS_DROPDOWN && t->extended & EX_ARROWS) ? control_px(t->scale, ARROW) : 0;
}
static int has_image(const Button *b) { return b->is.image != -2; }

static int natural_width(uintptr_t h, const Bar *t, const Button *b) {
    const int beside = style_of(h) & TBSTYLE_LIST, text = shows_text(h, t, b) ? text_width(control_font(t->scale, t->font), b->text, NULL) : 0;
    const int image = t->image_x + t->pad_x;
    if (!text) return image;
    if (beside) return (has_image(b) ? image + t->gap : t->pad_x) + text + t->pad_x;
    return text + t->pad_x > image ? text + t->pad_x : image;
}
// Places all buttons for a window of this width. Returns the height of the rows.
static int arrange(uintptr_t h, Bar *t, int width) {
    const u32 style = style_of(h);
    int texts = 0, widest = 0, x = t->indent, y = 0;
    for (int i = 0; i < t->count; ++i) {
        const Button *b = &t->buttons[i];
        if (b->is.style & IS_SEP || b->is.state & HIDDEN) continue;
        texts |= shows_text(h, t, b);
        if (!(b->is.style & IS_AUTOSIZE) && !b->width) {
            const int natural = natural_width(h, t, b);
            if (natural > widest) widest = natural;
        }
    }
    // A size that the program has chosen counts, unless a text needs more.
    t->cell_x = t->wanted_x && !texts ? t->wanted_x : widest > t->wanted_x ? widest : t->wanted_x;
    if (!t->cell_x) t->cell_x = t->image_x + t->pad_x;
    if (t->most_x && t->cell_x > t->most_x) t->cell_x = t->most_x;
    if (t->cell_x < t->least_x) t->cell_x = t->least_x;
    int high = t->image_y + t->pad_y;
    if (texts && style & TBSTYLE_LIST) high = (t->image_y > t->line ? t->image_y : t->line) + t->pad_y;
    else if (texts) high += t->line * t->text_rows;
    t->cell_y = t->wanted_y > high || (t->wanted_y && !texts) ? t->wanted_y : high;
    t->rows = 1;
    for (int i = 0, begins = 1; i < t->count; ++i) {
        Button *b = &t->buttons[i];
        int wide = b->is.state & HIDDEN ? 0
                 : b->is.style & IS_SEP ? (b->width ? b->width : b->is.image > 0 && b->is.image <= 1024 ? b->is.image : control_px(t->scale, SEPARATOR))
                 : (b->width ? b->width : b->is.style & IS_AUTOSIZE ? natural_width(h, t, b) : t->cell_x) + arrow_width(t, b);
        if (style & TBSTYLE_WRAPABLE && !begins && x + wide > width && !(b->is.style & IS_SEP))
            x = t->indent, y += t->cell_y, ++t->rows;
        b->rect[0] = x, b->rect[1] = y, b->rect[2] = x += wide, b->rect[3] = y + t->cell_y;
        begins = 0;
        if (b->is.state & WRAP && i + 1 < t->count) x = t->indent, y += t->cell_y, ++t->rows, begins = 1;
    }
    return y + t->cell_y;
}
static void refresh(uintptr_t h, Bar *t) {
    int r[4] = {0};
    if (t->frozen) return;
    GetClientRect(h, r);
    arrange(h, t, r[2]);
    InvalidateRect(h, NULL, 0);
}
static void autosize(uintptr_t h, Bar *t) {
    int frame_x, frame_y;
    if (t->placing || t->frozen) return;
    t->placing = 1;
    const int height = arrange(h, t, bar_width(h, &frame_x, &frame_y));
    place_bar(h, 0, height + (style_of(h) & CCS_NODIVIDER ? 0 : 2));
    t->placing = 0;
    refresh(h, t);
}
static void extent(const Bar *t, int *size) {
    size[0] = 0, size[1] = t->rows * t->cell_y;
    for (int i = 0; i < t->count; ++i)
        if (t->buttons[i].rect[2] > size[0]) size[0] = t->buttons[i].rect[2];
}
static int is_clipped(uintptr_t h, const Bar *t, const Button *b) {
    int r[4] = {0};
    if (!(t->extended & EX_HIDECLIPPED)) return 0;
    GetClientRect(h, r);
    return b->rect[2] > r[2] || b->rect[3] > r[3] + 2;
}
// Index, or the number of the next button less a hundred in between, as TB_HITTEST says.
static int hit_test(uintptr_t h, const Bar *t, int x, int y) {
    for (int i = 0; i < t->count; ++i) {
        const Button *b = &t->buttons[i];
        if (x < b->rect[0] || x >= b->rect[2] || y < b->rect[1] || y >= b->rect[3] || is_clipped(h, t, b)) continue;
        return b->is.style & IS_SEP ? -(i ? i : 1) : i;
    }
    return -t->count - 1;
}

static u16 *given_text(const Bar *t, uintptr_t text, int ansi) {
    if (text == UINTPTR_MAX) return NULL;
    if (text < 0x10000) return text < (uintptr_t)t->string_count ? copy_text(t->strings[text], 0) : NULL;
    return copy_text((const void *)text, ansi);
}
static int insert(uintptr_t h, Bar *t, int at, const Record *from, int count, int ansi) {
    if (!from || count < 0 || count > MOST_BUTTONS - t->count) return 0;
    if (at < 0 || at > t->count) at = t->count;
    if (t->count + count > t->room) {
        const int room = t->count + count + 16;
        Button *more = allocate(room * sizeof *more);
        if (!more) return 0;
        for (int i = 0; i < t->count; ++i) more[i] = t->buttons[i];
        release(t->buttons);
        t->buttons = more, t->room = room;
    }
    for (int i = t->count - 1; i >= at; --i) t->buttons[i + count] = t->buttons[i];
    for (int i = 0; i < count; ++i) {
        t->buttons[at + i] = (Button){.is = from[i]};
        t->buttons[at + i].text = from[i].style & IS_SEP ? NULL : given_text(t, from[i].text, ansi);
    }
    t->count += count, t->hot = t->pressed = -1;
    refresh(h, t);
    return 1;
}
static int remove(uintptr_t h, Bar *t, int at) {
    if (!button_at(t, at)) return 0;
    release(t->buttons[at].text);
    for (--t->count; at < t->count; ++at) t->buttons[at] = t->buttons[at + 1];
    t->hot = t->pressed = -1;
    refresh(h, t);
    return 1;
}
static int add_strings(Bar *t, uintptr_t module, uintptr_t source, int ansi) {
    const int first = t->string_count;
    u16 whole[TEXT_LIMIT];
    const uint8_t *bytes = (const uint8_t *)source;
    int length = 0;
    if (module) { // one resource, its first character separates the texts
        length = LoadStringW(module, (u32)source, whole, TEXT_LIMIT - 1);
        if (length <= 1) return -1;
        const u16 separator = whole[0];
        for (int i = 1; i < length; ++i) whole[i - 1] = whole[i] == separator ? 0 : whole[i];
        whole[length - 1] = 0;
        bytes = (const uint8_t *)whole, ansi = 0;
    }
    if (!bytes) return -1;
    for (int used = 0;;) {
        int n = 0;
        while (ansi ? bytes[n] : ((const u16 *)bytes)[n]) ++n;
        if (!n || (module && used >= length - 1)) break;
        u16 **more = allocate((t->string_count + 1) * sizeof *more), *text = copy_text(bytes, ansi);
        if (!more || !text) { release(more), release(text); return -1; }
        for (int i = 0; i < t->string_count; ++i) more[i] = t->strings[i];
        release(t->strings);
        t->strings = more, more[t->string_count++] = text;
        bytes += (n + 1) * (ansi ? 1 : 2), used += n + 1;
    }
    return first;
}

static void measure_images(Bar *t, uintptr_t list) {
    int x, y;
    if (list && ImageList_GetIconSize(list, &x, &y)) t->image_x = x, t->image_y = y;
}
// Pictures of a bitmap, or the standard ones. Returns the number of the first.
static int add_pictures(uintptr_t h, Bar *t, int count, uintptr_t module, uintptr_t source) {
    const int standard = module == UINTPTR_MAX;
    int size = 0, images = 0, first = t->own_images;
    uintptr_t from = 0;
    if (standard) {
        from = wxe_standard_images((u32)source, GetSysColor(COLOR_TEXT), &size, &images);
        if (!from) return -1;
        if (!t->owned && !t->lists[0][0]) {
            t->owned = t->lists[0][0] = from, t->own_images = images;
            measure_images(t, from);
            refresh(h, t);
            return 0;
        }
        ImageList_Destroy(from); // a second set would need another size
        return -1;
    }
    const uintptr_t bitmap = module ? LoadBitmapW(module, (const u16 *)source) : source;
    if (!bitmap) return -1;
    if (!t->owned) t->owned = ImageList_Create(t->image_x, t->image_y, 0x21, count > 0 ? count : 1, 8);
    const int start = t->owned ? ImageList_AddMasked(t->owned, bitmap, 0xff000000u) : -1; // color of the first pixel
    if (module) DeleteObject(bitmap);
    if (start < 0) return -1;
    if (!t->lists[0][0]) t->lists[0][0] = t->owned;
    t->own_images = ImageList_GetImageCount(t->owned);
    refresh(h, t);
    return first;
}

static void draw_image(uintptr_t h, const Bar *t, const Button *b, int index, uintptr_t dc, int x, int y) {
    int image = b->is.image;
    if (image == -1) { // I_IMAGECALLBACK
        struct { NoticeHeader header; u32 mask; int command; uintptr_t data; int image; void *text; int capacity; } ask =
            {.mask = 1, .command = b->is.command, .data = b->is.data, .image = -2};
        notify(h, t, t->ansi ? -716 : -717, &ask); // TBN_GETDISPINFO
        image = ask.image;
    }
    if (image < 0) return;
    const int which = image >> 16 & (MOST_LISTS - 1), number = image & 0xffff;
    const int state = !(b->is.state & ENABLED) ? 2 : index == t->pressed ? 3 : index == t->hot ? 1 : 0;
    const uintptr_t special = t->lists[state][which], normal = t->lists[0][which];
    if (special) ImageList_Draw(special, number, dc, x, y, 1);
    else if (state == 2) wxe_draw_faded(normal, number, dc, x, y);
    else if (normal) ImageList_Draw(normal, number, dc, x, y, 1);
}
static void draw_arrow(uintptr_t dc, int x, int y, u32 color) {
    for (int i = 0; i < 4; ++i) box(dc, x + i, y + i, 7 - 2 * i, 1, color);
}
static void draw_button(uintptr_t h, const Bar *t, int index, uintptr_t dc, u32 stage_result) {
    const Button *b = &t->buttons[index];
    const int *r = b->rect, width = r[2] - r[0], arrow = arrow_width(t, b);
    if (width <= 0 || is_clipped(h, t, b)) return;
    if (b->is.style & IS_SEP) {
        if (b->is.image != 0 || width >= 4) box(dc, r[0] + width / 2, r[1] + 4, 1, r[3] - r[1] - 8, GetSysColor(COLOR_LINE));
        return;
    }
    const int enabled = b->is.state & ENABLED && IsWindowEnabled(h);
    const int down = index == t->pressed || b->is.state & PRESSED, on = b->is.state & (CHECKED | UNDECIDED | MARKED);
    DrawNotice n = {.dc = dc, .rect = {r[0], r[1], r[2], r[3]}, .item = (uintptr_t)(intptr_t)b->is.command, .data = b->is.data,
                    .text = enabled ? GetSysColor(COLOR_TEXT) : GetSysColor(17), .face = GetSysColor(COLOR_FACE),
                    .hot = 0xfbeddc, .mode = 1, .gap = t->gap, .text_rect = {0, 0, width, r[3] - r[1]}};
    n.state = (enabled ? 0 : 4) | (down ? 1 : 0) | (b->is.state & CHECKED ? 8 : 0) | (index == t->hot ? 0x40 : 0);
    u32 answer = 0;
    if (stage_result & CDRF_NOTIFYITEMDRAW) {
        n.stage = CDDS_ITEMPREPAINT;
        answer = (u32)notify(h, t, NM_CUSTOMDRAW, &n);
        if (answer & CDRF_SKIPDEFAULT || bar_of(h) != t || index >= t->count) return;
    }
    if (!(answer & (TBCDRF_NOBACKGROUND | TBCDRF_NOEDGES)) && enabled && (down || on || index == t->hot)) {
        const u32 fill = down ? 0xf0cfa8 : on ? 0xf9dcbe : n.hot; // COLORREF, light blues
        box(dc, r[0] + 1, r[1] + 1, width - 2, r[3] - r[1] - 2, fill);
        if (arrow && b->is.style & IS_DROPDOWN) box(dc, r[2] - arrow, r[1] + 3, 1, r[3] - r[1] - 6, GetSysColor(COLOR_LINE));
    }
    const int text = shows_text(h, t, b), beside = style_of(h) & TBSTYLE_LIST, body = width - arrow;
    int x = r[0] + (body - t->image_x) / 2, y = r[1] + (r[3] - r[1] - t->image_y - (text && !beside ? t->line * t->text_rows : 0)) / 2;
    if (text && beside) x = r[0] + t->pad_x / 2 + 1;
    draw_image(h, t, b, index, dc, x, y);
    if (bar_of(h) != t || index >= t->count) return;
    SetBkMode(dc, 1);
    SetTextColor(dc, n.text);
    if (text) {
        int area[] = {r[0] + 2, y + t->image_y + 1, r[0] + body - 2, r[3]};
        if (beside) area[0] = has_image(b) ? x + t->image_x + t->gap : r[0] + t->pad_x, area[1] = r[1];
        const u32 how = b->is.style & 0x20 ? 0x800 : 0; // BTNS_NOPREFIX
        DrawTextW(dc, b->text, -1, area, beside ? 0x24 | 0x8000 | how : t->text_rows > 1 ? 0x11 | how : 0x21 | 0x8000 | how);
    }
    if (arrow) draw_arrow(dc, r[2] - arrow + (arrow - 7) / 2, (r[1] + r[3]) / 2 - 2, n.text);
    if (answer & CDRF_NOTIFYPOSTPAINT) n.stage = CDDS_ITEMPOSTPAINT, notify(h, t, NM_CUSTOMDRAW, &n);
}
static void paint(uintptr_t h, Bar *t, uintptr_t target) {
    Sheet sheet;
    if (!open_sheet(&sheet, h, target, control_font(t->scale, t->font))) return;
    uintptr_t pending = 0;
    ControlScale *scale = &t->scale;
    const int outer = begin_control_paint(scale, &pending);
    box(sheet.dc, 0, 0, sheet.width, sheet.height, GetSysColor(COLOR_FACE));
    DrawNotice n = {.stage = CDDS_PREPAINT, .dc = sheet.dc, .rect = {0, 0, sheet.width, sheet.height}};
    const u32 answer = (u32)notify(h, t, NM_CUSTOMDRAW, &n);
    if (bar_of(h) == t && !(answer & CDRF_SKIPDEFAULT)) {
        for (int i = 0; bar_of(h) == t && i < t->count; ++i) draw_button(h, t, i, sheet.dc, answer);
        n.stage = CDDS_POSTPAINT;
        if (answer & CDRF_NOTIFYPOSTPAINT && bar_of(h) == t) notify(h, t, NM_CUSTOMDRAW, &n);
    }
    close_sheet(&sheet);
    if (outer) finish_control_paint(pending ? NULL : scale, pending);
}

// The tip is the one of the whole bar. It gets the text of the button under
// the pointer.
static void show_tip(uintptr_t h, Bar *t) {
    u16 text[TIP_WIDTH] = {0};
    if (!t->tips) return;
    const Button *b = button_at(t, t->hot);
    if (b) {
        const int command = b->is.command;
        TipNotice info = {.text = text, .capacity = TIP_WIDTH, .item = command, .data = b->is.data};
        if (b->text && !shows_text(h, t, b)) give_text(b->text, text, TIP_WIDTH, 0);
        notify(h, t, TBN_GETINFOTIPW, &info);
        if (!text[0]) {
            NeedText ask = {.flags = 0};
            ask.text = ask.own;
            ask.header = (NoticeHeader){t->tips, (uintptr_t)(intptr_t)command, TTN_NEEDTEXTW};
            const uintptr_t owner = t->owner ? t->owner : GetParent(h);
            SendMessageW(owner, 0x4e, ask.header.id, (uintptr_t)&ask);
            if (ask.module && (uintptr_t)ask.text < 0x10000) LoadStringW(ask.module, (u32)(uintptr_t)ask.text, text, TIP_WIDTH);
            else if ((uintptr_t)ask.text >= 0x10000 && !is_callback(ask.text)) give_text(ask.text, text, TIP_WIDTH, 0);
            if (!text[0]) { // a program with ANSI texts
                struct { NoticeHeader header; const char *text; char own[80]; uintptr_t module; u32 flags; uintptr_t data; } old = {.flags = 0};
                old.text = old.own;
                old.header = (NoticeHeader){t->tips, (uintptr_t)(intptr_t)command, TTN_NEEDTEXTA};
                SendMessageW(owner, 0x4e, old.header.id, (uintptr_t)&old);
                if (old.module && (uintptr_t)old.text < 0x10000) LoadStringW(old.module, (u32)(uintptr_t)old.text, text, TIP_WIDTH);
                else if ((uintptr_t)old.text >= 0x10000 && old.text[0]) MultiByteToWideChar(0, 0, old.text, -1, text, TIP_WIDTH);
            }
        }
        text[TIP_WIDTH - 1] = 0;
        if (bar_of(h) != t) return;
    }
    struct { u32 size, flags; uintptr_t owner, id; int rect[4]; uintptr_t module; u16 *text; uintptr_t data, more; } tool =
        {.flags = 1, .owner = GetParent(h), .id = h, .text = text};
    tool.size = sizeof tool;
    SendMessageW(t->tips, 0x439, 0, (uintptr_t)&tool); // TTM_UPDATETIPTEXTW
}
static void make_tips(uintptr_t h, Bar *t) {
    u16 none[1] = {0};
    if (t->tips || !(style_of(h) & TBSTYLE_TOOLTIPS)) return;
    t->tips = CreateWindowExW(8, L"tooltips_class32", NULL, 0x80000001, 0, 0, 0, 0, h, 0, 0, NULL);
    if (!t->tips) return;
    struct { u32 size, flags; uintptr_t owner, id; int rect[4]; uintptr_t module; u16 *text; uintptr_t data, more; } tool =
        {.flags = 1, .owner = GetParent(h), .id = h, .text = none};
    tool.size = sizeof tool;
    SendMessageW(t->tips, 0x432, 0, (uintptr_t)&tool); // TTM_ADDTOOLW
    struct { NoticeHeader header; uintptr_t tips; } made = {.tips = t->tips};
    notify(h, t, NM_TOOLTIPSCREATED, &made);
}

static int set_hot(uintptr_t h, Bar *t, int index, u32 reason) {
    const int before = t->hot;
    if (index == before) return before;
    const Button *old = button_at(t, before), *now = button_at(t, index);
    HotNotice n = {.before = old ? old->is.command : 0, .now = now ? now->is.command : 0,
                   .flags = reason | (old ? 0 : 16) | (now ? 0 : 32)}; // HICF_ENTERING, HICF_LEAVING
    if (notify(h, t, TBN_HOTITEMCHANGE, &n) || bar_of(h) != t) return before;
    t->hot = index < t->count ? index : -1;
    InvalidateRect(h, NULL, 0);
    if (reason & 1) make_tips(h, t), show_tip(h, t);
    return before;
}
static void press_group(Bar *t, int index) {
    for (int i = index - 1; i >= 0 && t->buttons[i].is.style & IS_GROUP; --i) t->buttons[i].is.state &= (uint8_t)~CHECKED;
    for (int i = index + 1; i < t->count && t->buttons[i].is.style & IS_GROUP; ++i) t->buttons[i].is.state &= (uint8_t)~CHECKED;
}
static int drop_down(uintptr_t h, Bar *t, int index) {
    const Button *b = &t->buttons[index];
    BarNotice n = {.item = b->is.command, .button = b->is, .text = b->text};
    for (int i = 0; i < 4; ++i) n.rect[i] = b->rect[i];
    const uintptr_t answer = notify(h, t, TBN_DROPDOWN, &n);
    return answer == 0; // TBDDRET_DEFAULT; TBDDRET_TREATPRESSED is a click
}
static void activate(uintptr_t h, Bar *t, int index) {
    Button *b = &t->buttons[index];
    const int command = b->is.command;
    if (b->is.style & IS_CHECK) {
        if (b->is.style & IS_GROUP) press_group(t, index), b->is.state |= CHECKED;
        else b->is.state ^= CHECKED;
    }
    InvalidateRect(h, NULL, 0);
    SendMessageW(t->owner ? t->owner : GetParent(h), 0x111, (u32)command & 0xffff, h);
}
static uintptr_t mouse_notice(uintptr_t h, const Bar *t, int code, int x, int y) {
    const Button *b = button_at(t, hit_test(h, t, x, y));
    MouseNotice n = {.item = b ? (uintptr_t)(intptr_t)b->is.command : UINTPTR_MAX, .data = b ? b->is.data : 0, .x = x, .y = y};
    return notify(h, t, code, &n);
}
static uintptr_t pointer(uintptr_t h, Bar *t, u32 m, uintptr_t w, uintptr_t l) {
    const int x = (int16_t)l, y = (int16_t)(l >> 16);
    int i = hit_test(h, t, x, y);
    Button *b = button_at(t, i);
    if (b && !(b->is.state & ENABLED)) b = NULL;
    switch (m) {
    case 0x200:
        if (!t->tracking) {
            struct { u32 size, flags; uintptr_t h; u32 time; } track = {.flags = 2, .h = h};
            track.size = sizeof track;
            t->tracking = TrackMouseEvent(&track);
        }
        if (t->pressed < 0 || i == t->pressed) set_hot(h, t, i >= 0 ? i : -1, 1);
        return 0;
    case 0x201: case 0x203:
        if (!b) return 0;
        if (b->is.style & IS_WHOLEDROPDOWN || (b->is.style & IS_DROPDOWN && (!(t->extended & EX_ARROWS) || x >= b->rect[2] - arrow_width(t, b)))) {
            t->pressed = i;
            InvalidateRect(h, NULL, 0);
            const int done = drop_down(h, t, i);
            if (bar_of(h) != t) return 0;
            t->pressed = -1;
            InvalidateRect(h, NULL, 0);
            if (!done && i < t->count) activate(h, t, i);
            return 0;
        }
        t->pressed = i;
        SetCapture(h);
        InvalidateRect(h, NULL, 0);
        return 0;
    case 0x202: {
        const int was = t->pressed;
        t->pressed = -1;
        if (GetCapture() == h) ReleaseCapture();
        InvalidateRect(h, NULL, 0);
        if (was >= 0 && was == i && b) activate(h, t, i);
        if (bar_of(h) == t) mouse_notice(h, t, NM_CLICK, x, y);
        return 0;
    }
    case 0x204: return 0;
    case 0x205: return mouse_notice(h, t, NM_RCLICK, x, y) ? 0 : DefWindowProcW(h, m, w, l);
    }
    return 0;
}
static uintptr_t key(uintptr_t h, Bar *t, u32 code) {
    const int step = code == 0x25 || code == 0x26 ? -1 : code == 0x27 || code == 0x28 ? 1 : 0;
    if (step) {
        for (int n = 0, i = t->hot; n < t->count; ++n) {
            i = i < 0 && step < 0 ? t->count - 1 : (i + step + t->count) % t->count;
            if (t->buttons[i].is.style & IS_SEP || (t->buttons[i].is.state & (HIDDEN | ENABLED)) != ENABLED) continue;
            set_hot(h, t, i, 2); // HICF_ARROWKEYS
            break;
        }
        return 0;
    }
    if ((code == 13 || code == 32) && button_at(t, t->hot)) {
        if (t->buttons[t->hot].is.style & (IS_DROPDOWN | IS_WHOLEDROPDOWN)) drop_down(h, t, t->hot);
        else activate(h, t, t->hot);
        return 0;
    }
    return 1;
}

static uintptr_t button_state(uintptr_t h, Bar *t, u32 m, uintptr_t w, uintptr_t l) {
    static const uint8_t bits[] = {ENABLED, CHECKED, PRESSED, HIDDEN, UNDECIDED, MARKED};
    const int index = find(t, (int)w), asks = m >= 0x409;
    if (index < 0) return asks ? UINTPTR_MAX : 0;
    Button *b = &t->buttons[index];
    const uint8_t bit = bits[m - (asks ? 0x409 : 0x401)], before = b->is.state;
    if (asks) return (before & bit) != 0;
    const int set = (l & 0xffff) != 0;
    if (m == 0x402 && set && b->is.style & IS_GROUP) press_group(t, index);
    b->is.state = set ? before | bit : before & (uint8_t)~bit;
    if (b->is.state == before && m != 0x402) return 1;
    if (bit == HIDDEN) refresh(h, t);
    else InvalidateRect(h, NULL, 0);
    return 1;
}
static uintptr_t button_info(uintptr_t h, Bar *t, u32 m, uintptr_t w, ButtonInfo *info) {
    const int ansi = m >= 0x441, set = m == 0x440 || m == 0x442;
    if (!info || info->size < (u32)__builtin_offsetof(ButtonInfo, capacity) + 4) return set ? 0 : UINTPTR_MAX;
    const int index = info->mask & (u32)BY_INDEX ? (int)w : find(t, (int)w);
    Button *b = button_at(t, index);
    if (!b) return set ? 0 : UINTPTR_MAX;
    const u32 mask = info->mask;
    if (!set) {
        if (mask & 1) info->image = b->is.image;
        if (mask & 2) give_text(b->text, info->text, info->capacity, ansi);
        if (mask & 4) info->state = b->is.state;
        if (mask & 8) info->style = b->is.style;
        if (mask & 16) info->data = b->is.data;
        if (mask & 32) info->command = b->is.command;
        if (mask & 64) info->width = (uint16_t)(b->rect[2] - b->rect[0]);
        return (uintptr_t)index;
    }
    if (mask & 1) b->is.image = info->image;
    if (mask & 2) release(b->text), b->text = given_text(t, (uintptr_t)info->text, ansi);
    if (mask & 4) b->is.state = info->state;
    if (mask & 8) b->is.style = info->style;
    if (mask & 16) b->is.data = info->data;
    if (mask & 32) b->is.command = info->command;
    if (mask & 64) b->width = info->width;
    refresh(h, t);
    return 1;
}
static uintptr_t command(uintptr_t h, Bar *t, u32 m, uintptr_t w, uintptr_t l) {
    Button *b = button_at(t, (intptr_t)(int)w);
    int index;
    uintptr_t before;
    switch (m) {
    case 0x401: case 0x402: case 0x403: case 0x404: case 0x405: case 0x406:
    case 0x409: case 0x40a: case 0x40b: case 0x40c: case 0x40d: case 0x40e: return button_state(h, t, m, w, l);
    case 0x411: // TB_SETSTATE
        if ((index = find(t, (int)w)) < 0) return 0;
        t->buttons[index].is.state = (uint8_t)l;
        refresh(h, t);
        return 1;
    case 0x412: return (index = find(t, (int)w)) < 0 ? UINTPTR_MAX : t->buttons[index].is.state;
    case 0x413: { // TB_ADDBITMAP
        const uintptr_t *from = (const uintptr_t *)l;
        return from ? (uintptr_t)(intptr_t)add_pictures(h, t, (int)w, from[0], from[1]) : UINTPTR_MAX;
    }
    case 0x414: case 0x444: return insert(h, t, -1, (const Record *)l, (int)w, m == 0x414);
    case 0x415: case 0x443: return insert(h, t, (int)w, (const Record *)l, 1, m == 0x415);
    case 0x416: return remove(h, t, (int)w);
    case 0x417: if (!l || !b) return 0; *(Record *)l = b->is; return 1;
    case 0x418: return (uintptr_t)t->count;
    case 0x419: return (uintptr_t)(intptr_t)find(t, (int)w);
    case 0x41c: case 0x44d: return (uintptr_t)(intptr_t)add_strings(t, w, l, m == 0x41c);
    case 0x41d: case 0x433: // TB_GETITEMRECT, TB_GETRECT
        if (m == 0x433) b = button_at(t, find(t, (int)w));
        if (!l || !b || b->is.state & HIDDEN) return 0;
        for (int i = 0; i < 4; ++i) ((int *)l)[i] = b->rect[i];
        return 1;
    case 0x41e: return w == sizeof(Record); // TB_BUTTONSTRUCTSIZE
    case 0x41f: case 0x420: { // TB_SETBUTTONSIZE, TB_SETBITMAPSIZE
        const int x = (uint16_t)l, y = (uint16_t)(l >> 16);
        if (x > 1024 || y > 1024) return 0;
        if (m == 0x41f) t->wanted_x = x, t->wanted_y = y;
        else {
            if (x) t->image_x = x;
            if (y) t->image_y = y;
        }
        refresh(h, t);
        return 1;
    }
    case 0x421: autosize(h, t); return 0;
    case 0x423: make_tips(h, t); return t->tips;
    case 0x424: t->tips = w; return 0;
    case 0x425: before = t->owner ? t->owner : GetParent(h); t->owner = w; return before; // TB_SETPARENT
    case 0x427: // TB_SETROWS
        if (l) {
            int *r = (int *)l;
            extent(t, r + 2);
            r[0] = r[1] = 0;
        }
        return 0;
    case 0x428: return (uintptr_t)t->rows;
    case 0x429: return 0; // small pictures
    case 0x42a: if (!b) return 0; b->is.command = (int)l; return 1;
    case 0x42b: // TB_CHANGEBITMAP
        if ((index = find(t, (int)w)) < 0) return 0;
        t->buttons[index].is.image = (int)l;
        InvalidateRect(h, NULL, 0);
        return 1;
    case 0x42c: return (index = find(t, (int)w)) < 0 ? 0 : (uintptr_t)(intptr_t)t->buttons[index].is.image;
    case 0x42d: case 0x44b: { // TB_GETBUTTONTEXT
        if ((index = find(t, (int)w)) < 0 || !t->buttons[index].text) return UINTPTR_MAX;
        int n = 0;
        while (t->buttons[index].text[n]) ++n;
        return l ? (uintptr_t)give_text(t->buttons[index].text, (void *)l, n * (m == 0x42d ? 3 : 1) + 1, m == 0x42d) : (uintptr_t)n;
    }
    case 0x42f: t->indent = (int)w; refresh(h, t); return 1;
    case 0x430: case 0x434: case 0x436: case 0x468: { // TB_SETIMAGELIST and its relatives
        const int kind = m == 0x430 ? 0 : m == 0x434 ? 1 : m == 0x436 ? 2 : 3;
        if (w >= MOST_LISTS) return 0;
        before = t->lists[kind][w];
        t->lists[kind][w] = l;
        if (!kind) measure_images(t, l);
        refresh(h, t);
        return before;
    }
    case 0x431: case 0x435: case 0x437: case 0x469:
        return w < MOST_LISTS ? t->lists[m == 0x431 ? 0 : m == 0x435 ? 1 : m == 0x437 ? 2 : 3][w] : 0;
    case 0x432: add_pictures(h, t, 0, l, w); return 0; // TB_LOADIMAGES
    case 0x438: SetWindowLongPtrW(h, -16, l); refresh(h, t); return 0;
    case 0x439: return style_of(h);
    case 0x43a: return (uintptr_t)((u32)t->cell_y << 16 | (u32)t->cell_x);
    case 0x43b: t->least_x = (int16_t)l, t->most_x = (int16_t)(l >> 16); refresh(h, t); return 1;
    case 0x43c: t->text_rows = (int)w < 0 ? 0 : (int)w > 4 ? 4 : (int)w; refresh(h, t); return 1;
    case 0x43d: return (uintptr_t)t->text_rows;
    case 0x43f: case 0x440: case 0x441: case 0x442: return button_info(h, t, m, w, (ButtonInfo *)l);
    case 0x445: return l ? (uintptr_t)(intptr_t)hit_test(h, t, ((const int *)l)[0], ((const int *)l)[1]) : UINTPTR_MAX;
    case 0x447: return (uintptr_t)(intptr_t)t->hot;
    case 0x448: case 0x45e: return (uintptr_t)(intptr_t)set_hot(h, t, b ? (int)w : -1, m == 0x45e ? (u32)l : 0);
    case 0x449: before = (uintptr_t)t->anchored; t->anchored = w != 0; return before;
    case 0x44a: return (uintptr_t)t->anchored;
    case 0x452: { // TB_MOVEBUTTON
        const int to = (int)l;
        if (!b || !button_at(t, to)) return 0;
        const Button moved = *b;
        for (index = (int)w; index < to; ++index) t->buttons[index] = t->buttons[index + 1];
        for (; index > to; --index) t->buttons[index] = t->buttons[index - 1];
        t->buttons[to] = moved;
        refresh(h, t);
        return 1;
    }
    case 0x453: case 0x463: { // TB_GETMAXSIZE, TB_GETIDEALSIZE
        int size[2];
        if (!l) return 0;
        extent(t, size);
        if (m == 0x453 || !w) ((int *)l)[0] = size[0];
        if (m == 0x453 || w) ((int *)l)[1] = size[1];
        return 1;
    }
    case 0x454: before = t->extended; t->extended = w ? ((u32)before & ~(u32)w) | ((u32)l & (u32)w) : (u32)l; refresh(h, t); return before;
    case 0x455: return t->extended;
    case 0x456: return (uintptr_t)((u32)t->pad_y << 16 | (u32)t->pad_x);
    case 0x457:
        before = (uintptr_t)((u32)t->pad_y << 16 | (u32)t->pad_x);
        t->pad_x = (uint16_t)l, t->pad_y = (uint16_t)(l >> 16);
        refresh(h, t);
        return before;
    case 0x44e: case 0x45a: // TB_MAPACCELERATOR
        for (int i = 0; l && i < t->count; ++i)
            for (const u16 *c = t->buttons[i].text; c && *c; ++c)
                if (*c == '&' && c[1] != '&' && same_letter(c[1], (u16)w)) return *(u32 *)l = (u32)t->buttons[i].is.command, 1;
        return 0;
    case 0x45b: case 0x45c: // TB_GETSTRING
        if ((int)(w >> 16 & 0xffff) >= t->string_count) return UINTPTR_MAX;
        return (uintptr_t)give_text(t->strings[w >> 16 & 0xffff], (void *)l, (int)(w & 0xffff), m == 0x45c);
    case 0x460: t->gap = (int)w; refresh(h, t); return 0;
    case 0x462: { // TB_IMAGELISTCOUNT
        int n = 0;
        for (int i = 0; i < MOST_LISTS; ++i) n += t->lists[0][i] != 0;
        return (uintptr_t)n;
    }
    }
    return DefWindowProcW(h, m, w, l);
}

uintptr_t __stdcall wxe_tool_bar_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    Bar *t = bar_of(h);
    if (m == 1) {
        if (!t && !(t = allocate(sizeof *t))) return UINTPTR_MAX;
        const ControlScale scale = control_scale(h);
        *t = (Bar){.scale = scale, .image_x = 16, .image_y = 15,
                   .pad_x = control_px(scale, PAD_X), .pad_y = control_px(scale, PAD_Y),
                   .text_rows = 1, .gap = control_px(scale, 4), .hot = -1, .pressed = -1};
        text_width(scale.own_font, L"Ag", &t->line);
        SetWindowLongPtrW(h, 0, (uintptr_t)t);
        refresh(h, t);
        return 0;
    }
    if (!t) return DefWindowProcW(h, m, w, l);
    if (m >= 0x401 && m <= 0x469) return command(h, t, m, w, l);
    switch (m) {
    case 0x82:
        SetWindowLongPtrW(h, 0, 0);
        dispose_control_font(t->scale);
        for (int i = 0; i < t->count; ++i) release(t->buttons[i].text);
        for (int i = 0; i < t->string_count; ++i) release(t->strings[i]);
        if (t->owned) ImageList_Destroy(t->owned);
        release(t->buttons), release(t->strings), release(t);
        return 0;
    case 2: if (t->tips) DestroyWindow(t->tips), t->tips = 0; return 0;
    case 5: autosize(h, t); return 0;
    case 0x0b: t->frozen = !w; refresh(h, t); return 0;
    case 0x0a: InvalidateRect(h, NULL, 0); return 0;
    case 0x0f: {
        uint8_t ps[80];
        const uintptr_t dc = w ? w : BeginPaint(h, ps);
        if (dc) paint(h, t, dc);
        if (!w) EndPaint(h, ps);
        return 0;
    }
    case 0x318: paint(h, t, w); return 0;
    case 0x14: return 1;
    case 0x30: t->font = w; text_width(control_font(t->scale, w), L"Ag", &t->line); refresh(h, t); return 0;
    case 0x31: return control_font(t->scale, t->font);
    case 0x87: return 1 | 0x80; // DLGC_WANTARROWS | DLGC_WANTCHARS
    case 0x100: return key(h, t, (u32)w) ? DefWindowProcW(h, m, w, l) : 0;
    case 0x200: case 0x201: case 0x202: case 0x203: case 0x204: case 0x205: return pointer(h, t, m, w, l);
    case 0x215: if (t->pressed >= 0) t->pressed = -1, InvalidateRect(h, NULL, 0); return 0;
    case 0x2a3: // WM_MOUSELEAVE
        t->tracking = 0;
        if (!t->anchored) set_hot(h, t, -1, 1);
        return 0;
    case 0x2005: { const int before = !t->ansi; t->ansi = !w; return before; }
    case 0x2006: return !t->ansi;
    // What a child window says, a combo box for example, is for the program.
    case 0x111: case 0x4e: case 0x2b: case 0x2c: case 0x2d: case 0x39:
        return SendMessageW(GetParent(h), m, w, l);
    }
    return DefWindowProcW(h, m, w, l);
}

uintptr_t WIN(CreateToolbarEx, 52)
CreateToolbarEx(uintptr_t parent, u32 style, u32 id, int images, uintptr_t module, uintptr_t source,
                const Record *buttons, int count, int button_x, int button_y, int image_x, int image_y, u32 size) {
    if (!parent || size != sizeof(Record) || count < 0 || count > MOST_BUTTONS || (count && !buttons)) return 0;
    if (image_x > 256 || image_y > 256 || button_x > 1024 || button_y > 1024) return 0;
    const uintptr_t h = CreateWindowExW(0, L"ToolbarWindow32", NULL, style | 0x40000000, 0, 0, 100, 30, parent, id, 0, NULL);
    Bar *t = h ? bar_of(h) : NULL;
    if (!t) return 0;
    if (image_x > 0) t->image_x = image_x;
    if (image_y > 0) t->image_y = image_y;
    if (button_x > 0) t->wanted_x = button_x;
    if (button_y > 0) t->wanted_y = button_y;
    if ((images > 0 && add_pictures(h, t, images, module, source) < 0) || (count && !insert(h, t, -1, buttons, count, 0))) {
        DestroyWindow(h);
        return 0;
    }
    autosize(h, t);
    return h;
}
