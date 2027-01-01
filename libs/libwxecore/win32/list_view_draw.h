// SPDX-License-Identifier: MIT
// SysListView32: where items lie and how they look. Included by list_view.c.
#pragma once

// A view shows lines of items: rows in a report, rows of icons, or columns.
typedef struct {
    int view, head, width, height; // without the header and the scroll bars
    int cell_width, cell_height, label_top, per_line, lines, page, total_width, bar_right, bar_below;
} Layout;
typedef struct { int x, y, width, height; } Area;

static int small_size(const List *t, int *height) {
    int width = 0, high = 0;
    if (!t->small_images || !ImageList_GetIconSize(t->small_images, &width, &high)) width = high = 0;
    if (height) *height = high;
    return width;
}
static void measure(uintptr_t h, List *t) {
    int high;
    text_width(control_font(t->scale, t->font), (const u16 *)L"Xg", &t->line);
    if (t->line <= 0) t->line = control_px(t->scale, 16);
    small_size(t, &high);
    const int text = t->line + control_px(t->scale, 3), icon = high + control_px(t->scale, 1);
    t->height = text > icon ? text : icon;
    if (style_of(h) & LVS_OWNERDRAW) {
        struct { u32 type, id, item, width, height; uintptr_t data; } size = {102, (u32)GetWindowLongPtrW(h, -12), 0, 0, t->height, 0};
        SendMessageW(GetWindowLongPtrW(h, -8), 0x2c, size.id, (uintptr_t)&size); // WM_MEASUREITEM
        if (size.height && size.height < 1024) t->height = (int)size.height;
    }
}
static int widest_text(uintptr_t h, int sub) {
    int widest = 0;
    u16 buffer[TEXT_LIMIT];
    for (int i = 0; i < 1000; ++i) {
        const List *t = list_of(h);
        Shown s;
        if (!t || i >= t->count || !look_up(h, i, sub, &s, buffer)) break;
        const int width = text_width(control_font(t->scale, t->font), s.text, NULL) + (sub ? 0 : s.indent * small_size(t, NULL));
        if (width > widest) widest = width;
    }
    return widest;
}
static int checks(const List *t) {
    int width = 0, high;
    if (t->state_images && ImageList_GetIconSize(t->state_images, &width, &high)) return width;
    return t->extended & EX_CHECKBOXES ? CHECK : 0;
}
static int header_shown(uintptr_t h, const List *t) {
    return t->header && view_of(h, t) == VIEW_REPORT && !(style_of(h) & LVS_NOCOLUMNHEADER);
}
static Layout layout(uintptr_t h, List *t) {
    int r[4] = {0};
    GetClientRect(h, r);
    Layout a = {.view = view_of(h, t), .width = r[2], .per_line = 1};
    a.head = header_shown(h, t) ? header_height(t->scale, t->line) : 0;
    a.height = r[3] - a.head;
    a.cell_height = t->height;
    if (a.view == VIEW_REPORT) {
        for (int i = 0; i < t->column_count; ++i) a.total_width += t->columns[i].width;
        a.cell_width = a.total_width;
        if (a.total_width > a.width) a.bar_below = 1, a.height -= BAR;
        a.lines = t->count;
    } else if (a.view == VIEW_ICON) {
        int wide = 32, high = 32;
        if (t->images) ImageList_GetIconSize(t->images, &wide, &high);
        a.label_top = high + control_px(t->scale, 5);
        a.cell_width = t->spacing_x > 0 ? t->spacing_x : wide + control_px(t->scale, 48);
        a.cell_height = t->spacing_y > 0 ? t->spacing_y : high + 2 * t->line + control_px(t->scale, 10);
    } else {
        if (!t->cell_width) t->cell_width = widest_text(h, 0) + small_size(t, NULL) + checks(t) + 4 * control_px(t->scale, TEXT_MARGIN);
        a.cell_width = t->cell_width;
    }
    if (a.view == VIEW_LIST) {
        a.per_line = a.height / a.cell_height > 1 ? a.height / a.cell_height : 1;
        a.lines = (t->count + a.per_line - 1) / a.per_line;
        a.page = a.width / a.cell_width > 1 ? a.width / a.cell_width : 1;
        if (a.lines > a.page) a.bar_below = 1;
        return a;
    }
    if (a.view != VIEW_REPORT) {
        a.per_line = a.width / a.cell_width > 1 ? a.width / a.cell_width : 1;
        a.lines = (t->count + a.per_line - 1) / a.per_line;
    }
    a.page = a.height / a.cell_height > 1 ? a.height / a.cell_height : 1;
    if (a.lines > a.page) a.bar_right = 1, a.width -= BAR;
    return a;
}
static void scroll_to(List *t, const Layout *a, int top, int left) {
    if (top > a->lines - a->page) top = a->lines - a->page;
    if (left > a->total_width - a->width) left = a->total_width - a->width;
    t->top = top < 0 ? 0 : top;
    t->left = left < 0 ? 0 : left;
}
static Area area_of(const List *t, const Layout *a, int i) {
    const int line = i / a->per_line - t->top, within = i % a->per_line;
    if (a->view == VIEW_LIST) return (Area){line * a->cell_width, within * a->cell_height, a->cell_width, a->cell_height};
    return (Area){within * a->cell_width - t->left, a->head + line * a->cell_height, a->cell_width, a->cell_height};
}
static void show_item(uintptr_t h, List *t, int i) {
    const Layout a = layout(h, t);
    const int line = i / a.per_line;
    if (line < t->top) scroll_to(t, &a, line, t->left);
    else if (line >= t->top + a.page) scroll_to(t, &a, line - a.page + 1, t->left);
    refresh(h, t);
}
// The order on the screen belongs to the header, which the user may change.
static int column_at(const List *t, int position) {
    return t->header ? (int)SendMessageW(t->header, HDM_ORDERTOINDEX, position, 0) : position;
}
static int column_left(const List *t, int column) {
    int x = 0;
    for (int i = 0, at; i < t->column_count && (at = column_at(t, i)) != column; ++i)
        if (has_column(t, at)) x += t->columns[at].width;
    return x;
}
static void place_header(uintptr_t h, List *t) {
    if (!t->header) return;
    const Layout a = layout(h, t);
    SetWindowPos(t->header, 0, -t->left, 0, a.width + BAR + t->left, a.head ? a.head : 1, 0x14 | (a.head ? 0x40 : 0x80));
}

