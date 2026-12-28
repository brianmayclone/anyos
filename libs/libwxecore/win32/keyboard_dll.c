// SPDX-License-Identifier: MIT
// The tables of a keyboard library such as KBDGR.DLL, for PE32 and PE32+.
// GTK reads them to know which key and which modifiers make a character. The
// characters come from the layouts of anyOS, see keyboard.h. The structures
// are those of kbd.h in the Windows driver kit; on 64-bit Windows their
// pointers have 64 bits in 32-bit programs too.
#include "dispatcher.h"
#ifdef _M_IX86
uintptr_t __stdcall GetKeyboardLayout(u32);
int __stdcall ToUnicodeEx(u32, u32, const uint8_t *, u16 *, int, u32, uintptr_t);
u32 __stdcall MapVirtualKeyW(u32, u32);
#else
int ToUnicodeEx(u32, u32, const uint8_t *, u16 *, int, u32, uintptr_t);
DISPATCH_IMPORT u32 MapVirtualKeyW(u32, u32);
#endif

typedef union { const void *at; uint64_t bits; } Long;
typedef struct { uint8_t key, bits; } ModifierKey;
typedef struct { Long keys; u16 highest; uint8_t level[8]; } Modifiers;
typedef struct { uint8_t key, attributes; u16 character[4]; } Characters;
typedef struct { uint8_t key, attributes; u16 character[1]; } Digit;
typedef struct { Long rows; uint8_t levels, size; } Table;
typedef struct { uint8_t scan; u16 key; } Extended;
typedef struct { uint8_t scan; Long name; } KeyName;
typedef struct {
    Long modifiers, tables, dead_keys, names, extended_names, dead_names, scans;
    uint8_t scan_count;
    Long e0, e1;
    u32 flags;
    uint8_t ligature_length, ligature_size;
    Long ligatures;
} Layout;

enum { SHIFT = 1, CONTROL = 2, ALT = 4, NO_LEVEL = 0x0f, NO_CHARACTER = 0xf000, CAPS = 1 };
enum { EXTENDED = 0x100, MULTIPLE = 0x200, SPECIAL = 0x400, KEYPAD = 0x800, ALT_GR = 1, VERSION = 0x10000 };
enum { LAYOUTS = 5, KEYS = 128, SCANS = 0x59 };

static const ModifierKey modifier_keys[] = {{0x10, SHIFT}, {0x11, CONTROL}, {0x12, ALT}, {0, 0}};
static const Digit digits[] = {
    {0x60, 0, {'0'}}, {0x61, 0, {'1'}}, {0x62, 0, {'2'}}, {0x63, 0, {'3'}}, {0x64, 0, {'4'}}, {0x65, 0, {'5'}},
    {0x66, 0, {'6'}}, {0x67, 0, {'7'}}, {0x68, 0, {'8'}}, {0x69, 0, {'9'}}, {0, 0, {0}}};
static const Extended after_e0[] = {
    {0x10, 0x1b1}, {0x19, 0x1b0}, {0x1c, 0x10d}, {0x1d, 0x1a3}, {0x20, 0x1ad}, {0x21, 0x1b7}, {0x22, 0x1b3},
    {0x24, 0x1b2}, {0x2e, 0x1ae}, {0x30, 0x1af}, {0x32, 0x1ac}, {0x35, 0x16f}, {0x37, 0x12c}, {0x38, 0x1a5},
    {0x46, 0x103}, {0x47, 0x124}, {0x48, 0x126}, {0x49, 0x121}, {0x4b, 0x125}, {0x4d, 0x127}, {0x4f, 0x123},
    {0x50, 0x128}, {0x51, 0x122}, {0x52, 0x12d}, {0x53, 0x12e}, {0x5b, 0x15b}, {0x5c, 0x15c}, {0x5d, 0x15d}, {0, 0}};
static const Extended after_e1[] = {{0x1d, 0x13}, {0, 0}}; // Pause
static const KeyName no_names[1];
static const Long no_dead_names[1];

typedef struct {
    Layout layout;
    Modifiers modifiers;
    Table tables[3];
    Characters rows[KEYS];
    u16 scans[SCANS];
    u32 state; // 0 empty, 1 being filled, 2 complete
} Library;
static Library libraries[LAYOUTS];
// The order of GetKeyboardLayout in keyboard.h.
static const u16 languages[LAYOUTS] = {0x0409, 0x0407, 0x0807, 0x040c, 0x0415};

