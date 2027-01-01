// SPDX-License-Identifier: MIT
// Verify storage and subclassing during WM_NCCREATE, WM_CREATE, a queued
// application message, and teardown of a real Win64 window class.
typedef uintptr_t (*DataProc)(uintptr_t, unsigned, uintptr_t, uintptr_t);
static uintptr_t (*read_field)(uintptr_t, int);
static uintptr_t (*write_field)(uintptr_t, int, uintptr_t);
static uintptr_t (*call_previous)(DataProc, uintptr_t, unsigned, uintptr_t, uintptr_t);
static DataProc default_ansi;
static int (*valid_window)(uintptr_t);
static const uintptr_t field_value = 0x1234567887654321ull;
static unsigned data_events;
static unsigned dialog_dispatches, dialog_commands;
static uintptr_t dialog_source;
static DataProc previous_proc;
static uintptr_t subclass_proc(uintptr_t h, unsigned msg, uintptr_t w, uintptr_t l) {
    // SetWindowLongPtrA installs an ANSI subclass even on a Unicode class.
    // Let USER32 store the new title in the encoding delivered here.
    if (msg == 0x0c) return default_ansi(h, msg, w, l);
    if (msg == 1 && read_field(h, -21) == field_value)
        data_events |= 2;
    if (msg == 0x402 && call_previous(previous_proc, h, msg, w, l) == field_value + 1)
        return field_value;
    if (msg == 0x82 && read_field(h, -21) == field_value)
        data_events |= 4;
    return call_previous(previous_proc, h, msg, w, l);
}
static unsigned power_window, power_callback;
static unsigned power_notify(void *context, unsigned type, void *setting) {
    if (context == &power_callback && !setting) power_callback = type;
    return 0;
}
static int test_power_notifications(uintptr_t user, uintptr_t h) {
    uintptr_t (*subscribe)(uintptr_t, unsigned) = GetProcAddress(user, "RegisterSuspendResumeNotification");
    int (*cancel)(uintptr_t) = GetProcAddress(user, "UnregisterSuspendResumeNotification");
    uintptr_t (*send)(uintptr_t, unsigned, uintptr_t, uintptr_t) = GetProcAddress(user, "SendMessageW");
    if (!subscribe || !cancel || !send || subscribe(0, 0) || subscribe(h, 1)) return 0;
    uintptr_t args[] = {(uintptr_t)power_notify, (uintptr_t)&power_callback};
    uintptr_t window = subscribe(h, 0), callback = subscribe((uintptr_t)args, 2);
    if (!window || !callback || window == callback) return 0;
    args[0] = args[1] = 0;
    power_callback = power_window = 0;
    if (!send(0xffff, 0x218, 4, 0) || power_callback != 4 || power_window != 4 ||
        !cancel(callback) || cancel(callback) || GetLastError() != 6 ||
        !send(0xffff, 0x218, 18, 0) || power_window != 18 || power_callback != 4 ||
        !cancel(window)) return 0;
    return 1;
}
static unsigned modal_peer(void *context) {
    uintptr_t *events = context;
    ProbeMessage m;
    PeekMessageW(&m, 0, 0, 0, 0);
    return !SetEvent(events[0]) || WaitForSingleObject(events[1], 5000);
}

