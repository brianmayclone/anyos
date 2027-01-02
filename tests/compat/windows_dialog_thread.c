// SPDX-License-Identifier: MIT
// GTK shows a file dialog from a thread without any window, for a window of
// the main thread. The dialog appears, the owner takes no input meanwhile, and
// Escape ends it without an error. The second dialog has no owner, and a file
// type with more than 512 characters. Press Escape twice. The exit code is the
// line of the failed check. PE32 and PE32+.
#include <stddef.h>
#include <stdint.h>
typedef unsigned U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
API void __stdcall ExitProcess(U);
API H __stdcall CreateThread(void *, uintptr_t, U (__stdcall *)(void *), void *, U, U *);
API U __stdcall MsgWaitForMultipleObjects(U, const H *, int, U, U);
API int __stdcall GetExitCodeThread(H, U *);
API H __stdcall CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API int __stdcall IsWindowEnabled(H);
API int __stdcall PeekMessageW(void *, H, U, U, U);
API H __stdcall DispatchMessageW(const void *);
API int __stdcall GetOpenFileNameW(void *);
API U __stdcall CommDlgExtendedError(void);
#define CHECK(x) do { if (!(x)) return __LINE__; } while (0)
typedef struct {
    U size;
    H owner, instance;
    const W *filters;
    H custom;
    U custom_capacity, index;
    W *file;
    U capacity;
    H title_buffer;
    U title_capacity;
    const W *folder, *title;
    U flags;
    W offset, extension;
    H rest[6];
} OpenName;
static H window;

static U __stdcall ask(void *unused) {
    (void)unused;
    static W file[260], types[3000] = L"Sources";
    static OpenName n;
    n.size = sizeof(void *) == 8 ? 152 : 88;
    n.owner = window, n.file = file, n.capacity = 260, n.title = L"With an owner";
    CHECK(!GetOpenFileNameW(&n) && !CommDlgExtendedError() && n.owner == window);
    CHECK(IsWindowEnabled(window));
    // Qt includes all media extensions in the visible label as well.
    U at = 7;
    while (at < 872) types[at++] = 'a';
    types[at++] = 0;
    for (U i = 0; i < 400; ++i) {
        const W ending[] = {'*', '.', (W)('a' + i / 26), (W)('a' + i % 26), ';'};
        for (U k = 0; k < 5; ++k) types[at++] = ending[k];
    }
    types[at - 1] = 0;
    n.owner = 0, n.filters = types, n.index = 1, n.title = L"Without an owner";
    CHECK(!GetOpenFileNameW(&n) && !CommDlgExtendedError());
    // Too many characters end with an error, and the owner takes input again.
    static W many[70000];
    at = 0;
    for (U i = 0; i < 24; ++i) {
        many[at++] = 'a', many[at++] = 0;
        for (U k = 0; k < 2900; ++k) many[at++] = 'b';
        many[at++] = 0;
    }
    many[at] = 0;
    n.owner = window, n.filters = many;
    CHECK(!GetOpenFileNameW(&n) && CommDlgExtendedError() == 2 && IsWindowEnabled(window));
    return 0;
}
static U run(void) {
    CHECK((window = CreateWindowExW(0, L"STATIC", L"Owner", 0x10cf0000, 100, 100, 400, 200, 0, 0, 0, 0)));
    const H thread = CreateThread(0, 0, ask, 0, 0, 0);
    CHECK(thread);
    U locked = 0, code;
    while (MsgWaitForMultipleObjects(1, &thread, 0, 100, 0x4ff)) {
        uint64_t message[8];
        while (PeekMessageW(message, 0, 0, 0, 1)) DispatchMessageW(message);
        if (!IsWindowEnabled(window)) locked = 1;
    }
    CHECK(GetExitCodeThread(thread, &code));
    if (code) return code;
    CHECK(locked);
    return 0;
}
void __stdcall start(void) { ExitProcess(run()); }
