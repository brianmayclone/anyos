// SPDX-License-Identifier: MIT
// PE32 modal wizard sheets reuse the native dialog host and its child sessions.
// The page descriptor can include application data beyond PROPSHEETPAGEW.
typedef u32 (__stdcall *PageCallback)(u32, u32, u32 *);
typedef int (__stdcall *SheetCallback)(u32, u32, u32);
// PROPSHEETPAGEW V1, in particular pfnCallback precedes pcRefParent.
enum { PAGE_CALLBACK = 8, PAGE_PARENT_REFS = 9 };
typedef struct {
    u32 busy, hwnd;
    u32 *descriptor;
} SheetPage;

static SheetPage page_handles[32];
static void page_release(SheetPage *page) {
    u32 *desc = page->descriptor;
    page->descriptor = NULL;
    if ((desc[1] & 0x80) && desc[PAGE_CALLBACK])
        ((PageCallback)desc[PAGE_CALLBACK])(0, 1, desc); // PSPCB_RELEASE
    if ((desc[1] & 0x40) && desc[PAGE_PARENT_REFS])
        __atomic_sub_fetch((u32 *)desc[PAGE_PARENT_REFS], 1, __ATOMIC_RELAXED);
    free(desc);
    page->hwnd = 0;
    __atomic_store_n(&page->busy, 0, __ATOMIC_RELEASE);
}