static void test_modal_input(uintptr_t user, uintptr_t h) {
    static const uint8_t cls[16] = {0x4b, 3, [8] = 0xc0, [15] = 0x46};
    static const uint8_t iid[16] = {0x5b, 1, [8] = 0xc0, [15] = 0x46};
    int (*attach)(unsigned, unsigned, int) = GetProcAddress(user, "AttachThreadInput");
    unsigned (*wait)(unsigned, unsigned, unsigned, const uintptr_t *, unsigned *) =
        GetProcAddress(LoadLibraryA("ole32.dll"), "CoWaitForMultipleHandles");
    typedef unsigned (*SetOption)(void *, unsigned, uintptr_t);
    typedef unsigned (*Release)(void *);
    uintptr_t events[3];
    for (unsigned i = 0; i < 3; ++i)
        if (!(events[i] = CreateEventExW(NULL, NULL, 0, 0x100002))) ExitProcess(3320);
    void *obj;
    unsigned peer, self = GetCurrentThreadId(), index;
    uintptr_t worker = CreateThread(NULL, 0, modal_peer, events, 0, &peer);
    if (!worker || !attach || !wait || WaitForSingleObject(events[0], 5000) ||
        !attach(self, peer, 1) || CoInitializeEx(NULL, 2) > 1 ||
        CoCreateInstance(cls, NULL, 1, iid, &obj) || (*(SetOption **)obj)[3](obj, 4, 0x84))
        ExitProcess(3321);
    // The modal wait must reach a command behind WM_POINTERDOWN. The
    // outer message loop should still receive that pointer message once.
    ProbeMessage msg;
    if (!PostMessageW(h, 0x246, 17, 0) || !PostMessageW(h, 0x407, events[2], 0) ||
        wait(16, 500, 1, &events[2], &index) || index ||
        !PeekMessageW(&msg, h, 0x246, 0x246, 1) || msg.w != 17 ||
        PeekMessageW(&msg, h, 0x246, 0x246, 1))
        ExitProcess(3322);
    if ((*(SetOption **)obj)[3](obj, 4, 0) || (*(Release **)obj)[2](obj) ||
        !attach(self, peer, 0) || !SetEvent(events[1]) || WaitForSingleObject(worker, 5000) ||
        !CloseHandle(worker)) ExitProcess(3323);
    CoUninitialize();
    for (unsigned i = 0; i < 3; ++i)
        if (!CloseHandle(events[i])) ExitProcess(3324);
}
static uintptr_t data_proc(uintptr_t h, unsigned msg, uintptr_t w, uintptr_t l) {
    if (msg == 0x407) return SetEvent(w);
    if (msg == 0x218) { power_window = (unsigned)w; return 1; }
    if (msg == 0x403 && w == field_value)
        ++dialog_dispatches;
    if (msg == 0x400) // DM_GETDEFID
        return 0x534b000bu;
    if (msg == 0x111 && (w == 11 || w == 2)) {
        dialog_commands = (dialog_commands << 8) | w;
        dialog_source = l;
    }
    if (msg == 0x81) {
        if (!l || !valid_window(h) || read_field(h, -21) || read_field(h, 1) ||
            write_field(h, -21, field_value) || write_field(h, 1, field_value) ||
            read_field(h, -4) != (uintptr_t)data_proc)
            return 0;
        previous_proc = (DataProc)write_field(h, -4, (uintptr_t)subclass_proc);
        if (previous_proc != data_proc)
            return 0;
        data_events |= 1;
        return 1;
    }
    if (msg == 0x402)
        return w + l;
    if (msg == 2)
        data_events |= 8;
    return 0;
}

