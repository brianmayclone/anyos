// SPDX-License-Identifier: MIT
// Freestanding Win64 visual probe. Only documented Win32 imports, no test DLLs.
#include <stdint.h>
typedef uintptr_t H;
typedef const uint16_t *Text;
typedef unsigned U;
#define API __declspec(dllimport)
API void ExitProcess(U);
API H GetModuleHandleW(Text);
API H GetStdHandle(int);
API int WriteFile(H, const char *, U, U *, void *);
API void Sleep(U);
API H CreateThread(void *, H, U (*)(void *), void *, U, U *);
API U GetCurrentThreadId(void);
API int CloseHandle(H);
API uint16_t RegisterClassExW(const H *);
API H CreateWindowExW(U, Text, Text, U, int, int, int, int, H, H, H, void *);
API H DefWindowProcW(H, U, H, H);
API int DestroyWindow(H);
API int ShowWindow(H, int);
API int GetWindowTextW(H, uint16_t *, int);
API int SetWindowTextW(H, Text);
API H GetFocus(void);
API H GetDC(H);
API int ReleaseDC(H, H);
API U GetDpiForWindow(H);
API int SetProcessDPIAware(void);
API int FillRect(H, const int *, H);
API int DrawTextW(H, Text, int, int *, U);
API H SendMessageW(H, U, H, H);
API int PeekMessageW(void *, H, U, U, U);
API H DispatchMessageW(const void *);
API H CreateSolidBrush(U);
API int DeleteObject(H);
API H CreateFontW(int, int, int, int, int, U, U, U, U, U, U, U, U, Text);
API H SelectObject(H, H);
API int SetBkMode(H, int);
API U SetTextColor(H, U);
API int TextOutW(H, int, int, Text, int);
API int GetTextExtentPoint32W(H, Text, int, int *);
API int GetTextMetricsW(H, int *);
API int GetDeviceCaps(H, int);

static H root, instance;
static char output[256] = "VISUAL";
static U count = 6;
static void number(U value) {
    char text[11];
    U i = sizeof text;
    do {
        text[--i] = '0' + value % 10;
        value /= 10;
    } while (value);
    text[--i] = ' ';
    while (i < sizeof text)
        output[count++] = text[i++];
}
static H child(Text cls, Text name, U style, int x, int y, int width, H id) {
    H h = CreateWindowExW(0, cls, name, 0x50000000 | style, x, y, width, 34, root, id, instance, 0);
    if (!h)
        ExitProcess(101);
    return h;
}
static void fill(H dc, int x, int y, int w, int h, U color) {
    int r[] = {x, y, x + w, y + h};
    H brush = CreateSolidBrush(color);
    if (!FillRect(dc, r, brush) || !DeleteObject(brush))
        ExitProcess(102);
}
static void sample(H dc, int y, int size) {
    static const uint16_t phrase[] = L"Grüße ÄÖÜ";
    H font = CreateFontW(-size, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, L"Segoe UI");
    H old = SelectObject(dc, font);
    int narrow[2], wide[2], metrics[15], box[] = {0, 0, 250, 50};
    if (!old || !GetTextMetricsW(dc, metrics) ||
        !GetTextExtentPoint32W(dc, L"iiii", 4, narrow) ||
        !GetTextExtentPoint32W(dc, L"WWWW", 4, wide) ||
        !DrawTextW(dc, L"WWWW", 4, box, 0xc20))
        ExitProcess(103);
    number(metrics[0]);
    number(narrow[0]);
    number(wide[0]);
    number(wide[1]);
    number(box[2]);
    number(box[3]);
    int draw[] = {24, y, 246, y + 48};
    int clip[] = {480, y, 552, y + 48};
    if (!DrawTextW(dc, phrase, 9, draw, 0x820) ||
        !TextOutW(dc, 252, y, phrase, 9) ||
        !DrawTextW(dc, L"WWWWWWWWWW", 10, clip, 0x820))
        ExitProcess(104);
    SelectObject(dc, old);
    DeleteObject(font);
}
static int equal_title(H h, Text expected) {
    uint16_t text[64];
    int n = GetWindowTextW(h, text, 64);
    for (int i = 0; i < n; ++i)
        if (!expected[i] || text[i] != expected[i])
            return 0;
    return n > 0 && !expected[n] && !text[n];
}

static void report(char event) {
    char marker[] = "ACCESS X\n";
    marker[7] = event;
    U written;
    WriteFile(GetStdHandle(-11), marker, sizeof marker - 1, &written, 0);
}

static H edit, radio, check, save, second, isolated;
static U step;
static U owner_tid, result, callbacks;
static U notify_owner(void *arg) {
    H helper = CreateWindowExW(0, L"VisualProbe", L"", 0, 0, 0, 0, 0,
                               UINTPTR_MAX - 2, 0, instance, 0);
    if (!helper || arg != &result) ExitProcess(116);
    H reply = SendMessageW(root, 0x8101, 0x1122334455667788ull, helper);
    if (!DestroyWindow(helper)) ExitProcess(117);
    __atomic_store_n(&result, reply == 0x1122334455667789ull ? 1 : 2, __ATOMIC_RELEASE);
    return 0;
}
static H procedure(H hwnd, U message, H w, H l) {
    if (message == 0x8101) {
        if (GetCurrentThreadId() != owner_tid || hwnd != root)
            ExitProcess(112);
        ++callbacks;
        // A reciprocal send must be dispatched while the worker is waiting.
        return SendMessageW(l, 0x8102, w, (H)&result);
    }
    if (message == 0x8102) {
        if (GetCurrentThreadId() == owner_tid || hwnd == root || l != (H)&result)
            ExitProcess(118);
        return w + 1;
    }
    if (message == 0x111 && !(w >> 16)) {
        if (GetFocus() != l)
            ExitProcess(111);
        if (step == 0 && w == 2 && l == save) {
            report('S');
        } else if (step == 1 && w == 5 && l == check && !SendMessageW(check, 0xf0, 0, 0)) {
            report('G');
        } else if (step == 2 && w == 6 && l == radio && SendMessageW(radio, 0xf0, 0, 0) &&
                   !SendMessageW(second, 0xf0, 0, 0) && SendMessageW(isolated, 0xf0, 0, 0)) {
            report('A');
        } else if (step == 4 && w == 2 && l == save && equal_title(edit, L"Grüße &&")) {
            report('X');
        } else {
            ExitProcess(112);
        }
        ++step;
        return 0;
    }
    return DefWindowProcW(hwnd, message, w, l);
}