// The parts in front of a label. A part that is missing has no width.
typedef struct { int state, icon, label; } Parts;
static Parts parts_of(const List *t, int x, int indent) {
    Parts p = {.state = x + control_px(t->scale, 2) + indent * small_size(t, NULL)};
    p.icon = p.state + checks(t);
    p.label = p.icon + small_size(t, NULL);
    return p;
}

typedef struct {
    NoticeHeader header;
    u32 stage;
    uintptr_t dc;
    int r[4];
    uintptr_t item;
    u32 state;
    uintptr_t data;
    u32 text, back;
    int sub;
    u32 type, face;
    int effect, phase, part, part_state, text_rect[4];
    u32 align;
} DrawNotice; // NMLVCUSTOMDRAW
enum { STAGE_LIST = 1, STAGE_LIST_DONE = 2, STAGE_ITEM = 0x10001, STAGE_CELL = 0x30001,
       DRAW_SKIP = 4, DRAW_TELL_DONE = 0x10, DRAW_TELL_ITEMS = 0x20 };

static void draw_check(uintptr_t dc, int x, int middle, int state, u32 line, u32 back, u32 mark) {
    box(dc, x, middle - 6, 13, 13, line);
    box(dc, x + 1, middle - 5, 11, 11, back);
    if (state != 2) return;
    for (int i = 0; i < 3; ++i) box(dc, x + 3 + i, middle - 1 + i, 1, 3, mark);
    for (int i = 0; i < 4; ++i) box(dc, x + 6 + i, middle - i, 1, 3, mark);
}
static void draw_focus(uintptr_t dc, Area f, u32 color) {
    for (int x = 0; x < f.width; x += 2) box(dc, f.x + x, f.y, 1, 1, color), box(dc, f.x + x, f.y + f.height - 1, 1, 1, color);
    for (int y = 0; y < f.height; y += 2) box(dc, f.x, f.y + y, 1, 1, color), box(dc, f.x + f.width - 1, f.y + y, 1, 1, color);
}