#include "windows_memory_status.h"
static int test_window_text(uintptr_t user, uintptr_t h) {
    uintptr_t gdi = LoadLibraryA("gdi32.dll");
    uintptr_t (*get_dc)(uintptr_t) = GetProcAddress(user, "GetDC");
    int (*release_dc)(uintptr_t, uintptr_t) = GetProcAddress(user, "ReleaseDC");
    int (*draw)(uintptr_t, const void *, int, int *, unsigned) = GetProcAddress(user, "DrawTextW");
    uintptr_t (*font)(int, int, int, int, int, unsigned, unsigned, unsigned, unsigned,
                      unsigned, unsigned, unsigned, unsigned, const void *) = GetProcAddress(gdi, "CreateFontW");
    uintptr_t (*select)(uintptr_t, uintptr_t) = GetProcAddress(gdi, "SelectObject");
    int (*destroy)(uintptr_t) = GetProcAddress(gdi, "DeleteObject");
    int (*metrics)(uintptr_t, int *) = GetProcAddress(gdi, "GetTextMetricsW");
    if (!get_dc || !release_dc || !draw || !font || !select || !destroy || !metrics)
        return 0;
    uintptr_t dc = get_dc(h);
    uintptr_t face = font(-16, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, L"Segoe UI");
    uintptr_t (*current)(uintptr_t, unsigned) = GetProcAddress(gdi, "GetCurrentObject");
    if (!current || !current(dc, 1) || !current(dc, 2) || current(0, 6) || current(dc, 0xffff))
        return 0;
    uintptr_t before = current(dc, 6);
    uintptr_t old = select(dc, face);
    if (!before || before != old || current(dc, 6) != face || destroy(face))
        return 0;
    int (*query_w)(uintptr_t, int, void *) = GetProcAddress(gdi, "GetObjectW");
    int (*query_a)(uintptr_t, int, void *) = GetProcAddress(gdi, "GetObjectA");
    unsigned data[24];
    data[0] = 123;
    data[23] = 456;
    if (!query_w || !query_a || query_w(old, 0, 0) != 92 || query_a(old, 0, 0) != 60 ||
        query_w(face, 91, data) || data[0] != 123 || query_w(face, sizeof(data), data) != 92 ||
        (int)data[0] != -16 || data[4] != 400 || data[7] != 0x00650053 || data[23] != 456 ||
        query_a(face, sizeof(data), data) != 60 || data[7] != 0x6f676553 || query_w(0, 0, 0))
        return 0;
    uintptr_t (*ddb)(int, int, unsigned, unsigned, const void *) = GetProcAddress(gdi, "CreateBitmap");
    static const unsigned char pixels[] = {0x80, 0, 0x80, 0};
    uintptr_t mask_bitmap = ddb ? ddb(17, 1, 1, 1, pixels) : 0;
    if (!mask_bitmap || query_w(mask_bitmap, sizeof(data), data) != 32 || data[1] != 17 ||
        data[2] != 1 || data[3] != 4 || data[4] != 0x10001 || data[6] || data[7] ||
        query_w(mask_bitmap, 0, NULL) != 32)
        return 0;
    uintptr_t (*pattern)(uintptr_t) = GetProcAddress(gdi, "CreatePatternBrush");
    uintptr_t tile = pattern ? pattern(mask_bitmap) : 0;
    if (!tile || !destroy(mask_bitmap) || query_w(tile, sizeof(data), data) != 16 ||
        data[0] != 3 || data[2] != mask_bitmap || data[3] || !destroy(tile))
        return 0;
    uintptr_t (*region)(int, int, int, int) = GetProcAddress(gdi, "CreateRectRgn");
    int (*bounds)(uintptr_t, int *) = GetProcAddress(gdi, "GetRgnBox");
    int (*point)(uintptr_t, int, int) = GetProcAddress(gdi, "PtInRegion");
    int extent[4];
    uintptr_t area_id = region ? region(-4, 2, 8, 20) : 0;
    if (!area_id || !bounds || !point || bounds(area_id, extent) != 2 || extent[0] != -4 ||
        extent[3] != 20 || !point(area_id, -4, 2) || point(area_id, 8, 3) ||
        !destroy(area_id) || bounds(area_id, extent))
        return 0;
    int (*shape)(uintptr_t, uintptr_t, int) = GetProcAddress(user, "SetWindowRgn");
    int (*clip)(uintptr_t, int *) = GetProcAddress(gdi, "GetClipBox");
    area_id = region(-4, 2, 8, 20);
    if (!shape || !area_id || shape(0, area_id, 0) || bounds(area_id, extent) != 2 ||
        shape(h, face, 0) || !shape(h, area_id, 1) || destroy(area_id) || bounds(area_id, extent) ||
        !clip || clip(dc, extent) != 2 || extent[0] || extent[1] != 2 || extent[2] != 8 || extent[3] != 20 ||
        !shape(h, region(3, 3, 3, 4), 0) || clip(dc, extent) != 1 || extent[2] ||
        !shape(h, 0, 1) || clip(dc, extent) != 2 || extent[2] != 250 || extent[3] != 140)
        return 0;
    int (*select_clip)(uintptr_t, uintptr_t) = GetProcAddress(gdi, "SelectClipRgn");
    int (*get_clip)(uintptr_t, uintptr_t) = GetProcAddress(gdi, "GetClipRgn");
    uintptr_t limit = region(8, 8, 20, 20), saved = region(0, 0, 0, 0);
    if (!select_clip || !get_clip || !limit || !saved || get_clip(dc, saved) ||
        select_clip(dc, limit) != 2 || !destroy(limit) || get_clip(dc, saved) != 1 ||
        !point(saved, 8, 8) || point(saved, 20, 8) || clip(dc, extent) != 2 || extent[0] != 8 ||
        select_clip(dc, 0) != 2 || get_clip(dc, saved) || !destroy(saved))
        return 0;
    int (*intersect)(uintptr_t, int, int, int, int) = GetProcAddress(gdi, "IntersectClipRect");
    if (!intersect || intersect(dc, 0, 8, 24, 20) != 2 || intersect(dc, 4, 6, 12, 24) != 2 ||
        clip(dc, extent) != 2 || extent[0] != 4 || extent[1] != 8 || extent[2] != 12 || extent[3] != 20 ||
        intersect(dc, 12, 9, 14, 11) != 1 || select_clip(dc, 0) != 2)
        return 0;
    int tm[15], box[4] = {0, 0, 180, 60};
    int line = draw(dc, L"Hall", -1, box, 0x420);
    int ok = dc && face && old && metrics(dc, tm) && tm[0] - tm[3] == 16 && tm[0] == line &&
             line > 0 && box[2] > 0 && box[3] == line &&
             draw(dc, L"Hall Hall", -1, box, 0x410) >= 2 * line;
    int area[4] = {0, 0, 180, 60};
    ok = ok && draw(dc, L"Grüße\r\nText", -1, area, 0x10) > 0;
    unsigned (*pixel)(uintptr_t, int, int) = GetProcAddress(gdi, "GetPixel");
    unsigned (*ink)(uintptr_t, unsigned) = GetProcAddress(gdi, "SetTextColor");
    unsigned (*paper)(uintptr_t, unsigned) = GetProcAddress(gdi, "SetBkColor");
    int plain[4] = {0, 0, 64, 24}, hidden[4] = {0, 0, 64, 24}, literal[4] = {0, 0, 64, 24};
    ok = ok && pixel && ink && paper &&
        draw(dc, L"Ä&& &O", -1, hidden, 0x100420) == line &&
        draw(dc, L"Ä& O", -1, plain, 0xc20) == line && plain[2] == hidden[2] &&
        draw(dc, L"Ä&& &O", -1, literal, 0xc20) == line && literal[2] > hidden[2];
    if (ok) {
        ink(dc, 0);
        paper(dc, 0xffffff);
        int normal[] = {0, 60, 64, 88}, hide[] = {80, 60, 144, 88}, only[] = {160, 60, 224, 88};
        // Paint a blank background before asking for the underline alone.
        ok = draw(dc, L"                ", -1, only, 0x820) == line &&
            draw(dc, L"Ä&O", -1, normal, 0x20) == line &&
            draw(dc, L"Ä&O", -1, hide, 0x100020) == line &&
            draw(dc, L"Ä&O", -1, only, 0x200020) == line;
        int marks = 0, glyphs = 0;
        for (int y = 60; y < 60 + line; ++y) {
            for (int x = 0; x < 24; ++x) {
                unsigned regular = pixel(dc, x, y), no_mark = pixel(dc, x + 80, y);
                unsigned mark = pixel(dc, x + 160, y);
                if (mark == 0) {
                    if (regular || x < 5)
                        ok = 0;
                    marks++;
                } else if (regular != no_mark) {
                    ok = 0;
                } else if (no_mark != 0xffffff) {
                    glyphs++;
                }
            }
        }
        ok = ok && marks > 2 && glyphs > marks;
    }
    return select(dc, old) == face && destroy(face) && release_dc(h, dc) && ok;
}

