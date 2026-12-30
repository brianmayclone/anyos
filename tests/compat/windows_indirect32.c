// SPDX-License-Identifier: MIT
// Both ANSI and wide indirect dialog APIs take a UTF-16 template in memory.
#include <stdint.h>
typedef uint32_t U;
typedef int (__stdcall *Proc)(U, U, U, U);
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetModuleHandleW(const uint16_t *);
API U GetProcessHeap(void);
API void *HeapAlloc(U, U, U);
API int HeapFree(U, U, void *);
API U CreateDialogIndirectParamA(U, const uint16_t *, U, Proc, U);
API U CreateDialogIndirectParamW(U, const uint16_t *, U, Proc, U);
API int DialogBoxIndirectParamA(U, const uint16_t *, U, Proc, U);
API int DialogBoxIndirectParamW(U, const uint16_t *, U, Proc, U);
API U GetDlgItem(U, int);
API U SendMessageW(U, U, U, U);
API U GetDC(U);
API int ReleaseDC(U, U);
API int GetTextExtentPoint32W(U, const uint16_t *, int, int *);
API U GetCurrentObject(U, U);
API U GetPixel(U, int, int);
API int PatBlt(U, int, int, int, int, U);
API U CreateCompatibleDC(U);
API int DeleteDC(U);
API U SelectObject(U, U);
API int GetObjectW(U, int, void *);
API int GetWindowTextW(U, uint16_t *, int);
API int MapDialogRect(U, int *);
API int GetClientRect(U, int *);
API int EndDialog(U, int);
API int DestroyWindow(U);
API int IsWindow(U);
API int IsIconic(U);
API int IsZoomed(U);
API uint16_t RegisterClassExW(const U *);
API U DefWindowProcW(U, U, U, U);
API U CreateWindowExW(U, const uint16_t *, const uint16_t *, U, int, int, int, int, U, U, U, U);
API U GetParent(U);
API U GetFocus(void);
API U SetFocus(U);
API int GetClassNameA(U, char *, int);
API int GetClassNameW(U, uint16_t *, int);

static _Alignas(4) uint16_t dialog[] = {
    0, 0x80c8, 0, 0, 1, 0, 0, 160, 80, // WS_POPUP | WS_CAPTION | WS_SYSMENU
    0, 0, 'D', 'l', 'g', 0, 0,         // default class, title, DWORD padding
    0, 0x5001, 0, 0, 8, 8, 64, 18, 42, // visible tab-stop button
    0xffff, 0x80, 'O', 'K', 0, 0,
};

static U base, state, window, child;
static int __stdcall callback(U h, U msg, U w, U l) {
    if (msg == 0x110) { // WM_INITDIALOG
        if (!h || state || l != 0xabc00000u + base) ExitProcess(base + 1);
        if (!!IsIconic(h) != (base == 10) || !!IsZoomed(h) != (base == 20))
            ExitProcess(base + 9);
        window = h;
        child = GetDlgItem(h, 42);
        if (!child || child != w) ExitProcess(base + 2);
        uint16_t text[8];
        char cls[8];
        if (GetClassNameA(child, cls, 8) != 6 || cls[0] != 'B' || cls[5] != 'n' || cls[6]) ExitProcess(71);
        if (GetClassNameW(child, text, 4) != 3 || text[2] != 't' || text[3]) ExitProcess(72);
        if (GetClassNameW(h, text, 8) != 6 || text[0] != '#' || text[5] != '0') ExitProcess(73);
        if (GetWindowTextW(child, text, 8) != 2 || text[0] != 'O' || text[1] != 'K' || text[2])
            ExitProcess(base + 3);
        state = 1;
        if ((base == 30 || base == 40) && !EndDialog(h, 0x12340000 + base)) ExitProcess(base + 4);
        return 1;
    }
    if (msg == 2 || msg == 0x82) { // WM_DESTROY, then WM_NCDESTROY
        if (window != h || state != (msg == 2 ? 1u : 2u)) ExitProcess(base + 5);
        ++state;
    }
    return 0;
}

static int __stdcall empty_proc(U h, U msg, U w, U l) {
    (void)h; (void)msg; (void)w; (void)l;
    return 0;
}