// 0: the program has changed the list, so this picture is out of date.
static __declspec(noinline) int draw_item(uintptr_t h, const Sheet *s, const Layout *a, int i, int told) {
    List *t = list_of(h);
    const Area c = area_of(t, a, i);
    const u32 style = style_of(h), back = t->back_color == DEFAULT_COLOR ? GetSysColor(COLOR_WINDOW) : t->back_color;
    const u32 state = state_of(t, i);
    const int focus = GetFocus() == h, report = a->view == VIEW_REPORT, full = report && t->extended & EX_FULLROW;
    const int lit = state & LVIS_DROP || (state & LVIS_SELECTED && (focus || style & LVS_SHOWSELALWAYS));
    const int bright = lit && (focus || state & LVIS_DROP);
    if (report && style & LVS_OWNERDRAW) {
        struct { u32 type, id, item, action, state; uintptr_t hwnd, dc; int r[4]; uintptr_t data; } d = {
            102, (u32)GetWindowLongPtrW(h, -12), i, 1, (state & LVIS_SELECTED ? 1 : 0) | (state & LVIS_FOCUSED ? 16 : 0), h, s->dc,
            {c.x, c.y, c.x + c.width, c.y + c.height}, data_of(t, i)};
        SendMessageW(GetWindowLongPtrW(h, -8), 0x2b, d.id, (uintptr_t)&d); // WM_DRAWITEM
        return (t = list_of(h)) && i < t->count;
    }
    DrawNotice n = {.stage = STAGE_ITEM, .dc = s->dc, .r = {c.x, c.y, c.x + c.width, c.y + c.height}, .item = i, .data = data_of(t, i),
                    .state = (state & LVIS_SELECTED ? 1 : 0) | (state & LVIS_FOCUSED && focus ? 16 : 0),
                    .text = t->text_color == DEFAULT_COLOR ? GetSysColor(COLOR_TEXT) : t->text_color,
                    .back = t->text_back == DEFAULT_COLOR || t->text_back == UINT32_MAX ? back : t->text_back};
    uintptr_t answer = 0;
    if (told) {
        answer = tell(h, NM_CUSTOMDRAW, &n);
        if (!(t = list_of(h)) || i >= t->count) return 0;
        if (answer & DRAW_SKIP) return 1;
    }
    const DrawNotice row = n;
    const u32 lit_back = GetSysColor(bright ? COLOR_LIT : COLOR_FACE);
    u16 buffer[TEXT_LIMIT];
    for (int k = 0; k < (report ? t->column_count : 1); ++k) {
        const int sub = report ? column_at(t, k) : 0;
        if (report && !has_column(t, sub)) continue;
        const int x = report ? c.x + column_left(t, sub) : c.x, width = report ? t->columns[sub].width : c.width;
        if (width <= 0 || x >= s->width || x + width <= 0) continue;
        if (answer & DRAW_TELL_ITEMS) {
            n = row, n.stage = STAGE_CELL, n.sub = sub;
            const uintptr_t cell = tell(h, NM_CUSTOMDRAW, &n);
            if (!(t = list_of(h)) || i >= t->count) return 0;
            if (cell & DRAW_SKIP) continue;
        }
        Shown v;
        if (!look_up(h, i, sub, &v, buffer)) return 0;
        t = list_of(h);
        u32 cell_back = n.back == DEFAULT_COLOR || n.back == UINT32_MAX ? back : n.back;
        if (lit && full) cell_back = lit_back;
        if (cell_back != back) box(s->dc, x, c.y, width, c.height, cell_back);
        SetTextColor(s->dc, bright && (full || !sub) ? GetSysColor(COLOR_LIT_TEXT) : n.text == DEFAULT_COLOR ? GetSysColor(COLOR_TEXT) : n.text);
        const int middle = c.y + c.height / 2, right = x + width;
        int high = 0;
        if (a->view == VIEW_ICON) {
            int wide = 32;
            high = 32;
            if (t->images && ImageList_GetIconSize(t->images, &wide, &high) && v.image >= 0)
                ImageList_Draw(t->images, v.image, s->dc, x + (width - wide) / 2, c.y + control_px(t->scale, 2), 1);
            int label = text_width(control_font(t->scale, t->font), v.text, NULL) + 2 * control_px(t->scale, TEXT_MARGIN);
            if (label > width - 4) label = width - 4;
            const Area l = {x + (width - label) / 2, c.y + a->label_top, label, t->line + control_px(t->scale, 2)};
            if (lit) box(s->dc, l.x, l.y, l.width, l.height, lit_back);
            int r[] = {l.x + 2, l.y, l.x + l.width - 2, l.y + l.height};
            DrawTextW(s->dc, v.text, -1, r, DRAW_LINE | 1);
            if (state & LVIS_FOCUSED && focus) draw_focus(s->dc, l, n.text);
            continue;
        }
        int from = x + control_px(t->scale, TEXT_MARGIN);
        if (!sub) {
            const Parts p = parts_of(t, x, v.indent);
            const int check = v.state >> 12 & 15;
            if (check && t->state_images) ImageList_Draw(t->state_images, check - 1, s->dc, p.state, middle - 8, 1);
            else if (check && checks(t)) draw_check(s->dc, p.state + 1, middle, check, GetSysColor(COLOR_LINE), GetSysColor(COLOR_WINDOW), GetSysColor(COLOR_TEXT));
            small_size(t, &high);
            if (high && v.image >= 0 && p.label <= right) ImageList_Draw(t->small_images, v.image, s->dc, p.icon, middle - high / 2, 1);
            from = p.label;
            int label = text_width(control_font(t->scale, t->font), v.text, NULL) + 2 * control_px(t->scale, TEXT_MARGIN);
            if (from + label > right) label = right - from;
            const Area l = {full ? c.x : from, c.y, full ? c.width : label, c.height};
            if (lit && !full) box(s->dc, l.x, l.y, l.width, l.height, lit_back);
            if (state & LVIS_FOCUSED && focus && !lit) draw_focus(s->dc, l, GetSysColor(COLOR_LINE));
            from += control_px(t->scale, TEXT_MARGIN);
        } else if (v.image >= 0 && t->extended & 2 && small_size(t, &high)) { // LVS_EX_SUBITEMIMAGES
            ImageList_Draw(t->small_images, v.image, s->dc, from, middle - high / 2, 1);
            from += small_size(t, NULL) + 2;
        }
        int r[] = {from, c.y, right - control_px(t->scale, 2), c.y + c.height};
        const int format = report && sub ? t->columns[sub].format & 3 : 0; // right 1, centred 2
        if (r[0] < r[2] && v.text[0]) DrawTextW(s->dc, v.text, -1, r, DRAW_LINE | (format == 1 ? 2 : format == 2 ? 1 : 0));
    }
    return 1;
}
static void draw_bar(uintptr_t dc, int across, int length, int upright, int position, int shown, int total) {
    int size = (int)((double)length * shown / total);
    if (size < 16) size = 16;
    const int at = total > shown ? (int)((double)(length - size) * position / (total - shown)) : 0;
    if (upright) box(dc, across + 2, at, BAR - 4, size, GetSysColor(COLOR_LINE));
    else box(dc, at, across + 2, size, BAR - 4, GetSysColor(COLOR_LINE));
}
static void draw(uintptr_t h, uintptr_t target) {
    List *t = list_of(h);
    Sheet s;
    if (!open_sheet(&s, h, target, control_font(t->scale, t->font))) return;
    uintptr_t pending = 0;
    ControlScale *scale = &t->scale;
    const int outer = begin_control_paint(scale, &pending);
    const Layout a = layout(h, t);
    if (!(t = list_of(h))) goto done;
    const u32 back = t->back_color == DEFAULT_COLOR ? GetSysColor(COLOR_WINDOW) : t->back_color, line = GetSysColor(COLOR_FACE);
    box(s.dc, 0, 0, s.width, s.height, back);
    DrawNotice n = {.stage = STAGE_LIST, .dc = s.dc, .r = {0, 0, s.width, s.height}, .text = t->text_color, .back = back};
    const uintptr_t answer = tell(h, NM_CUSTOMDRAW, &n);
    int going = (t = list_of(h)) != NULL && !(answer & DRAW_SKIP);
    const int first = going ? t->top * a.per_line : 0, last = first + (a.page + 2) * a.per_line;
    for (int i = first; going && i < last && i < t->count; ++i) {
        going = draw_item(h, &s, &a, i, !!(answer & DRAW_TELL_ITEMS));
        t = list_of(h);
    }
    if (t && a.view == VIEW_REPORT && t->extended & EX_GRIDLINES) {
        for (int y = a.head + a.cell_height - 1; y < s.height; y += a.cell_height) box(s.dc, 0, y, a.width, 1, line);
        for (int i = 0, x = -t->left; i < t->column_count; ++i) {
            const int at = column_at(t, i);
            if (has_column(t, at)) box(s.dc, (x += t->columns[at].width) - 1, a.head, 1, s.height, line);
        }
    }
    if (t && answer & DRAW_TELL_DONE) {
        n.stage = STAGE_LIST_DONE;
        tell(h, NM_CUSTOMDRAW, &n);
        t = list_of(h);
    }
    if (t && a.bar_right) {
        box(s.dc, a.width, 0, BAR, s.height, back);
        draw_bar(s.dc, a.width, s.height, 1, t->top, a.page, a.lines);
    }
    if (t && a.bar_below) {
        box(s.dc, 0, s.height - BAR, s.width, BAR, back);
        if (a.view == VIEW_LIST) draw_bar(s.dc, s.height - BAR, a.width, 0, t->top, a.page, a.lines);
        else draw_bar(s.dc, s.height - BAR, a.width, 0, t->left, a.width, a.total_width);
    }
done:
    close_sheet(&s);
    if (outer) finish_control_paint(pending ? NULL : scale, pending);
}