static int test_dialog_messages(uintptr_t user, uintptr_t h, int visible) {
    int (*wide)(uintptr_t, const ProbeMessage *) = GetProcAddress(user, "IsDialogMessageW");
    int (*ansi)(uintptr_t, const ProbeMessage *) = GetProcAddress(user, "IsDialogMessageA");
    uintptr_t (*next)(uintptr_t, uintptr_t, int) = GetProcAddress(user, "GetNextDlgTabItem");
    uintptr_t (*focus)(void) = GetProcAddress(user, "GetFocus");
    int (*enable)(uintptr_t, int) = GetProcAddress(user, "EnableWindow");
    if (!wide || !ansi || !next || !focus || !enable)
        return 0;
    dialog_dispatches = dialog_commands = 0;
    ProbeMessage msg;
    msg.h = h;
    msg.message = 0x12;
    msg.w = msg.l = msg.time = msg.x = msg.y = msg.reserved = 0;
    if (wide(h, NULL) || wide(h, &msg))
        return 0;
    msg.message = 0x403;
    msg.w = field_value;
    if (wide(0, &msg) || !wide(h, &msg) || dialog_dispatches != 1 ||
        !ansi(h, &msg) || dialog_dispatches != 2)
        return 0;
    msg.h = 0x7fffffffu;
    if (wide(h, &msg) || dialog_dispatches != 2)
        return 0;
    if (!visible)
        return 1;
    int (*allow)(unsigned) = GetProcAddress(user, "AllowSetForegroundWindow");
    if (!allow || allow(0) || GetLastError() != 87 || allow(0xfffffffeu) ||
        !allow(0xffffffffu) || !allow(GetCurrentProcessId()))
        return 0;
    if (!test_memory_status(LoadLibraryA("kernel32.dll")) || !test_window_text(user, h))
        return 0;
    unsigned (*color)(int) = GetProcAddress(user, "GetSysColor");
    if (!color || color(5) == color(8) || color(8) != color(18) || color(-1))
        return 0;
    int (*raise)(uintptr_t) = GetProcAddress(user, "BringWindowToTop");
    int (*foreground)(uintptr_t) = GetProcAddress(user, "SetForegroundWindow");
    if (!raise || !foreground || raise(0) || GetLastError() != 1400 ||
        foreground(0x7fffffffu) || !raise(h) || !foreground(h))
        return 0;
    uintptr_t ok = CreateWindowExW(0, (uintptr_t)L"BUTTON", L"OK", 0x50010000,
                                    5, 5, 70, 25, h, 11, 0, NULL);
    uintptr_t skip = CreateWindowExW(0, (uintptr_t)L"BUTTON", L"Skip", 0x58010000,
                                      80, 5, 70, 25, h, 12, 0, NULL);
    uintptr_t cancel = CreateWindowExW(0, (uintptr_t)L"BUTTON", L"Cancel", 0x50010000,
                                        155, 5, 70, 25, h, 2, 0, NULL);
    uintptr_t (*ancestor)(uintptr_t, unsigned) = GetProcAddress(user, "GetAncestor");
    if (!ancestor || ancestor(ok, 1) != h || ancestor(ok, 2) != h ||
        ancestor(ok, 3) != h || ancestor(h, 1) != 1)
        return 0;
    if (!ok || !skip || !cancel || !raise(ok) || foreground(ok) ||
        next(h, 0, 0) != ok || next(h, 0, 1) != cancel ||
        next(h, ok, 0) != cancel || next(h, cancel, 0) != ok)
        return 0;
    msg.h = ok;
    msg.message = 0x100;
    msg.w = 9;
    if (!wide(h, &msg) || focus() != cancel)
        return 0;
    msg.h = h;
    msg.w = 13;
    if (enable(ok, 0) || !ansi(h, &msg) || dialog_commands ||
        !enable(ok, 1) || !wide(h, &msg) || dialog_commands != 11 || dialog_source != ok)
        return 0;
    msg.w = 27;
    return wide(h, &msg) && dialog_commands == 0xb02 && dialog_source == cancel;
}

