// SPDX-License-Identifier: MIT
// Property sheets and wizards for PE32+. The frame and its pages are ordinary
// dialogs of the calling thread, the tabs are the native tab control.
DISPATCH_IMPORT int SetWindowTextW(uintptr_t, const void *);
typedef struct {
    u32 size, flags;
    uintptr_t instance;
    const void *template; // name, identifier or DLGTEMPLATE
    uintptr_t icon;
    const u16 *title;
    WindowProc64 proc;
    uintptr_t param;
    u32 (*callback)(uintptr_t, u32, void *);
    u32 *references;
    const u16 *heading, *subheading;
    uintptr_t context, bitmap;
} PageInfo;
_Static_assert(sizeof(PageInfo) == 104, "PROPSHEETPAGEW");
typedef struct {
    u32 size, flags;
    uintptr_t parent, instance, icon;
    const u16 *caption;
    u32 count;
    uintptr_t start;
    const void *pages; // PROPSHEETPAGEW or HPROPSHEETPAGE items
    int (*callback)(uintptr_t, u32, uintptr_t);
    uintptr_t watermark, palette, bitmap;
} SheetInfo;
_Static_assert(sizeof(SheetInfo) == 96, "PROPSHEETHEADERW");
enum { PAGE_BASIC = 56, SHEET_BASIC = 72, SHEET_PAGES = 100 };
enum { // PSP_*
    PAGE_INDIRECT = 1, PAGE_TITLE = 8, PAGE_HELP = 0x20, PAGE_COUNTED = 0x40, PAGE_CALLBACK = 0x80,
    PAGE_PREMATURE = 0x400, PAGE_NO_HEADER = 0x800, PAGE_HEADING = 0x1000, PAGE_SUBHEADING = 0x2000
};
enum { // PSH_*
    SHEET_PROPERTIES = 1, SHEET_ITEMS = 8, SHEET_HAS_FINISH = 0x10, SHEET_WIZARD = 0x20, SHEET_START_NAME = 0x40,
    SHEET_NO_APPLY = 0x80, SHEET_CALLBACK = 0x100, SHEET_HELP = 0x200, SHEET_MODELESS = 0x400,
    SHEET_WIZARD97 = 0x01002000, SHEET_AERO = 0x4000, SHEET_HEADER = 0x80000, SHEET_BITMAP = 0x100000,
    SHEET_LITE = 0x400000
};
enum { // PSN_*
    PAGE_SHOWN = -200, PAGE_LEAVE = -201, PAGE_APPLY = -202, PAGE_RESET = -203, PAGE_ASK_HELP = -205,
    PAGE_BACK = -206, PAGE_NEXT = -207, PAGE_FINISH = -208, PAGE_CANCEL = -209, PAGE_FOCUS = -213
};
enum {
    ID_TABS = 0x3020, ID_APPLY, ID_BACK = 0x3023, ID_NEXT, ID_FINISH, ID_LINE, ID_HEADING = 0x3030, ID_SUBHEADING,
    ID_PICTURE, ID_UNDERLINE, ID_HELP = 9
};

typedef struct {
    PageInfo info;
    uintptr_t hwnd;
    u16 *title, *heading, *subheading; // private copies
    int in_use, changed;
    u8 extra[]; // what the program appended to the descriptor
} SheetPage;
_Static_assert(__builtin_offsetof(SheetPage, extra) % 8 == 0, "descriptor alignment");
static SheetPage *sheet_pages[512]; // HPROPSHEETPAGE values not owned by a sheet

typedef struct {
    SheetInfo info;
    uintptr_t hwnd, tabs, bitmap, title_font;
    SheetPage *page[SHEET_PAGES];
    u32 count, current;
    int wizard, modern, applied, closed, switching, own_bitmap;
    int unit, header;          // pixels
    int area[4], inner[4];     // pages without and with a header above
    intptr_t result;
} Sheet;

uintptr_t CreateFontIndirectW(const void *);
int GetObjectW(uintptr_t, int, void *);
uintptr_t GetStockObject(int);
u16 GetUserDefaultUILanguage(void);

// Text given as a string or as the identifier of a string resource.
static u16 *sheet_text(uintptr_t instance, const u16 *text) {
    int n = 0;
    if (!text) return NULL;
    if ((uintptr_t)text <= UINT16_MAX) {
        const u16 *borrowed = NULL;
        n = LoadStringW(instance, (u32)(uintptr_t)text, (u16 *)&borrowed, 0);
        if (n < 1 || !(text = borrowed)) return NULL;
    } else {
        while (text[n]) ++n;
    }
    u16 *copy = malloc(((size_t)n + 1) * 2);
    if (!copy) return NULL;
    __builtin_memcpy(copy, text, (size_t)n * 2);
    copy[n] = 0;
    return copy;
}
static void replace_text(u16 **slot, u16 *text) {
    if (*slot) free(*slot);
    *slot = text;
}

