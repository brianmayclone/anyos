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
#define FIRST L"C:\\clip2522\\one file.txt\0"
#define SECOND L"C:\\clip2522\\gr\u00fcn.txt\0"
typedef struct {
    U offset, x, y, non_client, wide;
    W paths[sizeof(FIRST SECOND) / sizeof(W)];
} Drop;
static const Drop drop = {20, 0, 0, 0, 1, FIRST SECOND};
static const Drop sorted = {20, 0, 0, 0, 1, SECOND FIRST};
static const W text[] = L"clip2522-control";

// The caller opens and empties the clipboard once per selection.
static U offer(U format, const void *payload, U size) {
    H mem = GlobalAlloc(GMEM_MOVEABLE, size);
    uint8_t *dst = mem ? GlobalLock(mem) : 0;
    if (!dst) {
        if (mem) GlobalFree(mem);
        return 10;
    }
    for (U i = 0; i < size; i++) dst[i] = ((const uint8_t *)payload)[i];
    GlobalUnlock(mem);
    if (SetClipboardData(format, mem) == mem) return 0;
    GlobalFree(mem);
    return 12;
}

static U transfer(H window, U format, const void *payload, U size, int write) {
    const uint8_t *expected = payload;
    if (write) {
        if (!OpenClipboard(window)) return 11;
        U error = EmptyClipboard() ? offer(format, payload, size) : 12;
        if (!CloseClipboard()) return 13;
        if (error) return error;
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

// Both local formats must remain readable after publishing one desktop item.
static U mixed(H window, int files_first) {
    if (!OpenClipboard(window)) return 11;
    U error = EmptyClipboard() ? 0 : 12;
    for (int i = 0; !error && i < 2; ++i) {
        if (i != files_first) error = offer(CF_HDROP, &drop, 20 + sizeof(drop.paths));
        else error = offer(CF_UNICODETEXT, text, sizeof text);
    }
    if (!CloseClipboard()) return 13;
    if (!error) error = transfer(window, CF_UNICODETEXT, text, sizeof text, 0);
    if (!error) error = transfer(window, CF_HDROP, &drop, 20 + sizeof(drop.paths), 0);
    return error;
}

static int equals(const W *a, const W *b) {
    while (*a && *a == *b) { a++; b++; }
    return *a == *b;
}

#ifdef _WIN64
typedef struct { H process, thread; U pid, tid; } Child;
API U __stdcall GetModuleFileNameW(H, W *, U);
API H __stdcall CreateJobObjectW(void *, const W *);
API int __stdcall SetInformationJobObject(H, U, const void *, U);
API int __stdcall AssignProcessToJobObject(H, H);
API int __stdcall CreateProcessW(const W *, W *, void *, void *, int, U, void *, void *, void *, Child *);
API U __stdcall ResumeThread(H);
API U __stdcall WaitForSingleObject(H, U);
API int __stdcall GetExitCodeProcess(H, U *);
API int __stdcall TerminateProcess(H, U);

// A process cannot assign itself to a WXE job. Start a suspended copy,
// restrict only the requested direction and return the child's result.
static U restricted(const W *mode) {
    int child32 = mode[0] == '3' && mode[1] == '2';
    if (child32) mode += 2;
    U flags = *mode == 'p' ? 4 : 2;
    H job = CreateJobObjectW(0, 0);
    if (!job || !SetInformationJobObject(job, 4, &flags, sizeof flags)) return 30;
    W path[512], line[544];
    U n = GetModuleFileNameW(0, path, 512);
    if (!n || n >= 512) return 31;
    if (child32) {
        if (n < 10 || !equals(path + n - 10, L"clip64.exe")) return 36;
        path[n-6] = '3';
        path[n-5] = '2';
    }
    line[0] = '"';
    for (U i = 0; i < n; ++i) line[i+1] = path[i];
    line[++n] = '"';
    line[++n] = ' ';
    while (*mode && n < 542) line[++n] = *mode++;
    if (*mode) return 32;
    line[++n] = 0;
    static H startup[13] = {104};
    Child child;
    if (!CreateProcessW(path, line, 0, 0, 0, 4, 0, 0, startup, &child)) return 33;
    if (!AssignProcessToJobObject(job, child.process) || ResumeThread(child.thread) == UINT32_MAX
        || WaitForSingleObject(child.process, 20000)) {
        TerminateProcess(child.process, 34);
        return 34;
    }
    U code;
    return GetExitCodeProcess(child.process, &code) ? code : 35;
}

#endif

void entry(void) {
    const W *cmd = GetCommandLineW(), *mode = 0;
    for (; *cmd; cmd++) if (*cmd == ' ') mode = cmd + 1;
#ifdef _WIN64
    if (mode && *mode == 'j') ExitProcess(restricted(mode+1));
#endif
    if (!mode || (*mode != 'p' && *mode != 'g')) ExitProcess(1);
    int write = *mode++ == 'p';
    H win = CreateWindowExW(0, L"STATIC", L"Clipboard", 0x80000000u, 0, 0, 10, 10,
                            0, 0, GetModuleHandleW(0), 0);
    if (!win) ExitProcess(2);
    U code = 1;
    if (write && equals(mode, L"filestext")) code = mixed(win, 1);
    if (write && equals(mode, L"textfiles")) code = mixed(win, 0);
    if (equals(mode, L"dib")) code = transfer(win, CF_DIB, dib, sizeof dib, write);
    if (equals(mode, L"files")) code = transfer(win, CF_HDROP, &drop, 20 + sizeof(drop.paths), write);
    if (!write && equals(mode, L"finder")) code = transfer(win, CF_HDROP, &sorted, 20 + sizeof(sorted.paths), 0);
    if (equals(mode, L"text")) code = transfer(win, CF_UNICODETEXT, text, sizeof text, write);
    DestroyWindow(win);
    ExitProcess(code);
}
