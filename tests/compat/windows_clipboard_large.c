// SPDX-License-Identifier: MIT
// Use only on a disposable desktop. Every invocation is a fresh process.
// p writes CF_UNICODETEXT. g checks every UTF-16 unit including the terminator.
// Tags a/b/c distinguish writers. d fills all 1 Mi UTF-16 units with ASCII.
// px tries 1 MiB + 1 in UTF-8. A separate reader checks the preceding item.
#include <stdint.h>
typedef uintptr_t H;
typedef uint16_t W;
typedef unsigned U;
#define API __declspec(dllimport)
API H __stdcall GlobalAlloc(U, uintptr_t);
API void *__stdcall GlobalLock(H);
API int __stdcall GlobalUnlock(H);
API uintptr_t __stdcall GlobalSize(H);
API H __stdcall GlobalFree(H);
API H __stdcall GetModuleHandleW(const W *);
API const W *__stdcall GetCommandLineW(void);
API __declspec(noreturn) void __stdcall ExitProcess(U);
API H __stdcall CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API int __stdcall DestroyWindow(H);
API int __stdcall OpenClipboard(H);
API int __stdcall CloseClipboard(void);
API int __stdcall EmptyClipboard(void);
API H __stdcall SetClipboardData(U, H);
API H __stdcall GetClipboardData(U);

enum { CF_UNICODETEXT = 13, GMEM_MOVEABLE = 2, LIMIT = 1024 * 1024, EDGE = 65535 };

// Native marker is 15 UTF-8 bytes. The emoji straddles the former limit.
// Publishing changes CRLF to LF, reading expands both LFs. Lone CR survives.
static const W from_win[] = {0xd83d, 0xdc27, 0xe4, 0x20ac, '\r', 'X', '\r', '\n', 'Y', '\n', 'Z'};
static const W to_win[] = {0xd83d, 0xdc27, 0xe4, 0x20ac, '\r', 'X', '\r', '\n', 'Y', '\r', '\n', 'Z'};

static U transfer(H win, W tag, int write) {
    const W *marker = write ? from_win : to_win;
    U middle = write ? sizeof from_win / sizeof(W) : sizeof to_win / sizeof(W);
    U bytes = LIMIT + (tag == 'x');
    U units = tag == 'd' ? bytes : bytes - 15 + middle;
    U size = (units + 1) * sizeof(W);
    if (!OpenClipboard(win)) return 10;
    if (write && !EmptyClipboard()) return 11;
    H h = write ? GlobalAlloc(GMEM_MOVEABLE, size) : GetClipboardData(CF_UNICODETEXT);
    if (!h || GlobalSize(h) < size) return 12;
    W *data = GlobalLock(h);
    if (!data) return 13;
    U result = 0;
    for (U i = 0; i <= units; ++i) {
        W expected;
        if (i == units) expected = 0;
        else if (!i || i == units - 1) expected = tag;
        else if (tag != 'd' && i >= EDGE && i < EDGE + middle) expected = marker[i - EDGE];
        else {
            U offset = i;
            if (tag != 'd' && i >= EDGE + middle) offset += 15 - middle;
            expected = 'A' + offset % 26;
        }
        if (write) data[i] = expected;
        else if (data[i] != expected) {
            result = i < EDGE ? 20 : i < EDGE + middle ? 21 : i < units ? 22 : 23;
            break;
        }
    }
    GlobalUnlock(h);
    if (write && SetClipboardData(CF_UNICODETEXT, h) != h) {
        GlobalFree(h);
        result = 14;
    }
    return result;
}

void entry(void) {
    const W *mode = 0;
    for (const W *p = GetCommandLineW(); *p; ++p) if (*p == ' ') mode = p + 1;
    if (!mode || (*mode != 'p' && *mode != 'g') || !mode[1] || mode[2]) ExitProcess(1);
    if ((mode[1] < 'a' || mode[1] > 'd') && !(mode[0] == 'p' && mode[1] == 'x')) ExitProcess(1);
    H win = CreateWindowExW(0, L"STATIC", L"Clipboard", 0x80000000u, 0, 0, 10, 10,
                            0, 0, GetModuleHandleW(0), 0);
    if (!win) ExitProcess(2);
    U result = transfer(win, mode[1], mode[0] == 'p');
    if (result != 10 && !CloseClipboard() && !result) result = 15;
    DestroyWindow(win);
    ExitProcess(result);
}