typedef struct {
    int height, width, escapement, orientation, weight;
    uint8_t attributes[8];
    uint16_t face[32];
} LogFontW;
_Static_assert(sizeof(LogFontW) == 92, "LOGFONTW layout");

static U dialog_font(U h, int height, U error) {
    static const uint16_t face[] = L"MS Sans Serif";
    U button = GetDlgItem(h, 42);
    U font = SendMessageW(h, 0x31, 0, 0); // WM_GETFONT
    if (!button || !font || SendMessageW(button, 0x31, 0, 0) != font) ExitProcess(error);
    LogFontW info;
    if (GetObjectW(font, sizeof info, &info) != sizeof info || info.height != height)
        ExitProcess(error + 1);
    for (U i = 0; i < sizeof face / sizeof face[0]; ++i)
        if (info.face[i] != face[i]) ExitProcess(error + 2);
    return font;
}

static U fonts_sent;
static U __stdcall close_on_font(U h, U msg, U w, U l) {
    if (msg == 0x30) {
        U parent = GetParent(h);
        if (!parent || !w || SendMessageW(parent, 0x31, 0, 0) != w || !EndDialog(parent, 42))
            ExitProcess(97);
        ++fonts_sent;
        return 0;
    }
    return DefWindowProcW(h, msg, w, l);
}