static void release_page(SheetPage *page) {
    if ((page->info.flags & PAGE_CALLBACK) && page->info.callback)
        page->info.callback(0, 1, page->extra); // PSPCB_RELEASE
    if ((page->info.flags & PAGE_COUNTED) && page->info.references)
        __atomic_sub_fetch(page->info.references, 1, __ATOMIC_ACQ_REL);
    replace_text(&page->title, NULL);
    replace_text(&page->heading, NULL);
    replace_text(&page->subheading, NULL);
    free(page);
}

// The program finds its own data behind the descriptor it is handed back, so
// the full copy ends the block.
static SheetPage *new_page(const PageInfo *source) {
    if (!source || source->size < PAGE_BASIC || source->size > 65536 || !source->template || !source->proc)
        return fail(87), NULL;
    size_t bytes = source->size > sizeof(PageInfo) ? source->size : sizeof(PageInfo);
    SheetPage *page = malloc(sizeof *page + bytes);
    if (!page) return fail(8), NULL;
    __builtin_memset(page, 0, sizeof *page);
    __builtin_memcpy(&page->info, source, source->size < sizeof(PageInfo) ? source->size : sizeof(PageInfo));
    // Fields past the size the program knows stay empty.
    if (source->size < 88) page->info.flags &= ~(u32)(PAGE_HEADING | PAGE_SUBHEADING);
    if (page->info.flags & PAGE_TITLE) page->title = sheet_text(page->info.instance, page->info.title);
    if (page->info.flags & PAGE_HEADING) page->heading = sheet_text(page->info.instance, page->info.heading);
    if (page->info.flags & PAGE_SUBHEADING)
        page->subheading = sheet_text(page->info.instance, page->info.subheading);
    __builtin_memcpy(page->extra, source, source->size);
    if ((page->info.flags & PAGE_COUNTED) && page->info.references)
        __atomic_add_fetch(page->info.references, 1, __ATOMIC_ACQ_REL);
    if ((page->info.flags & PAGE_CALLBACK) && page->info.callback)
        page->info.callback(0, 0, page->extra); // PSPCB_ADDREF
    return page;
}

uintptr_t WIN(CreatePropertySheetPageW, 4) CreatePropertySheetPageW(const PageInfo *source) {
    SheetPage *page = new_page(source);
    if (!page) return 0;
    enter();
    unsigned i = 0;
    while (i < sizeof sheet_pages / sizeof *sheet_pages && sheet_pages[i]) ++i;
    if (i < sizeof sheet_pages / sizeof *sheet_pages) sheet_pages[i] = page;
    leave();
    if (i < sizeof sheet_pages / sizeof *sheet_pages) return (uintptr_t)page;
    release_page(page);
    return fail(8);
}
// A handle belongs to one sheet at most, which destroys it.
static SheetPage *take_page(uintptr_t handle) {
    SheetPage *page = NULL;
    enter();
    for (unsigned i = 0; handle && i < sizeof sheet_pages / sizeof *sheet_pages; ++i)
        if ((uintptr_t)sheet_pages[i] == handle) {
            page = sheet_pages[i];
            sheet_pages[i] = NULL;
            break;
        }
    leave();
    if (!page) fail(6);
    return page;
}
int WIN(DestroyPropertySheetPage, 4) DestroyPropertySheetPage(uintptr_t handle) {
    SheetPage *page = take_page(handle);
    if (page) release_page(page);
    return page != NULL;
}

static Template *page_template(const SheetPage *page) {
    if (page->info.flags & PAGE_INDIRECT) return read_template(indirect_template(page->info.template));
    u32 bytes = 0;
    const u8 *data = (const u8 *)WxeFindResource(page->info.instance, 5, (uintptr_t)page->info.template, &bytes);
    if (!data || bytes > 1024 * 1024) return fail(1814), NULL;
    return read_template((Reader){data, bytes, 0});
}

static intptr_t notify_page(Sheet *s, SheetPage *page, int code, intptr_t detail) {
    if (!page->hwnd || !IsWindow(page->hwnd)) return 0;
    struct { uintptr_t from, id; int code; intptr_t detail; } note = {s->hwnd, 0, code, detail};
    return (intptr_t)SendMessageW(page->hwnd, 0x4e, 0, (uintptr_t)&note);
}

