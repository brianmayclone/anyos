// SPDX-License-Identifier: MIT
// One process changes a registry value while another one reads it. The reader
// must always see a whole value: one type, one size, one text.
// usage: windows_registry_shared.exe OTHER.exe   Exit code 0 if all is right.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef uint16_t W;
API(long) RegCreateKeyExW(uintptr_t, const W *, U, W *, U, U, const void *, uintptr_t *, U *);
API(long) RegSetValueExW(uintptr_t, const W *, U, U, const void *, U);
API(long) RegQueryValueExW(uintptr_t, const W *, U *, U *, void *, U *);
API(long) RegNotifyChangeKeyValue(uintptr_t, int, U, uintptr_t, int);
API(long) RegFlushKey(uintptr_t);
API(long) RegDeleteTreeW(uintptr_t, const W *);
API(long) RegCloseKey(uintptr_t);
API(U) GetTickCount(void);
API(uintptr_t) CreateEventW(void *, int, int, const W *);
API(U) WaitForSingleObject(uintptr_t, U);
API(int) GetExitCodeProcess(uintptr_t, U *);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API(W *) GetCommandLineW(void);
API(void) ExitProcess(unsigned);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { BYTES = 508, SHORT = 40, TIME = 4000 };
static const uintptr_t user = (uintptr_t)(intptr_t)(int32_t)0x80000001;
static const W folder[] = L"Software\\WxeShared";
static unsigned char value[600];

// Kind 0 and 1 have one type and size, kind 2 another size, kind 3 another type.
static long put(uintptr_t h, unsigned kind) {
    volatile unsigned char *p = value;
    for (U i = 0; i < BYTES; ++i) p[i] = (unsigned char)('a' + kind);
    return RegSetValueExW(h, L"Value", 0, kind == 3 ? 7 : 3, value, kind == 2 ? SHORT : BYTES);
}

static void reader(uintptr_t h) {
    U seen = 0, start = GetTickCount(), reads = 0;
    while (GetTickCount() - start < TIME) {
        U type = 0, bytes = sizeof value;
        CHECK(!RegQueryValueExW(h, L"Value", 0, &type, value, &bytes));
        unsigned kind = value[0] - 'a';
        CHECK(kind < 4 && type == (kind == 3 ? 7u : 3u) && bytes == (kind == 2 ? (U)SHORT : (U)BYTES));
        for (U i = 1; i < bytes; ++i) CHECK(value[i] == value[0]);
        seen |= 1u << kind;
        ++reads;
    }
    CHECK(reads > 50 && (seen & 3) == 3);
    ExitProcess(0);
}

void mainCRTStartup(void) {
    uintptr_t h;
    CHECK(!RegCreateKeyExW(user, folder, 0, 0, 0, 0xf003f, 0, &h, 0));
    W *p = GetCommandLineW(), *last = p;
    for (; *p; ++p) if (*p == ' ' && p[1] && p[1] != ' ') last = p + 1;
    if (last[0] == 'r' && !last[1]) reader(h);

    CHECK(!put(h, 0));
#ifdef _WIN64 // Watchers of 32-bit programs are never told, see #2349.
    // A watcher hears of a new value, of a changed one and of the same again.
    uintptr_t event = CreateEventW(0, 0, 0, 0);
    static const unsigned char kinds[] = {1, 1, 2, 3, 0};
    for (U i = 0; i < sizeof kinds; ++i) {
        CHECK(!RegNotifyChangeKeyValue(h, 0, 4, event, 1));
        CHECK(!put(h, kinds[i]));
        CHECK(!WaitForSingleObject(event, 5000));
    }
#endif
    CHECK(!RegFlushKey(h));

    static W line[300];
    static struct { U size; W *a, *b, *c; U d[8]; W e, f; unsigned char *g; uintptr_t std[3]; } startup;
    struct { uintptr_t process, thread; U ids[2]; } child;
    startup.size = sizeof startup;
    U n = 0;
    for (; last[n] && n < 290; ++n) line[n] = last[n];
    line[n] = ' ', line[n + 1] = 'r';
    CHECK(CreateProcessW(0, line, 0, 0, 0, 0, 0, 0, &startup, &child));
    U code = 259;
    // Mostly the same type and size, sometimes another one.
    for (U i = 0; WaitForSingleObject(child.process, 0) == 258; ++i) CHECK(!put(h, i % 16 < 14 ? i & 1 : i % 16 - 12));
    CHECK(GetExitCodeProcess(child.process, &code));
    if (code) ExitProcess(1000 + code);
    RegCloseKey(h);
    CHECK(!RegDeleteTreeW(user, folder));
    ExitProcess(0);
}
