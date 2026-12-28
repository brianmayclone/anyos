// SPDX-License-Identifier: MIT
// GTK finds the library of the active keyboard layout in the registry and reads
// its tables. They have to agree with VkKeyScanW. The exit code is the line of
// the failed check. PE32 and PE32+.
#include <stddef.h>
#include <stdint.h>
typedef unsigned U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
API void __stdcall ExitProcess(U);
API U __stdcall GetSystemDirectoryA(char *, U);
API H __stdcall LoadLibraryA(const char *);
API void *__stdcall GetProcAddress(H, const char *);
API int __stdcall GetKeyboardLayoutNameA(char *);
API short __stdcall VkKeyScanW(W);
API long __stdcall RegOpenKeyExA(H, const char *, U, U, H *);
API long __stdcall RegQueryValueExA(H, const char *, U *, U *, void *, U *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
// Pointers of kbd.h have 64 bits on 64-bit Windows, in both widths.
typedef struct { uint64_t keys; W highest; uint8_t level[8]; } Modifiers;
typedef struct { uint64_t rows; uint8_t levels, size; } Table;
typedef struct { uint64_t modifiers, tables, dead, names[3], scans; uint8_t scan_count; uint64_t e0, e1; U flags; } Layout;
typedef struct { uint8_t key, attributes; W character[1]; } Row;
#define AT(type, value) ((const type *)(uintptr_t)(value))

static int find(const Layout *l, U key, U level, W character) {
    for (const Table *t = AT(Table, l->tables); t->rows; ++t)
        for (const uint8_t *row = AT(uint8_t, t->rows); *row; row += t->size)
            if (*row == key) return level < t->levels && ((const Row *)row)->character[level] == character;
    return 0;
}
void __stdcall start(void) {
    static char path[400] = "SYSTEM\\CurrentControlSet\\Control\\Keyboard Layouts\\", name[9];
    CHECK(GetKeyboardLayoutNameA(name));
    U n = 0, type = 0, size = 100;
    while (path[n]) ++n;
    for (U i = 0; i < 9; ++i) path[n + i] = name[i];
    H key, library;
    CHECK(!RegOpenKeyExA((H)(intptr_t)(int)0x80000002, path, 0, 1, &key));
    n = GetSystemDirectoryA(path, 200);
    CHECK(n && n < 200);
    path[n++] = '\\';
    CHECK(!RegQueryValueExA(key, "Layout File", 0, &type, path + n, &size) && type == 1 && size > 5);
    CHECK((library = LoadLibraryA(path)));
    uint64_t (*describe)(void) = (uint64_t (*)(void))GetProcAddress(library, "KbdLayerDescriptor");
    CHECK(describe);
    const Layout *l = AT(Layout, describe());
    CHECK(l && l == AT(Layout, describe()) && l->flags >> 16 == 1);
    const Modifiers *m = AT(Modifiers, l->modifiers);
    const uint8_t *keys = AT(uint8_t, m->keys);
    CHECK(keys[0] == 0x10 && keys[1] == 1 && keys[2] == 0x11 && keys[3] == 2 && keys[4] == 0x12 && keys[5] == 4 && !keys[6]);
    CHECK(m->highest >= 6 && m->level[0] == 0 && m->level[1] == 1);
    for (W c = 33; c < 127; ++c) {
        const short scan = VkKeyScanW(c);
        if (scan == -1) continue;
        const U modifiers = (scan >> 8) & 7;
        CHECK(modifiers <= m->highest && m->level[modifiers] != 15);
        CHECK(find(l, scan & 255, m->level[modifiers], c));
    }
    CHECK(find(l, 13, 0, 13) && find(l, 0x60, 0, '0'));
    const W *scans = AT(W, l->scans);
    CHECK(l->scan_count > 0x53 && scans[0x1e] == 'A' && scans[0x2a] == 0xa0 && scans[0x36] == 0x1a1 && scans[0x3b] == 0x70);
    const uint8_t *e0 = AT(uint8_t, l->e0);
    while (e0[0] && e0[0] != 0x4b) e0 += 4;
    CHECK(e0[0] == 0x4b && *(const W *)(e0 + 2) == 0x125);
    ExitProcess(0);
}