static int with_header(const Sheet *s, const SheetPage *page) {
    return s->header && !(page->info.flags & PAGE_NO_HEADER);
}
static void place_page(Sheet *s, SheetPage *page) {
    const int *r = with_header(s, page) ? s->inner : s->area;
    SetWindowPos(page->hwnd, 0, r[0], r[1], r[2] - r[0], r[3] - r[1], 0x14);
}
static int open_page(Sheet *s, SheetPage *page) {
    if (page->hwnd) return 1;
    if ((page->info.flags & PAGE_CALLBACK) && page->info.callback &&
        !page->info.callback(0, 2, page->extra)) return 0; // PSPCB_CREATE
    // The callback may have chosen another template or procedure.
    __builtin_memcpy(&page->info, page->extra, PAGE_BASIC);
    Template *t = page_template(page);
    if (!t) return 0;
    // No border, caption or visibility of its own.
    t->frame.style = (t->frame.style & 0x06000f7fu) | 0x40000400;
    t->frame.extended = (t->frame.extended & ~0x00040301u) | 0x10000;
    t->frame.x = t->frame.y = 0;
    page->hwnd = build_dialog(page->info.instance, t, s->hwnd, page->info.proc, (uintptr_t)page->extra, 0);
    if (!page->hwnd) return 0;
    place_page(s, page);
    return 1;
}

static u32 index_of(const Sheet *s, uintptr_t key, int kind) { // 0 handle, 1 template, 2 window
    for (u32 i = 0; i < s->count; ++i) {
        const SheetPage *p = s->page[i];
        if ((kind == 0 ? (uintptr_t)p : kind == 1 ? (uintptr_t)p->info.template : p->hwnd) == key) return i;
    }
    return UINT32_MAX;
}

static uintptr_t sheet_button(const Sheet *s, int id) { return GetDlgItem(s->hwnd, id); }
static void show_button(const Sheet *s, int id, int visible) {
    uintptr_t h = sheet_button(s, id);
    if (h) ShowWindow(h, visible ? 5 : 0);
}
static void enable_button(const Sheet *s, int id, int enabled) {
    uintptr_t h = sheet_button(s, id);
    if (h) EnableWindow(h, enabled);
}
static void default_button(const Sheet *s, int id) { SetWindowLongPtrW(s->hwnd, 24, 0x534b0000u | (u32)id); }
static void wizard_buttons(const Sheet *s, u32 flags) {
    int finish = !!(flags & 12), both = !!(s->info.flags & SHEET_HAS_FINISH);
    enable_button(s, ID_BACK, flags & 1);
    enable_button(s, ID_NEXT, flags & 2);
    enable_button(s, ID_FINISH, (flags & 4) || (both && !(flags & 8)));
    show_button(s, ID_NEXT, both || !finish);
    show_button(s, ID_FINISH, both || finish);
    default_button(s, finish ? ID_FINISH : ID_NEXT);
}

// The header consists of native controls, so it follows the desktop theme.
static void show_header(const Sheet *s) {
    if (!s->header || s->current >= s->count) return;
    const SheetPage *page = s->page[s->current];
    int visible = with_header(s, page);
    if (visible) {
        SetWindowTextW(sheet_button(s, ID_HEADING), page->heading ? page->heading : L"");
        SetWindowTextW(sheet_button(s, ID_SUBHEADING), page->subheading ? page->subheading : L"");
    }
    for (int id = ID_HEADING; id <= ID_UNDERLINE; ++id) show_button(s, id, visible);
}
static void sheet_title(Sheet *s) {
    const SheetPage *page = s->page[s->current];
    if (s->wizard && page->title) SetWindowTextW(s->hwnd, page->title);
}
static void focus_page(Sheet *s, SheetPage *page) {
    uintptr_t first = GetNextDlgTabItem(page->hwnd, 0, 0);
    uintptr_t wanted = (uintptr_t)notify_page(s, page, PAGE_FOCUS, (intptr_t)first);
    if (wanted && IsWindow(wanted) && dialog_contains(page->hwnd, wanted)) first = wanted;
    if (!first) first = s->wizard ? sheet_button(s, ID_NEXT) : s->tabs;
    if (first) SetFocus(first);
}

// Moves to a page. A page can refuse to be left or to be shown.
static int show_page(Sheet *s, u32 next) {
    if (next >= s->count || s->switching) return 0;
    u32 old = s->current;
    if (old < s->count && old == next) return 1;
    if (old < s->count && notify_page(s, s->page[old], PAGE_LEAVE, 0)) return 0;
    int back = old < s->count && next < old, shown = 0;
    s->switching = 1;
    for (u32 tries = 0; tries <= s->count && next < s->count; ++tries) {
        SheetPage *page = s->page[next];
        if (!open_page(s, page)) {
            if (back ? !next : next + 1 >= s->count) break;
            next = back ? next - 1 : next + 1;
            continue;
        }
        s->current = next;
        if (s->tabs) SendMessageW(s->tabs, 0x130c, next, 0); // TCM_SETCURSEL before PSN_SETACTIVE
        if (s->wizard) wizard_buttons(s, (next ? 1 : 0) | 2);
        s->switching = 0; // the page may set the buttons or ask for another page
        intptr_t answer = notify_page(s, page, PAGE_SHOWN, 0);
        if (s->closed) return 1;
        s->switching = 1;
        if (!answer) {
            shown = 1;
            break;
        }
        next = answer == -1 ? (back ? next - 1 : next + 1) : index_of(s, (uintptr_t)answer, 1);
    }
    s->switching = 0;
    if (!shown) {
        s->current = old;
        if (s->tabs && old < s->count) SendMessageW(s->tabs, 0x130c, old, 0); // TCM_SETCURSEL
        return 0;
    }
    SheetPage *page = s->page[s->current];
    if (old < s->count && old != s->current && s->page[old]->hwnd) ShowWindow(s->page[old]->hwnd, 0);
    enable_button(s, ID_HELP, page->info.flags & PAGE_HELP);
    sheet_title(s);
    show_header(s);
    ShowWindow(page->hwnd, 5);
    if (IsWindowVisible(s->hwnd)) focus_page(s, page);
    return 1;
}

