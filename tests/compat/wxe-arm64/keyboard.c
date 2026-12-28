// SPDX-License-Identifier: MIT
// Read each keyboard DLL as a Windows application would. Explicit HKLs
// exercise all five layouts without changing the user's keyboard settings.
#include <stdint.h>
#include <stddef.h>

typedef uint8_t Byte;
typedef uint16_t W;
typedef unsigned U;
#define API __declspec(dllimport)
API void *LoadLibraryW(const W *);
API void *GetProcAddress(void *, const char *);
API int ToUnicodeEx(U, U, const Byte *, W *, int, U, uintptr_t);
API __declspec(noreturn) void ExitProcess(U);

// Prefixes of MODIFIERS, VK_TO_WCHAR_TABLE and KBDTABLES on Windows ARM64.
typedef struct { const void *keys; W highest; Byte level[8]; } Modifiers;
typedef struct { Byte key, attributes; W chars[4]; } Row;
typedef struct { const Row *rows; Byte levels, stride; } Table;
typedef struct { const Modifiers *modifiers; const Table *tables; } Layout;
typedef const Layout *(*Descriptor)(void);
_Static_assert(sizeof(Table) == 16 && sizeof(Row) == 10 &&
               offsetof(Modifiers, level) == 10, "ARM64 keyboard ABI");

enum { SHIFT = 1, ALTGR = 6, NONE = 0xf000 };
typedef struct { Byte key, bits; W expected; } Sample;
static const struct {
    const W *file;
    W language;
    Sample sample[2];
} layouts[] = {
    // Polish and US both give @ on Shift+2. Only Polish maps AltGr+A.
    {L"kbdus.dll",  0x0409, {{'2', SHIFT, '@'}, {'A', ALTGR, NONE}}},
    {L"kbdgr.dll",  0x0407, {{0xdb, 0, 0x00df}, {'Q', ALTGR, '@'}}},
    {L"kbdsg.dll",  0x0807, {{0xde, SHIFT, 0x00e9}, {'2', ALTGR, '@'}}},
    {L"kbdfr.dll",  0x040c, {{'2', 0, 0x00e9}, {'2', SHIFT, '2'}}},
    {L"kbdpl1.dll", 0x0415, {{'A', ALTGR, 0x0105}, {'A', SHIFT | ALTGR, 0x0104}}},
};

static void check(const Layout *layout, uintptr_t hkl, Sample sample, U failure) {
    const Table *table = layout->tables;
    U level = layout->modifiers->level[sample.bits];
    if (level >= table->levels) ExitProcess(failure);
    const Row *row = table->rows;
    U i = 0;
    while (i < 128 && row[i].key && row[i].key != sample.key) ++i;
    if (i == 128 || !row[i].key || row[i].chars[level] != sample.expected)
        ExitProcess(failure + 1);

    static Byte state[256];
    state[0x10] = sample.bits & 1 ? 0x80 : 0;
    state[0x11] = sample.bits & 2 ? 0x80 : 0;
    state[0x12] = sample.bits & 4 ? 0x80 : 0;
    W text[4];
    int n = ToUnicodeEx(sample.key, 0, state, text, 4, 0, hkl);
    if (sample.expected == NONE ? n != 0 : n != 1 || text[0] != row[i].chars[level])
        ExitProcess(failure + 2);
}

void mainCRTStartup(void) {
    for (U i = 0; i < sizeof layouts / sizeof layouts[0]; ++i) {
        U failure = 60 + i * 10;
        void *module = LoadLibraryW(layouts[i].file);
        if (!module) ExitProcess(failure);
        Descriptor describe = (Descriptor)GetProcAddress(module, "KbdLayerDescriptor");
        if (!describe) ExitProcess(failure + 1);
        const Layout *layout = describe();
        if (!layout || describe() != layout || !layout->modifiers ||
            layout->modifiers->highest != 7 || !layout->tables) ExitProcess(failure + 2);
        const Table *table = layout->tables;
        if (!table->rows || table->levels != 4 || table->stride != sizeof(Row))
            ExitProcess(failure + 3);
        uintptr_t hkl = layouts[i].language * 0x10001u;
        check(layout, hkl, layouts[i].sample[0], failure + 4);
        check(layout, hkl, layouts[i].sample[1], failure + 7);
    }
    ExitProcess(42);
}