void mainCRTStartup(void) {
    U instance = GetModuleHandleW(0);
    if (!instance) ExitProcess(1);
    static _Alignas(4) uint16_t legacy[] = {
        0x40, 0x80c8, 0, 0, 1, 0, 0, 120, 80, 0, 0, 0, 12,
        'M','S',' ','S','a','n','s',' ','S','e','r','i','f',0, 0, // DWORD padding
        0, 0x5001, 0, 0, 8, 8, 40, 16, 42,
        0xffff, 0x80, 'O', 'K', 0, 0,
    };
    // Before the first window, dialog layout has no window font host.
    U first = CreateDialogIndirectParamW(instance, legacy, 0, empty_proc, 0);
    int first_button[4], first_frame[4];
    if (!first || !GetClientRect(first, first_frame) ||
        !GetClientRect(GetDlgItem(first, 42), first_button) || !DestroyWindow(first)) ExitProcess(120);
    U heap = GetProcessHeap();
    uint16_t *short_data = HeapAlloc(heap, 0, 16);
    if (!short_data) ExitProcess(2);
    for (U i = 0; i < 8; ++i) short_data[i] = dialog[i];
    if (CreateDialogIndirectParamA(instance, short_data, 0, callback, 0)) ExitProcess(3);
    HeapFree(heap, 0, short_data);
    if (DialogBoxIndirectParamW(instance, 0, 0, callback, 0) != -1) ExitProcess(4);
    for (base = 10; base <= 40; base += 10) {
        state = window = child = 0;
        U param = 0xabc00000u + base;
        // The same hidden dialog can have normal, minimized or maximized style.
        dialog[1] = 0x80c8 | (base == 10 ? 0x2000 : base == 20 ? 0x0100 : 0);
        if (base < 30) {
            U h = base == 10 ? CreateDialogIndirectParamA(instance, dialog, 0, callback, param)
                             : CreateDialogIndirectParamW(instance, dialog, 0, callback, param);
            if (!h || window != h || state != 1 || !IsWindow(h) || !IsWindow(child))
                ExitProcess(base + 6);
            if (DestroyWindow(0) || !IsWindow(h) || state != 1) ExitProcess(74);
            if (!DestroyWindow(h)) ExitProcess(base + 7);
        } else {
            int result = base == 30 ? DialogBoxIndirectParamA(instance, dialog, 0, callback, param)
                                    : DialogBoxIndirectParamW(instance, dialog, 0, callback, param);
            if ((U)result != 0x12340000 + base) ExitProcess(base + 6);
        }
        if (state != 3 || IsWindow(window) || IsWindow(child)) ExitProcess(base + 8);
    }
    // A non-child popup has a real owner, independent of the dialog sessions.
    static const uint16_t name[] = L"IndirectOwner32";
    U wc[12] = {sizeof wc, 0, (U)DefWindowProcW, [5] = instance, [10] = (U)name};
    if (!RegisterClassExW(wc)) ExitProcess(5);
    U owner = CreateWindowExW(0, name, L"Owner", 0x00cf0000, 20, 20, 320, 200,
                              0, 0, instance, 0);
    if (!owner || !IsWindow(owner)) ExitProcess(6);
    for (base = 50; base <= 60; base += 10) {
        state = window = child = 0;
        U param = 0xabc00000u + base;
        U h = base == 50 ? CreateDialogIndirectParamA(instance, dialog, owner, callback, param)
                         : CreateDialogIndirectParamW(instance, dialog, owner, callback, param);
        if (!h || window != h || state != 1 || !IsWindow(h) || !IsWindow(child))
            ExitProcess(base + 6);
        SetFocus(child);
        if (GetFocus() != child) ExitProcess(base + 3);
        if (GetParent(h) != owner || GetParent(child) != h) ExitProcess(base + 4);
        // First close the popup and reuse its owner. Then close the owner first.
        if (!DestroyWindow(base == 50 ? h : owner)) ExitProcess(base + 7);
        if (state != 3 || IsWindow(h) || IsWindow(child)) ExitProcess(base + 8);
        if (!!IsWindow(owner) != (base == 50)) ExitProcess(base + 9);
    }
    legacy[12] = 8;
    U h = CreateDialogIndirectParamW(instance, legacy, 0, empty_proc, 0);
    // Keep both dialogs alive. Changing the template for the second must
    // leave the first dialog's base units and button dimensions intact.
    legacy[12] = 12;
    U large = CreateDialogIndirectParamW(instance, legacy, 0, empty_proc, 0);
    int rect[4] = {-4, -8, 40, 80};
    if (!h || !MapDialogRect(h, rect) || rect[0] != -6 || rect[1] != -13 ||
        rect[2] != 60 || rect[3] != 130) ExitProcess(76);
    int small[4], big[4], units[4] = {0, 0, 40, 16};
    if (!large || large == h || !MapDialogRect(large, units)) ExitProcess(77);
    if (!GetClientRect(GetDlgItem(h, 42), small) || small[2] != 60 || small[3] != 26)
        ExitProcess(78);
    if (!GetClientRect(GetDlgItem(large, 42), big) || big[2] != units[2] || big[3] != units[3] ||
        big[2] <= small[2] || big[3] <= small[3]) ExitProcess(79);
    // At 96 dpi, 8 and 12 points request character heights of 11 and 16 pixels.
    U small_font = dialog_font(h, -11, 81);
    U large_font = dialog_font(large, -16, 84);
    // Measure the selected 12 pt font independently of MapDialogRect.
    static const uint16_t alphabet[] = L"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    U measure = CreateCompatibleDC(0);
    int extent[2];
    if (!measure || !SelectObject(measure, large_font) ||
        !GetTextExtentPoint32W(measure, alphabet, 52, extent) || !DeleteDC(measure)) ExitProcess(119);
    int base_x = (extent[0] / 26 + 1) / 2;
    if (big[2] != 10 * base_x || big[3] != 2 * extent[1]) ExitProcess(121);
    int frame[4];
    if (!GetClientRect(large, frame) || frame[2] != 30 * base_x || frame[3] != 10 * extent[1])
        ExitProcess(122);
    if (first_button[2] != big[2] || first_button[3] != big[3]) ExitProcess(123);
    if (first_frame[2] != frame[2] || first_frame[3] != frame[3]) ExitProcess(124);
    if (small_font == large_font) ExitProcess(87);
    LogFontW info;
    if (!DestroyWindow(large)) ExitProcess(80);
    if (GetObjectW(large_font, sizeof info, &info)) ExitProcess(88);
    if (dialog_font(h, -11, 89) != small_font) ExitProcess(92);
    if (!DestroyWindow(h)) ExitProcess(80);
    if (GetObjectW(small_font, sizeof info, &info)) ExitProcess(93);
    // A saved reference in an independent DC keeps the font alive until
    // deselection. The extended template also carries weight and charset.
    static _Alignas(4) uint16_t extended[] = {
        1, 0xffff, 0, 0, 0, 0, 0x40, 0x80c8, 0, 0, 0, 120, 80, 0, 0, 0,
        12, 700, 0x8001, 'M','o','n','o',0,
    };
    U extra = CreateDialogIndirectParamW(instance, extended, 0, empty_proc, 0);
    U font = SendMessageW(extra, 0x31, 0, 0);
    if (!extra || !font || GetObjectW(font, sizeof info, &info) != sizeof info ||
        info.weight != 700 || info.attributes[0] != 1 || info.attributes[3] != 128)
        ExitProcess(94);
    U dc = CreateCompatibleDC(0);
    if (!dc) ExitProcess(101);
    U old = SelectObject(dc, font);
    if (!old) ExitProcess(102);
    if (!DestroyWindow(extra)) ExitProcess(103);
    if (!GetObjectW(font, sizeof info, &info)) ExitProcess(95);
    if (SelectObject(dc, old) != font || GetObjectW(font, sizeof info, &info) || !DeleteDC(dc))
        ExitProcess(96);
    // A screen DC can borrow the dialog surface, but belongs to the caller.
    extra = CreateDialogIndirectParamW(instance, extended, 0, empty_proc, 0);
    if (!extra) ExitProcess(104);
    font = SendMessageW(extra, 0x31, 0, 0);
    U screen = GetDC(0), local = GetDC(extra);
    if (!screen || !local || screen == local || !font) ExitProcess(105);
    old = SelectObject(screen, font);
    if (!old || GetCurrentObject(screen, 6) != font || !GetCurrentObject(local, 6)) ExitProcess(106);
    if (!DestroyWindow(extra)) ExitProcess(107);
    if (GetCurrentObject(local, 6)) ExitProcess(108);
    if (GetCurrentObject(screen, 6) != font) ExitProcess(109);
    if (!GetObjectW(font, sizeof info, &info)) ExitProcess(110);
    // WXE lends the new surface only to a newly acquired screen DC.
    enum { BLACKNESS = 0x42, WHITENESS = 0xff0062 };
    extra = CreateDialogIndirectParamW(instance, extended, 0, empty_proc, 0);
    if (!extra) ExitProcess(112);
    local = GetDC(extra);
    U fresh = GetDC(0);
    if (!local || !fresh || fresh == screen) ExitProcess(113);
    if (!PatBlt(local, 3, 4, 1, 1, BLACKNESS) || GetPixel(local, 3, 4) != 0) ExitProcess(114);
    if (!PatBlt(screen, 3, 4, 1, 1, WHITENESS) || GetPixel(local, 3, 4) != 0) ExitProcess(115);
    if (!PatBlt(fresh, 3, 4, 1, 1, WHITENESS) || GetPixel(local, 3, 4) != 0xffffff) ExitProcess(116);
    if (!ReleaseDC(0, fresh) || !ReleaseDC(extra, local) || !DestroyWindow(extra)) ExitProcess(117);
    if (GetCurrentObject(screen, 6) != font) ExitProcess(118);
    if (!ReleaseDC(0, screen) || GetObjectW(font, sizeof info, &info)) ExitProcess(111);
    // A synchronous WM_SETFONT can end the dialog before WM_INITDIALOG.
    wc[2] = (U)close_on_font;
    wc[10] = (U)L"FontChild";
    if (!RegisterClassExW(wc)) ExitProcess(98);
    static _Alignas(4) uint16_t custom[] = {
        0x40, 0x80c8, 0, 0, 1, 0, 0, 120, 80, 0, 0, 0, 12, 'A', 0, 0, // DWORD padding
        0, 0x5001, 0, 0, 8, 8, 40, 16, 42,
        'F','o','n','t','C','h','i','l','d',0, 0, 0,
    };
    if (CreateDialogIndirectParamW(instance, custom, 0, empty_proc, 0) || fonts_sent != 1)
        ExitProcess(99);
    if (DialogBoxIndirectParamW(instance, custom, 0, empty_proc, 0) != 42 || fonts_sent != 2)
        ExitProcess(100);
    ExitProcess(0);
}
