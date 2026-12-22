// SPDX-License-Identifier: MIT
// A worker may read a memory DC while the owner keeps its bitmap selected.
// Serialise worker completion and owner deletion to avoid an application race.
#include <stdint.h>
typedef uint32_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(H);
API H CreateThread(void *, H, H (__stdcall *)(void *), void *, H, H *);
API H WaitForSingleObject(H, H);
API int GetExitCodeThread(H, H *);
API int CloseHandle(H);
API H CreateCompatibleDC(H);
API H CreateBitmap(int, int, unsigned, unsigned, const void *);
API H SelectObject(H, H);
API H GetPixel(H, int, int);
API int BitBlt(H, int, int, int, int, H, int, int, H);
API int DeleteDC(H);
API int DeleteObject(H);

enum { SRCCOPY = 0xcc0020 };
typedef struct { H source; int deleted; } Job;

static H __stdcall read_source(void *ptr) {
    const Job *job = ptr;
    static const H initial[] = {0x112233, 0x112233, 0x112233, 0x112233};
    H dc = CreateCompatibleDC(0);
    H bitmap = CreateBitmap(2, 2, 1, 32, initial);
    if (!dc || !bitmap || !SelectObject(dc, bitmap)) return 10;
    if (GetPixel(dc, 0, 0) != 0x332211) return 11;
    int copied = BitBlt(dc, 0, 0, 2, 2, job->source, 0, 0, SRCCOPY);
    if (job->deleted) {
        if (copied) return 20;
        if (GetPixel(dc, 0, 0) != 0x332211 || GetPixel(dc, 1, 1) != 0x332211) return 21;
    } else {
        if (!copied) return 12;
        if (GetPixel(dc, 0, 0) != 0x563412 || GetPixel(dc, 1, 0) != 0x0000ff ||
            GetPixel(dc, 0, 1) != 0x00ff00 || GetPixel(dc, 1, 1) != 0xff0000) return 13;
    }
    if (!DeleteDC(dc) || !DeleteObject(bitmap)) return 14;
    return 0;
}

static void probe(H source, int deleted) {
    Job job = {source, deleted};
    H thread = CreateThread(0, 0, read_source, &job, 0, 0);
    H status;
    if (!thread || WaitForSingleObject(thread, 10000)) ExitProcess(30);
    if (!GetExitCodeThread(thread, &status) || !CloseHandle(thread)) ExitProcess(31);
    if (status) ExitProcess(status);
}

void mainCRTStartup(void) {
    static const H pixels[] = {0x123456, 0xff0000, 0x00ff00, 0x0000ff};
    H src = CreateCompatibleDC(0);
    H bitmap = CreateBitmap(2, 2, 1, 32, pixels);
    if (!src || !bitmap || !SelectObject(src, bitmap)) ExitProcess(1);
    if (GetPixel(src, 0, 0) != 0x563412) ExitProcess(2);
    probe(src, 0);
    if (GetPixel(src, 1, 1) != 0xff0000 || DeleteObject(bitmap)) ExitProcess(3);
    if (!DeleteDC(src)) ExitProcess(4);
    // Keep the pixels allocated while testing that the DC handle is stale.
    probe(src, 1);
    if (!DeleteObject(bitmap)) ExitProcess(5);
    ExitProcess(0);
}