static void close_sheet(Sheet *s, intptr_t result) {
    if (s->result < 2 || !result) s->result = result;
    s->closed = 1;
    // The program destroys a modeless sheet when no page is current any more.
    if (!(s->info.flags & SHEET_MODELESS)) EndDialog(s->hwnd, (uintptr_t)s->result);
}

static void mark_changed(Sheet *s, u32 index, int changed) {
    int any = 0;
    if (index < s->count) s->page[index]->changed = changed;
    for (u32 i = 0; i < s->count; ++i) any |= s->page[i]->changed;
    enable_button(s, ID_APPLY, any);
}

static int apply_sheet(Sheet *s, int closing) {
    if (s->current >= s->count || notify_page(s, s->page[s->current], PAGE_LEAVE, 0)) return 0;
    for (u32 i = 0; i < s->count; ++i) {
        intptr_t answer = notify_page(s, s->page[i], PAGE_APPLY, closing);
        if (answer != 1 && answer != 2) continue; // PSNRET_INVALID, PSNRET_INVALID_NOCHANGEPAGE
        if (answer == 1 && i != s->current) show_page(s, i);
        else notify_page(s, s->page[s->current], PAGE_SHOWN, 0);
        return 0;
    }
    s->applied = 1;
    for (u32 i = 0; i < s->count; ++i) s->page[i]->changed = 0;
    if (closing) {
        close_sheet(s, 1);
    } else {
        enable_button(s, ID_APPLY, 0);
        notify_page(s, s->page[s->current], PAGE_SHOWN, 0);
    }
    return 1;
}

static void cancel_sheet(Sheet *s, int by_frame) {
    if (s->current < s->count && notify_page(s, s->page[s->current], PAGE_CANCEL, 0)) return;
    for (u32 i = 0; i < s->count; ++i) notify_page(s, s->page[i], PAGE_RESET, by_frame);
    close_sheet(s, s->applied);
}

static int sheet_command(Sheet *s, u32 id) {
    if (s->closed || s->current >= s->count) return 0;
    SheetPage *page = s->page[s->current];
    static const u16 pressed[] = {ID_BACK, ID_NEXT, ID_FINISH, 1, ID_APPLY, 2, ID_HELP};
    u32 button = 0;
    while (button < 7 && pressed[button] != id) ++button;
    if (button == 7) return 0;
    if (id == 1 && s->wizard) return 0;
    uintptr_t h = sheet_button(s, (int)id);
    if (h && !IsWindowEnabled(h)) return 1;
    if ((s->info.flags & SHEET_CALLBACK) && s->info.callback) s->info.callback(s->hwnd, 3, button);
    intptr_t answer;
    switch (id) {
    case ID_BACK:
    case ID_NEXT:
        answer = notify_page(s, page, id == ID_NEXT ? PAGE_NEXT : PAGE_BACK, 0);
        if (answer == -1 || s->closed) break;
        show_page(s, answer ? index_of(s, (uintptr_t)answer, 1) : id == ID_NEXT ? s->current + 1 : s->current - 1);
        break;
    case ID_FINISH:
        answer = notify_page(s, page, PAGE_FINISH, 0);
        if (!answer) close_sheet(s, 1);
        else if (dialog_contains(page->hwnd, (uintptr_t)answer)) SetFocus((uintptr_t)answer);
        break;
    case 1: apply_sheet(s, 1); break;
    case ID_APPLY: apply_sheet(s, 0); break;
    case 2: cancel_sheet(s, 0); break;
    case ID_HELP: notify_page(s, page, PAGE_ASK_HELP, 0); break;
    }
    return 1;
}

