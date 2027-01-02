// SPDX-License-Identifier: MIT
// Property sheets and wizards on 64 bit, driven by their own pages. Exits
// with 0. With an argument the wizard waits for the user instead.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
typedef H (*Proc)(H, U, H, H);
typedef struct {
    U size, flags; H instance; const void *template; H icon; const W *title; Proc proc; H param;
    U (*callback)(H, U, void *); U *references; const W *heading, *subheading; H context, bitmap;
    U mine;
} Page;
typedef struct {
    U size, flags; H parent, instance, icon; const W *caption; U count; H start; const void *pages;
    int (*callback)(H, U, H); H watermark, palette, bitmap;
} Sheet;
typedef struct { H from, id; int code; H detail; } Note;
typedef struct { H hwnd; U msg; H w, l; U rest[4]; } Msg;
#define API __declspec(dllimport)
API __declspec(noreturn) void ExitProcess(U);
API H GetModuleHandleW(const W *);
API H FindResourceW(H, const W *, const W *);
API U SizeofResource(H, H);
API H LoadResource(H, H);
API const void *LockResource(H);
API const W *GetCommandLineW(void);
API H CreatePropertySheetPageW(const Page *);
API int DestroyPropertySheetPage(H);
API intptr_t PropertySheetW(const Sheet *);
API H SetWindowLongPtrW(H, int, H);
API H GetWindowLongPtrW(H, int);
API H GetParent(H);
API H GetDlgItem(H, int);
API int IsWindow(H);
API int GetClientRect(H, int *);
API H CreateIconIndirect(const void *);
API int DestroyIcon(H);
API H CreateBitmap(int, int, U, U, const void *);
API int DeleteObject(H);
API int GetObjectW(H, int, void *);
API H CreateDialogIndirectParamW(H, const void *, H, Proc, H);
API int MapDialogRect(H, int *);
API int IsWindowEnabled(H);
API int DestroyWindow(H);
API int PostMessageW(H, U, H, H);
API H SendMessageW(H, U, H, H);
API int GetMessageW(Msg *, H, U, U);
API H DispatchMessageW(const Msg *);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
#define PRESS(h, b) PostMessageW(GetParent(h), 0x471, b, 0)

// Setup programs read the common-controls dialog font before building their pages.
static void check_sheet_font(H module, H id, U error) {
    static const W face[] = L"MS Shell Dlg";
    typedef struct {
        U style, extended;
        W count;
        short x, y, w, h;
        W menu, cls, title, points, font[sizeof face / sizeof *face];
    } Template;
    H info = FindResourceW(module, (const W *)id, (const W *)5); // RT_DIALOG
    CHECK(error, info && SizeofResource(module, info) >= sizeof(Template));
    H loaded = LoadResource(module, info);
    const Template *t = loaded ? LockResource(loaded) : 0;
    CHECK(error + 1, t && (t->style & 0x40) && !t->menu && !t->cls && !t->title && t->points == 8);
    for (U i = 0; i < sizeof face / sizeof *face; ++i)
        CHECK(error + 2, t->font[i] == face[i]);
}

typedef struct {
    U style, extended; W count; short x, y, w, h; W menu, cls, title[5]; // items start at a multiple of four, so texts fill their fields
    struct { U style, extended; short x, y, w, h; W id, cls[2], text[25]; W data; } item[2];
    struct { U style, extended; short x, y, w, h; W id, cls[2], image[2], data; } picture[2];
} Dialog;
static _Alignas(4) Dialog dialog = {0x90c80000, 0, 4, 0, 0, 240, 90, 0, 0, L"Page",
    {{0x50020000, 0, 10, 10, 200, 12, 100, {0xffff, 0x82}, L"Choose what to configure", 0},
     {0x50010003, 0, 10, 30, 200, 12, 101, {0xffff, 0x80}, L"Connect on every startup", 0}},
    // An icon and a bitmap by number. The program has neither, the dialog opens anyway.
    {{0x50000003, 0, 10, 55, 20, 20, 102, {0xffff, 0x82}, {0xffff, 0x6a7}, 0},
     {0x5000000e, 0, 50, 55, 20, 20, 103, {0xffff, 0x82}, {0xffff, 0x6a7}, 0}}};
static H icon, bitmap;

