// SPDX-License-Identifier: MIT
// One invocation writes and reopens a known clipboard item, another reads it.
// Only use in a disposable guest. No real files are opened or clipboard data logged.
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
API int __stdcall IsClipboardFormatAvailable(U);

enum { CF_DIB = 8, CF_UNICODETEXT = 13, CF_HDROP = 15, GMEM_MOVEABLE = 2 };
// BITMAPINFOHEADER and a 2 by 2 bottom-up 24-bit DIB. Each row has two pad bytes.
static const uint8_t dib[] = {
    40,0,0,0, 2,0,0,0, 2,0,0,0, 1,0,24,0,
    0,0,0,0, 16,0,0,0, 0,0,0,0, 0,0,0,0, 0,0,0,0, 0,0,0,0,
    255,0,0, 255,255,255, 0,0,
    0,0,255, 0,255,0, 0,0
};
// DROPFILES uses 32-bit fields in both widths. The string adds the final NUL.
#define NAMES L"C:\\clip2522\\one file.txt\0C:\\clip2522\\gr\u00fcn.txt\0"
static const struct {
    U offset, x, y, non_client, wide;
    W paths[sizeof(NAMES) / sizeof(W)];
} drop = {20, 0, 0, 0, 1, NAMES};
static const W text[] = L"clip2522-control";

static U transfer(H window, U format, const void *payload, U size, int write) {
    const uint8_t *expected = payload;
    if (write) {
        H mem = GlobalAlloc(GMEM_MOVEABLE, size);
        uint8_t *dst = mem ? GlobalLock(mem) : 0;
        if (!dst) return 10;
        for (U i = 0; i < size; i++) dst[i] = expected[i];
        GlobalUnlock(mem);
        if (!OpenClipboard(window)) return 11;
        int sent = EmptyClipboard() && SetClipboardData(format, mem) == mem;
        int closed = CloseClipboard();
        if (!sent) { GlobalFree(mem); return 12; }
        if (!closed) return 13;
    }
    if (!IsClipboardFormatAvailable(format)) return 20;
    if (!OpenClipboard(window)) return 21;
    H data = GetClipboardData(format);
    U result = 0;
    if (!data) result = 22;
    else if (GlobalSize(data) < size) result = 23;
    else {
        const uint8_t *src = GlobalLock(data);
        if (!src) result = 24;
        else {
            for (U i = 0; i < size; i++)
                if (src[i] != expected[i]) { result = 25; break; }
            GlobalUnlock(data);
        }
    }
    return CloseClipboard() ? result : 26;
}

static int equals(const W *a, const W *b) {
    while (*a && *a == *b) { a++; b++; }
    return *a == *b;
}

void entry(void) {
    const W *cmd = GetCommandLineW(), *mode = 0;
    for (; *cmd; cmd++) if (*cmd == ' ') mode = cmd + 1;
    if (!mode || (*mode != 'p' && *mode != 'g')) ExitProcess(1);
    int write = *mode++ == 'p';
    H win = CreateWindowExW(0, L"STATIC", L"Clipboard", 0x80000000u, 0, 0, 10, 10,
                            0, 0, GetModuleHandleW(0), 0);
    if (!win) ExitProcess(2);
    U code = 1;
    if (equals(mode, L"dib")) code = transfer(win, CF_DIB, dib, sizeof dib, write);
    if (equals(mode, L"files")) code = transfer(win, CF_HDROP, &drop, 20 + sizeof(NAMES), write);
    if (equals(mode, L"text")) code = transfer(win, CF_UNICODETEXT, text, sizeof text, write);
    DestroyWindow(win);
    ExitProcess(code);
}