static void insert_tab(Sheet *s, u32 at) {
    if (!s->tabs) return;
    const u16 *title = s->page[at]->title;
    Template *t = title ? NULL : page_template(s->page[at]);
    struct { u32 mask, state, state_mask; const u16 *text; int size, image; uintptr_t param; } item = {
        .mask = 1, .text = title ? title : t ? t->frame.title : L""};
    SendMessageW(s->tabs, 0x133e, at, (uintptr_t)&item); // TCM_INSERTITEMW
    if (t) free(t);
}
static int insert_page(Sheet *s, u32 at, uintptr_t handle) {
    if (s->count >= SHEET_PAGES) return fail(8);
    SheetPage *page = take_page(handle);
    if (!page) return 0;
    if (at > s->count) at = s->count;
    for (u32 i = s->count++; i > at; --i) s->page[i] = s->page[i - 1];
    s->page[at] = page;
    if (s->current < s->count - 1 && s->current >= at) ++s->current;
    insert_tab(s, at);
    return 1;
}
static void remove_page(Sheet *s, u32 at) {
    if (at >= s->count) return;
    SheetPage *page = s->page[at];
    if (at == s->current) {
        if (s->count > 1) show_page(s, at + 1 < s->count ? at + 1 : at - 1);
        if (s->current == at) s->current = UINT32_MAX;
    }
    for (u32 i = at + 1; i < s->count; ++i) s->page[i - 1] = s->page[i];
    --s->count;
    if (s->current != UINT32_MAX && s->current > at) --s->current;
    if (s->tabs) SendMessageW(s->tabs, 0x1308, at, 0); // TCM_DELETEITEM
    if (page->hwnd) DestroyWindow(page->hwnd);
    release_page(page);
}

static void free_sheet(Sheet *s) {
    for (u32 i = 0; i < s->count; ++i) {
        if (s->page[i]->hwnd && IsWindow(s->page[i]->hwnd)) DestroyWindow(s->page[i]->hwnd);
        release_page(s->page[i]);
    }
    if (s->title_font) DeleteObject(s->title_font);
    if (s->own_bitmap) DeleteObject(s->bitmap);
    free(s);
}

static void set_page_text(Sheet *s, u32 index, uintptr_t text, int sub) {
    if (index >= s->count) return;
    SheetPage *page = s->page[index];
    replace_text(sub ? &page->subheading : &page->heading, sheet_text(page->info.instance, (const u16 *)text));
    if (index == s->current) show_header(s);
}

static uintptr_t sheet_message(Sheet *s, u32 m, uintptr_t w, uintptr_t l, int *handled) {
    *handled = 1;
    switch (m) {
    case 0x465: return (uintptr_t)show_page(s, l ? index_of(s, l, 0) : (u32)w); // PSM_SETCURSEL
    case 0x466: remove_page(s, l ? index_of(s, l, 0) : (u32)w); return 0;
    case 0x467: return (uintptr_t)insert_page(s, s->count, l);
    case 0x468:
    case 0x46d:
        mark_changed(s, index_of(s, w, 2), m == 0x468);
        return 0;
    case 0x469: if (s->result < 2) s->result = 2; return 0; // ID_PSRESTARTWINDOWS
    case 0x46a: s->result = 3; return 0;                    // ID_PSREBOOTSYSTEM
    case 0x46b: // PSM_CANCELTOCLOSE
        enable_button(s, 2, 0);
        SetWindowTextW(sheet_button(s, 1), (GetUserDefaultUILanguage() & 0x3ff) == 7 ? L"Schlie\u00dfen" : L"Close");
        return 0;
    case 0x46c: // PSM_QUERYSIBLINGS
        for (u32 i = 0; i < s->count; ++i) {
            uintptr_t answer = s->page[i]->hwnd ? SendMessageW(s->page[i]->hwnd, m, w, l) : 0;
            if (answer) return answer;
        }
        return 0;
    case 0x46e: return (uintptr_t)apply_sheet(s, 0);
    case 0x470: wizard_buttons(s, (u32)l); return 0;
    case 0x471: { // PSM_PRESSBUTTON
        static const u16 ids[] = {ID_BACK, ID_NEXT, ID_FINISH, 1, ID_APPLY, 2, ID_HELP};
        if (w < 7) sheet_command(s, ids[w]);
        return 0;
    }
    case 0x472: return (uintptr_t)show_page(s, index_of(s, l, 1));
    case 0x474: return s->tabs;
    case 0x475: return (uintptr_t)IsDialogMessageW(s->hwnd, (const WinMessage *)l);
    case 0x476: return s->closed || s->current >= s->count ? 0 : s->page[s->current]->hwnd;
    case 0x477: return (uintptr_t)insert_page(s, w <= UINT16_MAX ? (u32)w : index_of(s, w, 0) + 1, l);
    case 0x478: { // PSM_SETTITLEW
        u16 *text = sheet_text(s->info.instance, (const u16 *)l);
        if (text) SetWindowTextW(s->hwnd, text), free(text);
        return 0;
    }
    case 0x479: // PSM_SETFINISHTEXTW
        wizard_buttons(s, 4);
        show_button(s, ID_BACK, 0);
        if (l) SetWindowTextW(sheet_button(s, ID_FINISH), (const u16 *)l);
        return 0;
    case 0x47e: set_page_text(s, (u32)w, l, 0); return 0;
    case 0x480: set_page_text(s, (u32)w, l, 1); return 0;
    case 0x481: return (uintptr_t)(int)index_of(s, w, 2);
    case 0x482: return w < s->count ? s->page[w]->hwnd : 0;
    case 0x483: return (uintptr_t)(int)index_of(s, l, 0);
    case 0x484: return w < s->count ? (uintptr_t)s->page[w] : 0;
    case 0x485: return (uintptr_t)(int)index_of(s, l, 1);
    case 0x486: return w < s->count ? (uintptr_t)s->page[w]->info.template : 0;
    case 0x487: return (uintptr_t)s->result;
    case 0x489: SetWindowTextW(sheet_button(s, ID_NEXT), (const u16 *)l); return 0;
    case 0x48a: // PSM_SHOWWIZBUTTONS
    case 0x48b: { // PSM_ENABLEWIZBUTTONS
        static const struct { u16 bit, id; } map[] = {{1, ID_BACK}, {2, ID_NEXT}, {4, ID_FINISH}, {16, 2}};
        for (unsigned i = 0; i < 4; ++i)
            if (l & map[i].bit) (m == 0x48a ? show_button : enable_button)(s, map[i].id, !!(w & map[i].bit));
        return 0;
    }
    case 0x48c: { // PSM_SETBUTTONTEXTW
        int id = w == 1 ? ID_BACK : w == 2 ? ID_NEXT : w == 4 ? ID_FINISH : w == 16 ? 2 : 0;
        if (id) SetWindowTextW(sheet_button(s, id), (const u16 *)l);
        return 0;
    }
    }
    *handled = 0;
    return 0;
}