void mainCRTStartup(void) {
    SetProcessDPIAware();
    instance = GetModuleHandleW(0);
    H wc[10] = {80, (H)procedure, 0, instance, 0, 0, 0, 0, (H)L"VisualProbe", 0};
    if (!RegisterClassExW(wc))
        ExitProcess(100);
    root = CreateWindowExW(0, L"VisualProbe", L"Visual probe", 0x92000000, 120, 110,
                           640, 380, 0, 0, instance, 0);
    if (!root)
        ExitProcess(100);
    ShowWindow(root, 5);
    owner_tid = GetCurrentThreadId();
    U worker_tid;
    H worker = CreateThread(0, 0, notify_owner, &result, 0, &worker_tid);
    if (!worker || worker_tid == owner_tid) ExitProcess(113);
    for (U i = 0; i < 2000 && !__atomic_load_n(&result, __ATOMIC_ACQUIRE); ++i) {
        H message[6];
        // Nonqueued sends are dispatched even during a filtered peek.
        if (PeekMessageW(message, root, 0x8102, 0x8102, 1)) ExitProcess(114);
        Sleep(1);
    }
    if (__atomic_load_n(&result, __ATOMIC_ACQUIRE) != 1 || callbacks != 1 || !CloseHandle(worker))
        ExitProcess(115);
    child(L"BUTTON", L"&Öffnen", 0, 24, 34, 128, 1);
    save = child(L"BUTTON", L"Speichern", 1, 176, 34, 128, 2);
    child(L"BUTTON", L"&Deaktiviert", 0x08000000, 328, 34, 128, 3);
    for (U i = 0; i < 2; ++i) {
        H caption = CreateWindowExW(0, L"STATIC", L"Height", 0x50000000, 24 + 152 * i, 69,
                                    128, 24, root, 21 + i, instance, 0);
        H font = CreateFontW(i ? -18 : -11, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, L"Segoe UI");
        SendMessageW(caption, 0x30, font, 1);
        if (!caption || !font || SendMessageW(caption, 0x31, 0, 0) != font)
            ExitProcess(111);
    }
    H pushed = child(L"BUTTON", L"Gedrückt", 0, 480, 34, 128, 4);
    SendMessageW(pushed, 0xf3, 1, 0);
    check = child(L"BUTTON", L"&Größe", 3, 24, 94, 146, 5);
    SendMessageW(check, 0xf1, 1, 0);
    radio = child(L"BUTTON", L"&Auswahl", 0x20009, 176, 94, 128, 6);
    H label = child(L"STATIC", L"ÄÖÜ &Eingabe", 0, 328, 94, 128, 7);
    edit = child(L"EDIT", L"Grüße &&", 0x10000, 480, 94, 128, 8);
    second = child(L"BUTTON", L"Zwei", 9, 24, 308, 128, 9);
    isolated = child(L"BUTTON", L"Drei", 0x20009, 176, 308, 128, 10);
    SendMessageW(second, 0xf1, 1, 0);
    SendMessageW(isolated, 0xf1, 1, 0);
    H literal = child(L"STATIC", L"&L &&", 0x80, 328, 308, 110, 11);
    H escaped = child(L"BUTTON", L"A && B", 0, 480, 308, 128, 12);
    if (!SetWindowTextW(save, L"&Speichern") || !equal_title(save, L"&Speichern") ||
        !equal_title(literal, L"&L &&") || !equal_title(escaped, L"A && B") ||
        !equal_title(label, L"ÄÖÜ &Eingabe") || !equal_title(edit, L"Grüße &&"))
        ExitProcess(110);
    H dc = GetDC(root);
    fill(dc, 0, 0, 640, 380, 0xffffff);
    fill(dc, 0, 0, 16, 16, 0xb64c17);
    fill(dc, 624, 364, 16, 16, 0xb64c17);
    SetBkMode(dc, 1);
    SetTextColor(dc, 0x101010);

    number(GetDpiForWindow(root));
    number(GetDeviceCaps(dc, 88));
    number((U)SendMessageW(check, 0xf0, 0, 0));
    number((U)SendMessageW(pushed, 0xf2, 0, 0));
    sample(dc, 168, 16);
    sample(dc, 244, 28);
    ReleaseDC(root, dc);
    U written;
    __builtin_memcpy(output + count, " READY\n", 7);
    WriteFile(GetStdHandle(-11), output, count + 7, &written, 0);
    for (U i = 0; i < 1200 && step != 5; ++i) {
        H message[6];
        if (PeekMessageW(message, 0, 0, 0, 1))
            DispatchMessageW(message);
        if (step == 3 && GetFocus() == edit) {
            report('E');
            ++step;
        }
        Sleep(10);
    }
    DestroyWindow(root);
    ExitProcess(0);
}