static u16 character(u32 key, u32 level, uintptr_t layout) {
    static const uint8_t bits[4] = {0, SHIFT, CONTROL | ALT, SHIFT | CONTROL | ALT};
    uint8_t state[256] = {0};
    u16 out[4];
    for (u32 i = 0; modifier_keys[i].key; ++i)
        if (bits[level] & modifier_keys[i].bits) state[modifier_keys[i].key] = 0x80;
    return ToUnicodeEx(key, 0, state, out, 4, 0, layout) == 1 ? out[0] : NO_CHARACTER;
}
static int is_keypad_digit(u32 key) { return key >= 0x60 && key <= 0x69; }
static u16 scan_entry(u32 scan) {
    u32 key = MapVirtualKeyW(scan, 3); // with left and right told apart
    if (!key) return 0xff; // no key
    if (key == 0xa1) return (u16)(key | EXTENDED);
    if (key == 0x90) return (u16)(key | EXTENDED | MULTIPLE);
    if (key == 0x91 || key == 0x6a) return (u16)(key | MULTIPLE);
    if (scan >= 0x47 && scan <= 0x53 && key != 0x6b && key != 0x6d) return (u16)(key | SPECIAL | KEYPAD);
    return (u16)key;
}
static void fill(Library *l, uintptr_t layout) {
    u32 used = 0;
    int alt_gr = 0;
    for (u32 key = 1; key < 255 && used < KEYS - 1; ++key) {
        Characters row = {(uint8_t)key, 0, {0}};
        int any = 0;
        if (is_keypad_digit(key)) continue;
        for (u32 i = 0; i < 4; ++i) {
            row.character[i] = character(key, i, layout);
            if (row.character[i] == NO_CHARACTER) continue;
            any = 1;
            // The control keys give their character with every modifier.
            if (i > 1 && row.character[i] == row.character[0]) row.character[i] = NO_CHARACTER;
            else if (i > 1) alt_gr = 1;
        }
        if (!any) continue;
        if (key >= 'A' && key <= 'Z') row.attributes = CAPS;
        l->rows[used++] = row;
    }
    l->tables[0] = (Table){{l->rows}, 4, sizeof(Characters)};
    l->tables[1] = (Table){{digits}, 1, sizeof(Digit)}; // last, so that the main keys are found first
    l->modifiers = (Modifiers){{modifier_keys}, 7, {0, 1, NO_LEVEL, NO_LEVEL, NO_LEVEL, NO_LEVEL, 2, 3}};
    for (u32 scan = 0; scan < SCANS; ++scan) l->scans[scan] = scan_entry(scan);
    l->layout = (Layout){.modifiers = {&l->modifiers}, .tables = {l->tables}, .names = {no_names},
                         .extended_names = {no_names}, .dead_names = {no_dead_names}, .scans = {l->scans},
                         .scan_count = SCANS, .e0 = {after_e0}, .e1 = {after_e1},
                         .flags = VERSION | (alt_gr ? ALT_GR : 0)};
}
// The result has 64 bits in both widths.
static uint64_t describe(u32 number) {
    Library *l = libraries + number;
    for (;;) {
        u32 state = 0;
        if (__atomic_compare_exchange_n(&l->state, &state, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_ACQUIRE)) {
            fill(l, languages[number] * 0x10001u);
            __atomic_store_n(&l->state, 2, __ATOMIC_RELEASE);
            break;
        }
        if (state == 2) break;
        Sleep(0);
    }
    return (Long){&l->layout}.bits;
}
#ifdef _M_IX86
// All libraries are one module here. The session has a single layout, and that
// is the only one GetKeyboardLayoutList offers.
__declspec(dllexport) uint64_t KbdLayerDescriptor(void) {
    const u16 language = (u16)GetKeyboardLayout(0);
    u32 i = 0;
    while (i < LAYOUTS - 1 && languages[i] != language) ++i;
    return describe(i);
}
#else
// rootfs.rs gives each library its own.
__declspec(dllexport) uint64_t WxeKeyboardUs(void) { return describe(0); }
__declspec(dllexport) uint64_t WxeKeyboardGerman(void) { return describe(1); }
__declspec(dllexport) uint64_t WxeKeyboardSwiss(void) { return describe(2); }
__declspec(dllexport) uint64_t WxeKeyboardFrench(void) { return describe(3); }
__declspec(dllexport) uint64_t WxeKeyboardPolish(void) { return describe(4); }
#endif