static U held, created, shown[3], left, applied, reset, references, stage, show, refusals, pressed;
static U event(H h, U m, void *p) {
    (void)h;
    if (m == 0) ++held;
    if (m == 1) --held;
    if (m == 2 && ((Page *)p)->mine == 0x1234) ++created;
    return 1;
}
static int frame(H h, U m, H l) {
    if (m == 1) CHECK(11, IsWindow(h) && !l);
    if (m == 1 && stage == 0) {
        H tabs = SendMessageW(h, 0x474, 0, 0); // PSM_GETTABCONTROL
        CHECK(41, tabs && GetParent(tabs) == h && SendMessageW(tabs, 0x1304, 0, 0) == 3);
        CHECK(42, !(GetWindowLongPtrW(tabs, -16) & 0x10010000)); // no WS_VISIBLE or WS_TABSTOP
    }
    if (m == 2) CHECK(12, !h && *(U *)l & 0x80000000);
    if (m == 3) pressed |= 1u << l;
    return 0;
}
static H page(H h, U m, H w, H l) {
    (void)w;
    if (m == 0x110) {
        const Page *p = (const Page *)l;
        CHECK(13, p->mine == 0x1234 && p->param < 3);
        SetWindowLongPtrW(h, 16, p->param);
        H symbol = GetDlgItem(h, 102), picture = GetDlgItem(h, 103);
        int size[4];
        CHECK(23, symbol && picture && !SendMessageW(symbol, 0x173, 1, 0) && !SendMessageW(picture, 0x173, 0, 0));
        CHECK(24, !SendMessageW(symbol, 0x172, 1, icon) && SendMessageW(symbol, 0x173, 1, 0) == icon);
        CHECK(25, SendMessageW(symbol, 0x170, icon, 0) == icon && SendMessageW(symbol, 0x171, 0, 0) == icon);
        CHECK(26, !SendMessageW(symbol, 0x172, 0, bitmap) && SendMessageW(symbol, 0x173, 1, 0) == icon);
        CHECK(27, !SendMessageW(picture, 0x172, 0, bitmap) && SendMessageW(picture, 0x173, 0, 0) == bitmap);
        // An empty child dialog yields the dialog units of its font.
        static _Alignas(4) const struct { U style, extended; W count; short at[4]; W none[3], points, face[10]; } empty = {
            0x40000044, 0, 0, {0}, {0}, 8, L"Segoe UI"};
        int unit[4] = {0, 0, 4, 8};
        H measure = CreateDialogIndirectParamW(0, &empty, h, 0, 0);
        CHECK(31, measure && MapDialogRect(measure, unit) && unit[2] >= 6 && unit[3] >= 12 && DestroyWindow(measure));
        // The sheet page has no DS_SETFONT, this dialog has. Its controls share the font.
        static const struct { U style, extended; W count; short at[4]; W none[3], points, face[10]; } plain = {
            0x40000044, 0, 0, {0}, {0}, 9, L"Segoe UI"};
        U logical[23];
        CHECK(32, !SendMessageW(h, 0x31, 0, 0) && (measure = CreateDialogIndirectParamW(0, &plain, h, 0, 0)));
        CHECK(33, GetObjectW(SendMessageW(measure, 0x31, 0, 0), sizeof logical, logical) == sizeof logical &&
                      (int)logical[0] == -12 && DestroyWindow(measure));
        CHECK(28, GetClientRect(picture, size) && size[2] == 24 && size[3] == 16);
        return 1;
    }
    if (show && m == 0x111 && (W)w == 101) // the check box enables the next step
        PostMessageW(GetParent(h), 0x470, 0, SendMessageW((H)l, 0xf0, 0, 0) ? 2 : 0);
    if (m != 0x4e) return 0;
    const Note *n = (const Note *)l;
    H me = GetWindowLongPtrW(h, 16), answer = 0;
    CHECK(14, n->from == GetParent(h));
    if (show) {
        if (n->code == -200) SendMessageW(n->from, 0x470, 0, 0);
        return 0;
    }
    switch (n->code) {
    case -200: // PSN_SETACTIVE
        ++shown[me];
        CHECK(15, SendMessageW(n->from, 0x481, h, 0) == me); // PSM_HWNDTOINDEX
        if (stage == 0) { // wizard: forward, one step back, forward, finish
            H tabs = SendMessageW(n->from, 0x474, 0, 0);
            CHECK(43, tabs && SendMessageW(tabs, 0x130b, 0, 0) == me); // TCM_GETCURSEL
            SendMessageW(n->from, 0x470, 0, me == 2 ? 5 : me ? 3 : 2);
            CHECK(16, !!IsWindowEnabled(GetDlgItem(n->from, 0x3023)) == !!me);
            if (me == 2 && shown[1] == 1) PRESS(h, 0);
            else PRESS(h, me == 2 ? 2 : 1);
        } else if (stage == 1) { // sheet: change, look at another page, OK
            if (me == 0 && shown[0] == 1) {
                CHECK(17, !IsWindowEnabled(GetDlgItem(n->from, 0x3021)));
                SendMessageW(n->from, 0x468, h, 0);
                CHECK(18, IsWindowEnabled(GetDlgItem(n->from, 0x3021)));
                PostMessageW(n->from, 0x465, 1, 0); // PSM_SETCURSEL
            } else {
                PRESS(h, 3);
            }
        } else {
            PRESS(h, 5);
        }
        break;
    case -201: ++left; break;
    case -202:
        CHECK(19, n->detail == 1);
        if (me == 1 && !refusals++) answer = 1; // PSNRET_INVALID
        else ++applied;
        if (answer) PRESS(h, 3);
        break;
    case -203: ++reset; break;
    case -206: CHECK(20, me == 2); break;
    case -209: break;
    }
    SetWindowLongPtrW(h, 0, answer);
    return 1;
}
static void clear(U next) {
    created = left = applied = reset = refusals = pressed = 0;
    shown[0] = shown[1] = shown[2] = 0;
    stage = next;
}
void mainCRTStartup(void) {
    static const W *const heading[] = {L"Welcome", L"Account", L"Done"};
    H self = GetModuleHandleW(0), handle[3];
    H common = GetModuleHandleW(L"comctl32.dll");
    CHECK(34, common);
    check_sheet_font(common, 1006, 35);
    check_sheet_font(common, 1020, 38);
    for (const W *p = GetCommandLineW(); *p; ++p) show |= p[0] == ' ' && p[1] == 's';
    static U pixels[24 * 16];
    for (U i = 0; i < 24 * 16; ++i) pixels[i] = i % 24 < 12 ? 0xd13438 : 0x107c10;
    bitmap = CreateBitmap(24, 16, 1, 32, pixels);
    static const uint8_t opaque[24 / 8 * 16 + 16];
    struct { U icon, x, y; H mask, color; } parts = {1, 0, 0, CreateBitmap(24, 16, 1, 1, opaque), bitmap};
    CHECK(29, bitmap && parts.mask && (icon = CreateIconIndirect(&parts)) && DeleteObject(parts.mask));
    Page p = {sizeof p, 0x1 | 0x8 | 0x40 | 0x80 | 0x1000 | 0x2000, self, &dialog, 0, 0, page, 0, event, &references,
              0, L"Pages are ordinary dialogs. The header belongs to the wizard.", 0, 0, 0x1234};
#define PAGES for (U i = 0; i < 3; ++i) { p.param = i; p.title = p.heading = heading[i]; \
        CHECK(1, (handle[i] = CreatePropertySheetPageW(&p))); }
    PAGES
    CHECK(2, held == 3 && references == 3 && DestroyPropertySheetPage(handle[2]) && held == 2 && references == 2);
    CHECK(3, !DestroyPropertySheetPage(handle[2]) && DestroyPropertySheetPage(handle[0]) &&
              DestroyPropertySheetPage(handle[1]));
    PAGES
    Sheet s = {sizeof s, 0x03080180, 0, self, 0, L"Wizard", 3, 0, handle, frame, 0, 0, 0};
    CHECK(4, PropertySheetW(&s) == 1);
    if (!show) CHECK(5, shown[0] == 1 && shown[1] == 2 && shown[2] == 2 && created == 3 && (pressed & 7) == 7);
    CHECK(6, !held && !references && !DestroyPropertySheetPage(handle[0]));

    clear(1);
    PAGES
    s.flags = 0x100;
    CHECK(7, PropertySheetW(&s) == 1);
    if (show) ExitProcess(0);
    CHECK(8, refusals == 2 && applied == 3 && created == 2 && !held && !references);

    clear(2);
    PAGES
    s.flags = 0x500;
    H h = (H)PropertySheetW(&s);
    CHECK(9, h && h != (H)-1 && IsWindow(h) && SendMessageW(h, 0x476, 0, 0));
    Msg msg;
    while (SendMessageW(h, 0x476, 0, 0) && GetMessageW(&msg, 0, 0, 0) > 0)
        if (!SendMessageW(h, 0x475, 0, (H)&msg)) DispatchMessageW(&msg);
    CHECK(21, reset == 1 && IsWindow(h) && DestroyWindow(h) && !IsWindow(h) && !held && !references);
    CHECK(22, PropertySheetW(&s) == -1);
    CHECK(30, DeleteObject(bitmap) && DestroyIcon(icon)); // still belongs to the program
    ExitProcess(0);
}
