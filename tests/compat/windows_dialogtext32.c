// SPDX-License-Identifier: MIT
// PE32 ACP is UTF-8. Counts exclude the NUL and are in bytes for A APIs.
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U CreateThread(void *, U, U (__stdcall *)(void *), void *, U, U *);
API U WaitForSingleObject(U, U);
API int GetExitCodeThread(U, U *);
API int CloseHandle(U);
API U GetTickCount(void);
API int IsWindowUnicode(U);
API int PeekMessageW(void *, U, U, U, U);
API unsigned short RegisterClassExA(const U *);
API unsigned short RegisterClassExW(const U *);
API U DefWindowProcA(U, U, U, U);
API U DefWindowProcW(U, U, U, U);
API U CreateWindowExA(U, const char *, const char *, U, int, int, int, int, U, U, U, U);
API U CreateWindowExW(U, const uint16_t *, const uint16_t *, U, int, int, int, int, U, U, U, U);
API int DestroyWindow(U);
API int GetWindowTextA(U, char *, int);
API int GetWindowTextLengthA(U);
API int GetDlgItemTextA(U, int, char *, int);
API int SetDlgItemTextA(U, int, const char *);
API int GetWindowTextW(U, uint16_t *, int);

static const char text[] = "X\xc3\xa4\xe2\x82\xac\xf0\x9f\x98\x80!";
static void check_text(U h, U base) {
    // Every possible cut through two-, three- and four-byte characters.
    static const char sizes[] = {0, 0, 1, 1, 3, 3, 3, 6, 6, 6, 6, 10, 11};
    if (GetWindowTextLengthA(h) != 11) ExitProcess(base);
    for (int cap = 0; cap <= 12; ++cap) {
        char out[13];
        for (int i = 0; i < 13; ++i) out[i] = '?';
        int n = GetWindowTextA(h, out, cap);
        if (n != sizes[cap] || out[cap] != '?' || (cap && out[n])) ExitProcess(base+1);
        for (int i = 0; i < n; ++i)
            if (out[i] != text[i]) ExitProcess(base+2);
    }
}
// This thread has no window of its own. Metadata must still identify the
// registered class before SendMessage routes text to the owner thread.
static U __stdcall reader(void *arg) {
    U *windows = arg;
    if (IsWindowUnicode(windows[0])) return 50;
    if (IsWindowUnicode(windows[1])) return 51;
    if (!IsWindowUnicode(windows[2])) return 52;
    char out[13];
    if (GetWindowTextLengthA(windows[0]) != 11 ||
        GetWindowTextA(windows[0], out, 12) != 11 || out[11]) return 53;
    for (U i = 0; i < 11; ++i)
        if (out[i] != text[i]) return 54;
    return 0;
}

static void cross_thread(U parent, U child, U wide) {
    U windows[] = {parent, child, wide};
    U thread = CreateThread(0, 0, reader, windows, 0, 0);
    if (!thread) ExitProcess(55);
    U start = GetTickCount(), msg[12];
    for (;;) {
        PeekMessageW(msg, 0, 0, 0, 0);
        U wait = WaitForSingleObject(thread, 5);
        if (!wait) break;
        if (wait != 258 || GetTickCount() - start > 10000) ExitProcess(56);
    }
    U status;
    if (!GetExitCodeThread(thread, &status) || !CloseHandle(thread)) ExitProcess(57);
    if (status) ExitProcess(status);
}

void mainCRTStartup(void) {
    static const char name[] = "Text32";
    static const U a[12] = {sizeof a, 0, (U)DefWindowProcA, [10]=(U)name};
    static const U w[12] = {sizeof w, 0, (U)DefWindowProcW, [10]=(U)L"Wide32"};
    if (!RegisterClassExA(a) || !RegisterClassExW(w)) ExitProcess(10);
    U h = CreateWindowExA(0, name, text, 0x10000000, 25, 25, 300, 160, 0, 0, 0, 0);
    if (!h) ExitProcess(11);
    check_text(h, 20);
    U child = CreateWindowExA(0, "EDIT", "old", 0x50000000, 5, 5, 200, 30, h, 42, 0, 0);
    if (!child || !SetDlgItemTextA(h, 42, text)) ExitProcess(12);
    check_text(child, 30);
    uint16_t wide[8];
    if (GetWindowTextW(child, wide, 8) != 6 || wide[1] != 0xe4 || wide[2] != 0x20ac ||
        wide[3] != 0xd83d || wide[4] != 0xde00 || wide[6]) ExitProcess(13);
    char out[16];
    if (GetDlgItemTextA(h, 42, out, 9) != 6 || out[6] || out[5] != text[5]) ExitProcess(14);
    if (SetDlgItemTextA(h, 99, text) || GetDlgItemTextA(h, 99, out, 16)) ExitProcess(15);
    out[0] = '?';
    if (!SetDlgItemTextA(h, 42, "") || GetWindowTextLengthA(child) ||
        GetDlgItemTextA(h, 42, out, 16) || out[0]) ExitProcess(16);
    U other = CreateWindowExW(0, L"Wide32", L"X\u00e4\u20ac\U0001f600!", 0x10000000,
                             40, 40, 300, 160, 0, 0, 0, 0);
    if (!other) ExitProcess(17);
    check_text(other, 40);
    U custom = CreateWindowExA(0, name, "Custom", 0x50000000, 5, 50, 120, 25, other, 43, 0, 0);
    if (!custom) ExitProcess(19);
    cross_thread(h, custom, other);
    if (!DestroyWindow(other) || !DestroyWindow(h)) ExitProcess(18);
    ExitProcess(0);
}