#include "windows_properties.h"
typedef struct WindowStoreProbe {
    void *unknown[2];
    unsigned (*release)(void *);
    unsigned (*count)(void *, unsigned *);
    unsigned (*at)(void *, unsigned, void *);
    unsigned (*get)(void *, const void *, void *);
    unsigned (*set)(void *, const void *, const void *);
    unsigned (*commit)(void *);
} WindowStoreProbe;

static WindowStoreProbe **test_window_store(uintptr_t hwnd) {
    static const unsigned iid[] = {0x886d8eeb, 0x44468cf2, 0xbacd028d, 0x99cfbd1d};
    static const unsigned key[] = {23, 45, 67, 89, 11};
    unsigned (*open)(uintptr_t, const void *, void *) =
        GetProcAddress(LoadLibraryA("shell32.dll"), "SHGetPropertyStoreForWindow");
    unsigned (*clear)(void *) = GetProcAddress(LoadLibraryA("ole32.dll"), "PropVariantClear");
    WindowStoreProbe **a = (void *)1, **b;
    unsigned n = 0xff, item[5];
    uint16_t text[] = {0x00dc, 'i', 0};
    uint64_t value[3] = {31, (uintptr_t)text, 0}, read[3];
    static const uint64_t empty[3] = {0};
    if (!open || !clear || !open(0, iid, &a) || a || open(hwnd, iid, &a) ||
        !a || (*a)->count(a, &n) || n || (*a)->set(a, key, value) || (*a)->commit(a))
        ExitProcess(3530);
    (*a)->release(a);
    text[0] = 0;
    if (open(hwnd, iid, &b) || !b || (*b)->count(b, &n) || n != 1 ||
        (*b)->at(b, 0, item) || item[4] != key[4] || (*b)->get(b, key, read) ||
        read[0] != 31 || !read[1] || *(uint16_t *)read[1] != 0x00dc || clear(read) ||
        (*b)->set(b, key, empty) || (*b)->count(b, &n) || n ||
        (*b)->get(b, key, read) || read[0])
        ExitProcess(3531);
    return b;
}

