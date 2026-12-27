// SPDX-License-Identifier: MIT
// A worker sends a private message to a modal dialog. Only the owner has
// access to its child controls and the callback calls EndDialog in-place.
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API void Sleep(U);
API U GetCurrentThreadId(void);
API U GetModuleHandleA(const char *);
API U LoadLibraryW(const uint16_t *);
API U CreateThread(void *, U, U(__stdcall *)(void *), void *, U, U *);
API U WaitForSingleObject(U, U);
API int CloseHandle(U);
API __declspec(noreturn) void ExitProcess(U);
API int DialogBoxParamW(U, const uint16_t *, U, int(__stdcall *)(U, U, U, U), U);
API int EndDialog(U, int);
API U CreateDialogParamW(U, const uint16_t *, U, int(__stdcall *)(U, U, U, U), U);
API int MapDialogRect(U, int *);
API U GetParent(U);
API int DestroyWindow(U);
API int IsWindowVisible(U);
API U MapWindowPoints(U, U, int *, U);
API int ClientToScreen(U, int *);
API U GetWindow(U, U);
API U GetTopWindow(U);
API U GetDlgItem(U, int);
API int PostMessageW(U, U, U, U);
API int GetWindowPlacement(U, int *);
API int GetWindowRect(U, int *);
API int SystemParametersInfoW(U, U, int *, U);
API int EnumChildWindows(U, int(__stdcall *)(U, U), U);
API int GetWindowTextLengthW(U);
API int SetWindowTextW(U, const uint16_t *);
API int SendMessageW(U, U, U, U);
API int SendMessageA(U, U, U, U);

API U GetWindowLongW(U, int);
API U SetWindowLongW(U, int, U);
API int CallWindowProcW(U, U, U, U, U);
#ifdef PROGRESS_TEST
// build-pe-sent32.sh progress.exe --progress
// Compare 0x0127 service timestamps for totals 4096 and 16384 in fresh
// guests. The 12,288 intervening pairs exclude dialog startup and shutdown.
// The benchmark never gates correctness on the speed of the host.
static U original, observed;
static int __stdcall subclass(U h, U msg, U w, U l) {
    if (msg == 0x402) ++observed;
    return CallWindowProcW(original, h, msg, w, l);
}
static int __stdcall callback(U h, U msg, U w, U l) {
    (void)w;
    (void)l;
    if (msg != 0x110) return 0; // WM_INITDIALOG
    U bar = GetDlgItem(h, 1000);
    if (!bar || SendMessageW(bar, 0x402, 12, 0)) ExitProcess(10);
    for (U i = 0; i < 16384; ++i) {
        U child = GetDlgItem(h, 1000);
        if (child != bar || SendMessageA(child, 0x402, 12, 0) != 12)
            ExitProcess(11);
    }
    if (SendMessageW(bar, 0x402, 89, 0) != 12 ||
        SendMessageW(bar, 0x402, 89, 0) != 89) ExitProcess(12);
    // PBM_SETRANGE32 clamps 89 to 50. Both subsequent writes return 50.
    SendMessageW(bar, 0x409, 0, 50);
    if (SendMessageW(bar, 0x402, 89, 0) != 50 ||
        SendMessageW(bar, 0x402, 89, 0) != 50) ExitProcess(13);
    if (SendMessageW(bar, 0x402, 20, 0) != 50 ||
        SendMessageW(bar, 0x403, 1, 0) != 20 ||
        SendMessageW(bar, 0x402, 20, 0) != 21 ||
        SendMessageW(bar, 0x404, 3, 0) != 10 ||
        SendMessageW(bar, 0x405, 0, 0) != 20 ||
        SendMessageW(bar, 0x402, 20, 0) != 23) ExitProcess(14);
    original = SetWindowLongW(bar, -4, (U)subclass);
    if (!original) ExitProcess(15);
    for (U i = 0; i < 100; ++i)
        if (SendMessageW(bar, 0x402, 20, 0) != 20) ExitProcess(16);
    if (observed != 100 || !SetWindowLongW(bar, -4, original)) ExitProcess(17);
    if (GetDlgItem(h, 1000) != bar || !DestroyWindow(bar) || GetDlgItem(h, 1000))
        ExitProcess(18);
    EndDialog(h, 42);
    return 1;
}