static uintptr_t sheet_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    Sheet *s = (Sheet *)GetWindowLongPtrW(h, 16);
    if (!s) return 0;
    switch (m) {
    case 0x02:
        SetWindowLongPtrW(h, 16, 0);
        free_sheet(s);
        return 0;
    case 0x10: if (!s->closed) cancel_sheet(s, 1); return 1;
    case 0x111:
        return !(w >> 16 & 0xffff) && sheet_command(s, (u32)w & 0xffff);
    case 0x4e: {
        const struct { uintptr_t from, id; int code; } *note = (const void *)l;
        if (!s->tabs || !note || note->from != s->tabs || note->code != -551) return 0; // TCN_SELCHANGE
        u32 next = (u32)SendMessageW(s->tabs, 0x130b, 0, 0);
        if (!s->switching && next != s->current && !show_page(s, next) && s->current < s->count)
            SendMessageW(s->tabs, 0x130c, s->current, 0);
        return 1;
    }
    }
    if (m < 0x465 || m > 0x48c) return 0;
    int handled;
    uintptr_t result = sheet_message(s, m, w, l, &handled);
    if (handled && IsWindow(h)) SetWindowLongPtrW(h, 0, result);
    return (uintptr_t)handled;
}

static int measure_sheet(Sheet *s) {
    int w = 0, h = 0, iw = 0, ih = 0;
    for (u32 i = 0; i < s->count; ++i) {
        Template *t = page_template(s->page[i]);
        if (!t) return 0;
        int ux, uy;
        uintptr_t font = dialog_units(t, 0, &ux, &uy);
        if (font) DeleteObject(font);
        int pw = dialog_pixel(t->frame.w, ux), ph = dialog_pixel(t->frame.h, uy);
        int *bw = with_header(s, s->page[i]) ? &iw : &w, *bh = with_header(s, s->page[i]) ? &ih : &h;
        if (pw > *bw) *bw = pw;
        if (ph > *bh) *bh = ph;
        free(t);
    }
    int unit = s->unit, gap = dialog_pixel(7, unit), side = dialog_pixel(s->header ? 21 : 7, unit);
    int left = s->modern ? 0 : gap, top = left;
    if (iw + 2 * side > w && iw) w = iw + 2 * side;
    if (ih + s->header + 2 * gap > h && ih) h = ih + s->header + 2 * gap;
    int least = dialog_pixel(s->wizard ? 240 : 200, unit);
    if (w < least) w = least;
    if (!s->wizard) top += dialog_pixel(15, unit);
    s->area[0] = left;
    s->area[1] = top;
    s->area[2] = left + w;
    s->area[3] = top + h;
    s->inner[0] = left + side;
    s->inner[1] = s->header + gap;
    s->inner[2] = left + w - side;
    s->inner[3] = top + h - gap;
    return w < 8192 && h < 8192;
}