static int test_window_data(int visible) {
    uintptr_t user = LoadLibraryA("user32.dll");
    read_field = GetProcAddress(user, "GetWindowLongPtrW");
    write_field = GetProcAddress(user, "SetWindowLongPtrA");
    call_previous = GetProcAddress(user, "CallWindowProcW");
    default_ansi = GetProcAddress(user, "DefWindowProcA");
    valid_window = GetProcAddress(user, "IsWindow");
    int (*read32)(uintptr_t, int) = GetProcAddress(user, "GetWindowLongA");
    int (*write32)(uintptr_t, int, int) = GetProcAddress(user, "SetWindowLongW");
    if (!read_field || !write_field || !read32 || !write32 || !call_previous || !default_ansi || !valid_window)
        return 0;
    uintptr_t (*foreground)(void) = GetProcAddress(user, "GetForegroundWindow");
    uintptr_t (*active)(void) = GetProcAddress(user, "GetActiveWindow");
    uintptr_t (*shell)(void) = GetProcAddress(user, "GetShellWindow");
    if (!shell || shell()) ExitProcess(3540);
    short (*key_state)(int) = GetProcAddress(user, "GetAsyncKeyState");
    unsigned (*double_click)(void) = GetProcAddress(user, "GetDoubleClickTime");
    unsigned (*caret_blink)(void) = GetProcAddress(user, "GetCaretBlinkTime");
    if (!caret_blink || caret_blink() != 0xffffffffu) return 0;
    if (!foreground || !active || active() || !key_state || !double_click || !double_click() ||
        foreground() || key_state(65) || key_state(-1))
        return 0;
    uintptr_t (*field)(uintptr_t, int) = GetProcAddress(user, "GetClassLongPtrW");
    unsigned (*field32)(uintptr_t, int) = GetProcAddress(user, "GetClassLongW");
    if (!field || !field32 || field(0, -32) || GetLastError() != 1400)
        return 0;
    static const uintptr_t cls[10] = {80 | (3ull << 32), (uintptr_t)data_proc, (9ull << 32) | 8, 0, 0, 0, 0, 0,
                                      (uintptr_t)L"WXE64Storage", 0};
    uint16_t atom = RegisterClassExW(cls);
    if (!atom)
        return 0;
    void (*accept_files)(uintptr_t, int) = GetProcAddress(LoadLibraryA("shell32.dll"), "DragAcceptFiles");
    if (!accept_files) return 0;
    unsigned style = visible ? 0x90000000 : 0;
    uintptr_t parent = visible ? 0 : UINTPTR_MAX - 2;
    for (unsigned i = 0; i < 2; ++i) {
        data_events = 0;
        uintptr_t h = CreateWindowExW(0, atom, L"Window data", style, 0, 0, 250, 140, parent, 0, 0, NULL);
        WindowStoreProbe **store = test_window_store(h);
        if (!visible && !i) test_modal_input(user, h);
        if (!test_power_notifications(user, h)) ExitProcess(3310);
        uintptr_t (*root)(uintptr_t, unsigned) = GetProcAddress(user, "GetAncestor");
        uintptr_t (*find)(uintptr_t, const uint16_t *) = GetProcAddress(user, "FindWindowW");
        uintptr_t (*find_a)(const char *, const char *) = GetProcAddress(user, "FindWindowA");
        int (*rename)(uintptr_t, const uint16_t *) = GetProcAddress(user, "SetWindowTextW");
        if (!find || !find_a || !rename || find(atom, L"Window data") != (visible ? h : 0) ||
            find_a("wxe64storage", "WINDOW DATA") != (visible ? h : 0))
            return 0;
        if (visible && (!rename(h, L"Grüße") || find(atom, L"Window data") ||
            find(0, L"GRÜßE") != h || find((uintptr_t)L"WXE64Storage", 0) != h))
            return 0;
        if (!test_properties(h, 0)) return 0;
        accept_files(h, 1);
        if (!(read32(h, -20) & 0x10)) return 0;
        accept_files(h, 0);
        if (read32(h, -20) & 0x10) return 0;
        int (*screen)(uintptr_t, int *) = GetProcAddress(user, "ClientToScreen");
        int (*client)(uintptr_t, int *) = GetProcAddress(user, "ScreenToClient");
        int (*rect)(uintptr_t, int *) = GetProcAddress(user, "GetWindowRect");
        int pt[2] = {-11, 33}, bounds[4];
        if (!screen || !client || !rect || screen(0, pt) || GetLastError() != 1400) return 0;
        // A message-only window has a place like any other.
        if (screen(h, NULL) || GetLastError() != 87 || !rect(h, bounds) || !screen(h, pt) ||
            pt[0] != bounds[0] - 11 || pt[1] != bounds[1] + 33 || !client(h, pt) ||
            pt[0] != -11 || pt[1] != 33)
            return 0;
        int (*touch)(uintptr_t, unsigned) = GetProcAddress(user, "RegisterTouchHitTestingWindow");
        if (!touch || touch(0, 1) || GetLastError() != 1400 || touch(h, 3) || GetLastError() != 87 ||
            !touch(h, 1) || !touch(h, 2) || !touch(h, 0))
            return 0;
        if (!root || root(0, 2) || GetLastError() != 1400 || root(h, 0) || GetLastError() != 87 ||
            root(h, 2) != h || root(h, 3) != h)
            return 0;
        if (!h || field(h, -32) != atom || field(h, -24) != (uintptr_t)data_proc ||
            field(h, -26) != 3 || field(h, -20) != 8 || field(h, -18) != 9 ||
            field(h, 1) || GetLastError() != 1413 || field32(h, 5) || GetLastError() != 1413)
            return 0;
        if (visible) {
            for (unsigned attempt = 0; attempt < 100 && foreground() != h; attempt++)
                Sleep(10);
            if (foreground() != h || key_state(256))
                return 0;
        } else if (foreground()) {
            return 0;
        }
        if (visible) {
            uintptr_t panel = CreateWindowExW(0, atom, L"Panel", 0x42000000, 10, 4, 100, 80, h, 5, 0, NULL);
            uintptr_t inner = CreateWindowExW(0, atom, NULL, 0x56000000, 8, 6, 90, 60, panel, 6, 0, NULL);
            uintptr_t leaf = CreateWindowExW(0, atom, NULL, 0x56000000, 0, 0, 70, 50, inner, 7, 0, NULL);
            if (!panel || !inner || !leaf || root(leaf, 2) != h || read_field(inner, -8) != panel ||
                !rect(leaf, bounds) || !screen(leaf, pt) ||
                pt[0] != bounds[0] - 11 || pt[1] != bounds[1] + 33 || !client(leaf, pt) ||
                pt[0] != -11 || pt[1] != 33 || !DestroyWindow(panel) || valid_window(panel) || valid_window(inner) || valid_window(leaf) ||
                !valid_window(h) || data_events != 15)
                return 0;
            data_events = 3;
        }
        if (data_events != 3 || read_field(h, -4) != (uintptr_t)subclass_proc ||
            read_field(h, -8) != parent || read_field(h, -16) != style ||
            read_field(h, 1) != field_value || write_field(h, 2, 0) || GetLastError() != 1413 ||
            write32(h, 5, 0x23456789) != 0x12345678 || read32(h, 5) != 0x23456789 ||
            read_field(h, 1) != 0x2345678987654321ull ||
            !test_dialog_messages(user, h, visible) || !PostMessageW(h, 0x402, field_value, 1))
            return 0;
        ProbeMessage msg;
        if (!PeekMessageW(&msg, h, 0x402, 0x402, 1) || DispatchMessageW(&msg) != field_value ||
            !DestroyWindow(h) || foreground() || data_events != 15 || valid_window(h) || find(atom, 0) ||
            read_field(h, -21) || GetLastError() != 1400)
            return 0;
        if ((*store)->release(store)) ExitProcess(3532);
        // A destroyed top-level window must not terminate the UI thread.
        if (PeekMessageW(&msg, 0, 0x12, 0x12, 1))
            return 0;
    }
    if (visible) {
        void (*quit)(int) = GetProcAddress(user, "PostQuitMessage");
        if (!quit)
            return 0;
        quit(27);
        ProbeMessage msg;
        if (!PeekMessageW(&msg, 0, 0x12, 0x12, 1) || msg.h || msg.message != 0x12 ||
            msg.w != 27 || PeekMessageW(&msg, 0, 0x12, 0x12, 1))
            return 0;
    }
    return 1;
}