void mainCRTStartup(void) {
    int rc = DialogBoxParamW(GetModuleHandleA(0), (const uint16_t *)101, 0, callback, 0);
    ExitProcess(rc == 42 ? 0 : 19);
}
#else
static U original, replacements;
static int __stdcall subclass(U h, U msg, U w, U l) {
    if (msg == 0xc2) ++replacements;
    return CallWindowProcW(original, h, msg, w, l);
}

static void check_rich_edit(U h) {
    original = GetWindowLongW(h, -4);
    if (!original || SetWindowLongW(h, -4, (U)subclass) != original)
        ExitProcess(30);
    int range[] = {1, 3};
    if (!SetWindowTextW(h, L"Ä\U0001f600Z")) ExitProcess(31);
    SendMessageW(h, 0x437, 0, (U)range);
    if (SendMessageW(h, 0xb0, 0, 0) != 0x30001) ExitProcess(32);
    SendMessageW(h, 0xc2, 0, (U)L"ö");
    uint16_t text[8] = {0};
    if (replacements != 1 || SendMessageW(h, 0xd, 8, (U)text) != 3 ||
        text[0] != 0xc4 || text[1] != 0xf6 || text[2] != 'Z' || text[3])
        ExitProcess(33);
    if (SetWindowLongW(h, -4, original) != (U)subclass || GetWindowLongW(h, -4) != original)
        ExitProcess(34);
    range[0] = range[1] = -1;
    SendMessageW(h, 0x437, 0, (U)range);
    SendMessageW(h, 0xc2, 0, (U)L"!");
    if (replacements != 1 || GetWindowTextLengthW(h) != 4) ExitProcess(35);
}

static U owner, thread, worker;
static volatile int result;

static U __stdcall send(void *arg) {
#ifdef IDLE_TEST
    Sleep(400); // Let the dialog reach its first empty queue.
#endif
    U dialog = (U)arg;
    if (GetWindowTextLengthW(dialog) != 8) ExitProcess(20);
    if (SendMessageA(dialog, 0x401, 15, 0) != 23)
        ExitProcess(4);
    result = SendMessageW(dialog, 0x402, 25, 0);
    return 0;
}

static int page_init, page_destroy;
static int __stdcall page(U hwnd, U msg, U w, U l) {
    if (msg == 0x110) {
        if (GetParent(hwnd) != l || !GetDlgItem(hwnd, 2001)) ExitProcess(14);
        U label = GetDlgItem(hwnd, 2001);
        if (GetWindowTextLengthW(label) != 4 ||
            !SetWindowTextW(label, L"Ä\U0001f600") || GetWindowTextLengthW(label) != 3 ||
            !SetWindowTextW(label, L"") || GetWindowTextLengthW(label))
            ExitProcess(19);
        ++page_init;
    }
    if (msg == 2) ++page_destroy;
    return msg == 0x420 ? (int)w + 1 : 0;
}

static U visits, target;
static int __stdcall visit(U h, U mode) {
    ++visits;
    if (mode == 2 && h == target && !DestroyWindow(h)) ExitProcess(24);
    return mode != 0;
}

static void placement(U hwnd, int visible) {
    int p[11], r[4];
    p[0] = 0;
    int work[4]; // where a placement starts to count
    if (!SystemParametersInfoW(0x30, 0, work, 0) || GetWindowPlacement(hwnd, p)) ExitProcess(25);
    p[0] = sizeof p;
    if (GetWindowPlacement(0, p) || !GetWindowPlacement(hwnd, p) || p[0] != sizeof p ||
        p[1] || p[2] != visible || !GetWindowRect(hwnd, r))
        ExitProcess(26);
    for (U i = 0; i < 4; ++i)
        if (p[3 + i] != -1 || p[7 + i] != r[i] - work[i & 1]) ExitProcess(27);
}