u32 WIN(CreatePropertySheetPageW, 4) CreatePropertySheetPageW(const u32 *src) {
    if (!src || src[0] < 40 || src[0] > 65536 || !src[3] || !src[6]) {
        SetLastError(87);
        return 0;
    }
    if (src[1] & 1) { // PSP_DLGINDIRECT has no resource size.
        SetLastError(50);
        return 0;
    }
    for (unsigned i = 0; i < sizeof page_handles / sizeof *page_handles; ++i) {
        SheetPage *page = &page_handles[i];
        u32 unused = 0;
        if (!__atomic_compare_exchange_n(&page->busy, &unused, 2, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
            continue;
        u32 *desc = malloc(src[0]);
        if (!desc) {
            __atomic_store_n(&page->busy, 0, __ATOMIC_RELEASE);
            SetLastError(8);
            return 0;
        }
        __builtin_memcpy(desc, src, src[0]);
        page->descriptor = desc;
        if ((desc[1] & 0x40) && desc[PAGE_PARENT_REFS])
            __atomic_add_fetch((u32 *)desc[PAGE_PARENT_REFS], 1, __ATOMIC_RELAXED);
        if ((desc[1] & 0x80) && desc[PAGE_CALLBACK])
            ((PageCallback)desc[PAGE_CALLBACK])(0, 0, desc); // PSPCB_ADDREF
        __atomic_store_n(&page->busy, 1, __ATOMIC_RELEASE);
        return U(page);
    }
    SetLastError(8);
    return 0;
}

static SheetPage *page_take(u32 h) {
    u32 available = 1;
    if (h >= U(page_handles) && h - U(page_handles) < sizeof page_handles &&
        (h - U(page_handles)) % sizeof(SheetPage) == 0 &&
        __atomic_compare_exchange_n(&((SheetPage *)h)->busy, &available, 2, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
        return PTR(h);
    SetLastError(6);
    return NULL;
}
int WIN(DestroyPropertySheetPage, 4) DestroyPropertySheetPage(u32 h) {
    SheetPage *page = page_take(h);
    if (!page) return 0;
    page_release(page);
    return 1;
}

typedef struct {
    u32 hwnd, count, current;
    SheetCallback callback;
    SheetPage *page[16];
} Wizard;

static int page_template(SheetPage *page, Template *t) {
    u32 *desc = page->descriptor;
    u32 len = 0, ptr = wxe_call(0x2a2, desc[2], 5, desc[3], U(&len));
    if (!ptr || len > 1024 * 1024 || len > UINT32_MAX - ptr)
        return 0;
    Reader r = {PTR(ptr), len, 0};
    return parse(r, t);
}

static int page_create(Wizard *sheet, SheetPage *page) {
    if (page->hwnd) return 1;
    u32 *desc = page->descriptor;
    if ((desc[1] & 0x80) && desc[PAGE_CALLBACK] && !((PageCallback)desc[PAGE_CALLBACK])(0, 2, desc))
        return 0;
    Template *t = malloc(sizeof *t);
    if (!t) return 0;
    int ok = page_template(page, t);
    if (ok) {
        t->frame.style = 0x40000400; // WS_CHILD | DS_CONTROL
        t->frame.x = t->frame.y = 0;
        ok = 0;
        for (unsigned i = 0; i < sizeof pages / sizeof pages[0]; ++i) {
            if (pages[i].hwnd) continue;
            pages[i] = (Session){.result = -1, .proc = PTR(desc[6]), .parent = sheet->hwnd};
            if (modal(t, &pages[i], desc[2], U(desc)) == -1)
                close_session(&pages[i]);
            else {
                page->hwnd = pages[i].hwnd;
                ok = 1;
            }
            break;
        }
    }
    free(t);
    return ok;
}

u32 __stdcall SetWindowLongW(u32, int, u32);
static int page_notify(Wizard *sheet, SheetPage *page, int code) {
    // PSHNOTIFY, followed by DWLP_MSGRESULT if the dialog handled WM_NOTIFY.
    u32 info[] = {sheet->hwnd, 0, (u32)code, 0};
    SetWindowLongW(page->hwnd, 0, 0);
    DialogProc proc = window_proc(page->hwnd);
    if (!proc || !proc(page->hwnd, 0x4e, 0, U(info))) return 0;
    return GetWindowLongW(page->hwnd, 0);
}

enum { WIZ_BACK = 0x3023, WIZ_NEXT, WIZ_FINISH };
static void wizard_buttons(u32 hwnd, u32 flags) {
    u32 back = GetDlgItem(hwnd, WIZ_BACK), next = GetDlgItem(hwnd, WIZ_NEXT);
    u32 finish = GetDlgItem(hwnd, WIZ_FINISH);
    EnableWindow(back, !!(flags & 1));
    EnableWindow(next, !!(flags & 2));
    EnableWindow(finish, !!(flags & 4));
    ShowWindow(next, flags & 12 ? 0 : 5);
    ShowWindow(finish, flags & 12 ? 5 : 0);
    active->default_id = flags & 12 ? WIZ_FINISH : WIZ_NEXT;
}

static u32 page_index(Wizard *sheet, u32 key, int by_id) {
    for (u32 i = 0; i < sheet->count; i++)
        if ((by_id ? sheet->page[i]->descriptor[3] : U(sheet->page[i])) == key)
            return i;
    return UINT32_MAX;
}

static int page_activate(Wizard *sheet, u32 next) {
    if (next >= sheet->count) return 0;
    u32 old = sheet->current;
    if (old < sheet->count && page_notify(sheet, sheet->page[old], -201)) return 0;
    for (u32 tries = 0; tries < sheet->count && next < sheet->count; tries++) {
        SheetPage *page = sheet->page[next];
        if (!page_create(sheet, page)) break;
        sheet->current = next;
        wizard_buttons(sheet->hwnd, (next ? 1 : 0) | (next + 1 == sheet->count ? 4 : 2));
        int result = page_notify(sheet, page, -200); // PSN_SETACTIVE
        if (!result) {
            if (old < sheet->count && old != next) ShowWindow(sheet->page[old]->hwnd, 0);
            ShowWindow(page->hwnd, 5);
            return 1;
        }
        next = result == -1 ? (next < old && old < sheet->count ? next - 1 : next + 1)
                            : page_index(sheet, result, 1);
    }
    sheet->current = old;
    return 0;
}

static Wizard *current_sheet;
static int __stdcall wizard_proc(u32 h, u32 msg, u32 w, u32 l) {
    Wizard *sheet = current_sheet;
    if (msg == 0x110) {
        sheet->hwnd = h;
        if (sheet->callback) sheet->callback(h, 1, 0);
        for (u32 i = 0; i < sheet->count; ++i)
            if ((sheet->page[i]->descriptor[1] & 0x400) && !page_create(sheet, sheet->page[i]))
                return EndDialog(h, -1);
        if (!page_activate(sheet, l)) EndDialog(h, -1);
        return 1;
    }
    if (msg == 0x470) { wizard_buttons(h, l); return 1; }
    if (msg == 0x478) return SetWindowTextW(h, PTR(l));
    if (msg == 0x479) {
        wizard_buttons(h, 4);
        return SetWindowTextW(GetDlgItem(h, WIZ_FINISH), PTR(l));
    }
    if (sheet->current >= sheet->count) return 0;
    SheetPage *page = sheet->page[sheet->current];
    switch (msg) {
    case 0x476: return page->hwnd;
    case 0x465: return page_activate(sheet, l ? page_index(sheet, l, 0) : w);
    case 0x472: return page_activate(sheet, page_index(sheet, l, 1));
    case 0x471: // PSM_PRESSBUTTON
        if (w == 5) w = 2;
        else if (w < 3) w += WIZ_BACK;
        else return 0;
        break;
    case 0x10: w = 2; break;
    case 0x111: w &= 65535; break;
    default: return 0;
    }
    if (w == 2) {
        if (page_notify(sheet, page, -209)) return 1;
        for (u32 i = 0; i < sheet->count; i++)
            if (sheet->page[i]->hwnd) page_notify(sheet, sheet->page[i], -203);
        EndDialog(h, 0);
    } else if (w == WIZ_FINISH) {
        if (!page_notify(sheet, page, -208)) EndDialog(h, 1);
    } else if (w == WIZ_BACK || w == WIZ_NEXT) {
        int result = page_notify(sheet, page, w == WIZ_NEXT ? -207 : -206);
        if (result != -1) page_activate(sheet, result ? page_index(sheet, result, 1) :
                                          w == WIZ_NEXT ? sheet->current + 1 : sheet->current - 1);
    } else return 0;
    return 1;
}

int WIN(PropertySheetW, 4) PropertySheetW(const u32 *header) {
    if (!header || header[0] < 40 || !header[6] || header[6] > 16 || !header[8]) {
        SetLastError(87);
        return -1;
    }
    if (active || current_sheet || !(header[1] & 0x01400020) || (header[1] & 0x448)) {
        SetLastError(50);
        return -1;
    }
    Wizard sheet = {.current = UINT32_MAX};
    if (header[1] & 0x100) sheet.callback = PTR(header[9]);
    int result = -1;
    const u32 *handles = PTR(header[8]);
    Template *t = malloc(sizeof *t);
    for (u32 i = 0; i < header[6]; i++) {
        SheetPage *page = page_take(handles[i]);
        if (page) sheet.page[sheet.count++] = page;
    }
    if (sheet.count != header[6] || !t) goto done;
    int width = 196, height = 0;
    for (u32 i = 0; i < sheet.count; ++i) {
        if (!page_template(sheet.page[i], t)) goto done;
        int w = MulDiv(t->frame.w, t->font, 8), h = MulDiv(t->frame.h, t->font, 8);
        if (w > width) width = w;
        if (h > height) height = h;
    }
    if (width > 2048 || height > 2018) goto done;
    const u16 *title = PTR(header[5]);
    u16 caption[256];
    if (header[5] && header[5] <= 65535) {
        extern int __stdcall LoadStringW(u32, u32, u16 *, int);
        if (!LoadStringW(header[3], header[5], caption, 256)) goto done;
        title = caption;
    }
    t->frame = (Item){.w = width, .h = height + 28, .style = 0x80c80000, .title = title};
    t->font = 8;
    t->count = 4;
    const u16 *labels[] = {L"< &Back", L"&Next >", L"&Finish", L"Cancel"};
    for (int i = 0; i < 4; ++i)
        t->items[i] = (Item){.class_name = L"Button", .title = labels[i],
            .id = i == 3 ? 2 : WIZ_BACK + i, .style = i == 2 ? 0x40010000 : 0x50010000,
            .x = width - (i == 0 ? 191 : i == 3 ? 65 : 128), .y = height + 5, .w = 58, .h = 17};
    Session session = {.result = -1, .proc = wizard_proc};
    current_sheet = &sheet;
    result = modal(t, &session, header[3], header[7]);
    close_session(&session);
    current_sheet = NULL;
done:
    for (u32 i = 0; i < sheet.count; ++i) page_release(sheet.page[i]);
    free(t);
    return result;
}