static uintptr_t header_control(Sheet *s, int id, u32 style, int x, int y, int w, int h) {
    return CreateWindowExW(0, (uintptr_t)L"Static", L"", 0x40000000 | style, x, y, w, h, s->hwnd, (uintptr_t)id,
                           s->info.instance, NULL);
}
static int header_controls(Sheet *s, int width) {
#define SHEET_PX(v) dialog_pixel(v, s->unit)
    struct { int type, w, h, stride; u16 planes, bits; void *data; } picture = {0};
    int right = width - SHEET_PX(7);
    if (s->bitmap && GetObjectW(s->bitmap, sizeof picture, &picture) && picture.w > 0 && picture.h > 0) {
        right -= picture.w;
        uintptr_t h = header_control(s, ID_PICTURE, 0x0e, right, (s->header - picture.h) / 2, picture.w, picture.h);
        if (!h) return 0;
        SendMessageW(h, 0x172, 0, s->bitmap); // STM_SETIMAGE
        right -= SHEET_PX(4);
    }
    int x = SHEET_PX(11), indent = SHEET_PX(18);
    uintptr_t title = header_control(s, ID_HEADING, 0x8c, x, SHEET_PX(5), right - x, SHEET_PX(11));
    if (title && s->title_font) SendMessageW(title, 0x30, s->title_font, 0);
    return title && header_control(s, ID_SUBHEADING, 0x80, indent, SHEET_PX(17), right - indent,
                                   s->header - SHEET_PX(18)) &&
           header_control(s, ID_UNDERLINE, 0x10, 0, s->header, width, 2);
#undef SHEET_PX
}

static int sheet_controls(Sheet *s, int width, int height) {
    static const u16 *const text[2][7] = {
        {L"< &Back", L"&Next >", L"&Finish", L"OK", L"&Apply", L"Cancel", L"Help"},
        {L"< &Zur\u00fcck", L"&Weiter >", L"&Fertig stellen", L"OK", L"\u00dcber&nehmen", L"Abbrechen", L"Hilfe"}};
    static const u16 ids[] = {ID_BACK, ID_NEXT, ID_FINISH, 1, ID_APPLY, 2, ID_HELP};
    int german = (GetUserDefaultUILanguage() & 0x3ff) == 7, gap = dialog_pixel(7, s->unit);
    int w = dialog_pixel(56, s->unit), h = dialog_pixel(15, s->unit), x = width - gap - w, help = 0;
    for (u32 i = 0; i < s->count; ++i) help |= s->page[i]->info.flags & PAGE_HELP;
    // From right to left, so that the order on screen is the usual one. The
    // tab order follows creation, therefore positions are computed first.
    int place[7];
    for (int i = 0; i < 7; ++i) place[i] = -1;
    if (help || (s->info.flags & SHEET_HELP)) place[6] = x, x -= w + gap / 2;
    if (!s->wizard && !(s->info.flags & SHEET_NO_APPLY)) place[4] = x, x -= w + gap / 2;
    place[5] = x, x -= w + gap;
    if (s->wizard) {
        place[2] = x;
        if (s->info.flags & SHEET_HAS_FINISH) x -= w + gap / 2;
        place[1] = x, x -= w;
        place[0] = x;
    } else {
        place[3] = x + gap / 2;
    }
    if (s->header && !header_controls(s, width)) return 0;
    if (s->wizard && !header_control(s, ID_LINE, 0x10000010, 0, s->area[3], width, 2)) return 0;
    // Wizard pages query PSM_GETTABCONTROL during initialization too.
    // Keep the page list available without showing it or taking keyboard focus.
    u32 tab_style = s->wizard ? 0x44000000 : 0x54010000;
    s->tabs = CreateWindowExW(0, (uintptr_t)L"SysTabControl32", L"", tab_style, gap / 2, gap / 2, width - gap,
                              s->area[3] - gap / 2, s->hwnd, ID_TABS, s->info.instance, NULL);
    if (!s->tabs) return 0;
    for (u32 i = 0; i < s->count; ++i) insert_tab(s, i);
    for (int i = 0; i < 7; ++i)
        if (place[i] >= 0 && !CreateWindowExW(0, (uintptr_t)L"Button", text[german][i],
                (i == 2 && !(s->info.flags & SHEET_HAS_FINISH) ? 0x40010000 : 0x50010000), place[i],
                height - gap - h, w, h, s->hwnd, ids[i], s->info.instance, NULL)) return 0;
    enable_button(s, ID_APPLY, 0);
    default_button(s, s->wizard ? ID_NEXT : 1);
    return 1;
}