static int __stdcall callback(U dialog, U msg, U w, U l) {
    (void)l;
    if (msg == 0x110) {
        placement(dialog, 0);
        int rect[4] = {0, 0, 2, 3};
        if (!MapDialogRect(dialog, rect) || rect[2] <= 0 || rect[3] * 2 != rect[2] * 3)
            ExitProcess(15);
        U child = CreateDialogParamW(GetModuleHandleA(0), (const uint16_t *)102, dialog, page, dialog);
        if (!child || page_init != 1 || SendMessageW(child, 0x420, 42, 0) != 43 ||
            !EnumChildWindows(dialog, visit, 1) || visits != 4 ||
            !EnumChildWindows(child, visit, 1) || visits != 5 ||
            EnumChildWindows(dialog, visit, 0) || visits != 6)
            ExitProcess(21);
        target = child;
        if (!EnumChildWindows(dialog, visit, 2) || visits != 9 ||
            page_destroy != 1 || MapDialogRect(child, rect))
            ExitProcess(16);
        // A stale request to destroy the previous page must not destroy
        // the page that was just created in the same modal dialog.
        U next = CreateDialogParamW(GetModuleHandleA(0), (const uint16_t *)102, dialog, page, dialog);
        if (!next || next == child || DestroyWindow(child) || !GetDlgItem(next, 2001) ||
            !DestroyWindow(next) || page_init != 2 || page_destroy != 2)
            ExitProcess(18);
        // The built-in PE32 RichEdit provider must load by its Windows name.
        // Reuse the text round-trip checks in page() on a read-only control.
        if (!LoadLibraryW(L"RICHED20.DLL")) ExitProcess(28);
        U rich = CreateDialogParamW(GetModuleHandleA(0), (const uint16_t *)103, dialog, page, dialog);
        if (rich) check_rich_edit(GetDlgItem(rich, 2001));
        if (!rich || !DestroyWindow(rich) || page_init != 3 || page_destroy != 3)
            ExitProcess(29);
        // An installer starts a worker from IDOK and returns FALSE.
        // Its modal session must stay alive until explicit EndDialog.
        if (!PostMessageW(dialog, 0x111, 1, 0)) ExitProcess(17);
        return 1;
    }
    if (msg == 0x111 && w == 1) {
        thread = CreateThread(0, 0, send, (void *)dialog, 0, &worker);
        if (!thread)
            ExitProcess(1);
        return 0;
    }
    if (msg == 0x401 || msg == 0x402) {
        // The modal template lacks WS_VISIBLE. DialogBox must show it after initialization.
        if (!IsWindowVisible(dialog)) ExitProcess(11);
        placement(dialog, 1);
        U bar = GetDlgItem(dialog, 1000);
        U label = GetDlgItem(dialog, 1001);
        int origin[2] = {0, 0}, rect[4] = {-1, 2, 19, 53};
        if (!ClientToScreen(label, origin) ||
            MapWindowPoints(label, 0, rect, 2) != (((U)origin[0] & 65535) | ((U)origin[1] << 16)) ||
            rect[0] != origin[0] - 1 || rect[1] != origin[1] + 2 ||
            rect[2] != origin[0] + 19 || rect[3] != origin[1] + 53)
            ExitProcess(12);
        MapWindowPoints(1, label, rect, 2);
        if (rect[0] != -1 || rect[1] != 2 || rect[2] != 19 || rect[3] != 53)
            ExitProcess(13);
        // The first control of the template comes first.
        if (!label || GetWindow(dialog, 5) != label || GetWindow(label, 2) != bar ||
            GetWindow(bar, 3) != label || GetWindow(bar, 2) || GetWindow(label, 3) ||
            GetWindow(bar, 0) != label || GetWindow(label, 1) != bar ||
            GetWindow(dialog, 0) != dialog || GetWindow(dialog, 2) || GetWindow(bar, 5))
            ExitProcess(10);
        if (GetTopWindow(0) != dialog || GetTopWindow(dialog) != label || GetTopWindow(label) ||
            GetTopWindow(0xdeadbeef))
            ExitProcess(8);
        if (GetCurrentThreadId() != owner || !bar)
            ExitProcess(2);
        if (SendMessageW(bar, 0x402, w, 0) != (msg == 0x401 ? 0 : 15))
            ExitProcess(3);
        if (msg == 0x402 && (SendMessageW(bar, 0x404, 5, 0) != 10 ||
                            SendMessageW(bar, 0x405, 0, 0) != 25 ||
                            SendMessageW(bar, 0x402, 0, 0) != 30))
            ExitProcess(7);
        if (msg == 0x402 && !EndDialog(dialog, 42))
            ExitProcess(5);
        return msg == 0x401 ? 23 : 47;
    }
    return 0;
}

void mainCRTStartup(void) {
#ifdef IDLE_TEST
    Sleep(250); // The parent must time out before a window exists.
#endif
    owner = GetCurrentThreadId();
    int rc = DialogBoxParamW(GetModuleHandleA(0), (const uint16_t *)101, 0, callback, 0);
    if (rc != 42 || owner == worker || WaitForSingleObject(thread, 3000) || result != 47)
        ExitProcess(6);
    if (GetTopWindow(0))
        ExitProcess(9);
    CloseHandle(thread);
    ExitProcess(0);
}
#endif