static uintptr_t open_sheet(Sheet *s) {
    int width, height, client[4], outer[4];
    s->unit = (16 * dialog_dpi(0) + 48) / 96;
    if (s->modern && (s->info.flags & SHEET_HEADER)) s->header = dialog_pixel(36, s->unit);
    if (!measure_sheet(s)) return 0;
    width = s->area[2] + s->area[0];
    height = s->area[3] + dialog_pixel(29, s->unit);

    // Programs adjust the styles of the frame through its template.
    struct { u32 style, extended; u16 count; short x, y, w, h; u16 menu, cls, title; } frame = {
        .style = 0x80c80080, .extended = 0x10000, .w = (short)(width * 8 / s->unit), .h = (short)(height * 8 / s->unit)};
    if ((s->info.flags & SHEET_CALLBACK) && s->info.callback) s->info.callback(0, 2, (uintptr_t)&frame);
    u16 *caption = sheet_text(s->info.instance, s->info.caption);
    int x = (GetSystemMetrics(0) - width) / 2, y = (GetSystemMetrics(1) - height) / 2;
    if (s->info.parent && IsWindowVisible(s->info.parent) && GetWindowRect(s->info.parent, outer)) {
        x = outer[0] + (outer[2] - outer[0] - width) / 2;
        y = outer[1] + (outer[3] - outer[1] - height) / 2;
    }
    if (x < 0) x = 0;
    if (y < 0) y = 0;
    uintptr_t atom = dialog_atom();
    uintptr_t h = atom ? CreateWindowExW(frame.extended, atom, caption ? caption : L"", frame.style & ~0x10000000u,
                                         x, y, width, height, s->info.parent, 0, s->info.instance, NULL) : 0;
    if (caption) free(caption);
    if (!h) return 0;
    if (GetClientRect(h, client) && (client[2] != width || client[3] != height))
        SetWindowPos(h, 0, 0, 0, 2 * width - client[2], 2 * height - client[3], 0x16);
    s->hwnd = h;
    enter();
    Window64 *b = binding(h);
    if (b) b->dialog_unit = b->dialog_unit_y = s->unit, b->modal_state = !(s->info.flags & SHEET_MODELESS);
    leave();
    if (s->header) {
        struct { int height, rest[3], weight; u8 kind[8]; u16 face[32]; } font = {0};
        if (GetObjectW(GetStockObject(17), sizeof font, &font)) {
            font.weight = 700;
            s->title_font = CreateFontIndirectW(&font);
        }
        s->own_bitmap = s->info.bitmap && !(s->info.flags & SHEET_BITMAP);
        s->bitmap = s->own_bitmap ? LoadBitmapW(s->info.instance, (const u16 *)s->info.bitmap) : s->info.bitmap;
        if (!s->bitmap) s->own_bitmap = 0;
    }
    int ready = sheet_controls(s, width, height);
    // From here on WM_DESTROY releases the sheet.
    SetWindowLongPtrW(h, 16, (uintptr_t)s);
    SetWindowLongPtrW(h, 8, (uintptr_t)sheet_proc);
    if (ready && (s->info.flags & SHEET_CALLBACK) && s->info.callback) s->info.callback(h, 1, 0); // PSCB_INITIALIZED
    for (u32 i = 0; ready && i < s->count; ++i)
        if (s->page[i]->info.flags & PAGE_PREMATURE) open_page(s, s->page[i]);
    u32 start = (u32)s->info.start;
    if (s->info.flags & SHEET_START_NAME) start = index_of(s, s->info.start, 1);
    if (ready && IsWindow(h) && (show_page(s, start < s->count ? start : 0) || show_page(s, 0))) return h;
    if (IsWindow(h)) DestroyWindow(h);
    s->hwnd = UINTPTR_MAX; // tells the caller that the sheet is gone
    return 0;
}

intptr_t WIN(PropertySheetW, 4) PropertySheetW(const SheetInfo *info) {
    if (!info || info->size < SHEET_BASIC || !info->count || info->count > SHEET_PAGES || !info->pages) {
        fail(87);
        return -1;
    }
    Sheet *s = malloc(sizeof *s);
    if (!s) return fail(8), -1;
    __builtin_memset(s, 0, sizeof *s);
    __builtin_memcpy(&s->info, info, info->size < sizeof s->info ? info->size : sizeof s->info);
    s->current = UINT32_MAX;
    u32 flags = info->flags;
    s->modern = !!(flags & (SHEET_WIZARD97 | SHEET_AERO));
    s->wizard = s->modern || (flags & (SHEET_WIZARD | SHEET_LITE));
    const u8 *at = info->pages;
    int complete = 1;
    for (u32 i = 0; i < info->count; ++i) {
        SheetPage *page = flags & SHEET_ITEMS ? new_page((const PageInfo *)at) : take_page(((const uintptr_t *)at)[i]);
        if (flags & SHEET_ITEMS) at += ((const PageInfo *)at)->size;
        if (page) s->page[s->count++] = page;
        else complete = 0;
    }
    uintptr_t parent = info->parent;
    if (!complete || (parent && !IsWindow(parent))) {
        free_sheet(s);
        return complete ? (fail(1400), -1) : -1;
    }
    int restore = !(flags & SHEET_MODELESS) && parent && IsWindowEnabled(parent);
    if (restore) EnableWindow(parent, 0);
    intptr_t result = -1;
    uintptr_t h = open_sheet(s);
    if (!h && s->hwnd != UINTPTR_MAX) free_sheet(s);
    if (h && (flags & SHEET_MODELESS)) {
        ShowWindow(h, 5);
        result = (intptr_t)h;
    } else if (h) {
        result = (intptr_t)run_dialog(h);
    }
    if (restore && IsWindow(parent)) EnableWindow(parent, 1);
    return result;
}
