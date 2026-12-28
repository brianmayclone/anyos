// SPDX-License-Identifier: MIT
// MapVirtualKey and GetKeyNameText for PE32 and PE32+. The keys with a
// character come from the layouts of anyOS, see keyboard_tables.rs.
#include "dispatcher.h"
#include "extended_keys.h"
#include "layout_keys.h"
#ifdef _M_IX86
uintptr_t __stdcall GetKeyboardLayout(u32);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
#else
uintptr_t GetKeyboardLayout(u32);
DISPATCH_IMPORT void SetLastError(u32);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
#endif

enum { LAYOUTS = sizeof layout_keys / sizeof *layout_keys, SCANS = sizeof layout_keys->key };
enum { SHIFT = 0x10, MENU = 0x12, LEFT_SHIFT = 0xa0, RIGHT_SHIFT, RIGHT_MENU = 0xa5 };

// The other keys of the main block and the number pad, which has the cursor
// keys here: Num Lock makes digits of them.
static const uint8_t fixed[SCANS] = {
    [0x01] = 0x1b, [0x0e] = 8, 9, [0x1c] = 13, 0xa2, [0x2a] = LEFT_SHIFT, [0x36] = RIGHT_SHIFT, 0x6a, 0xa4, 0x20, 0x14,
    [0x3b] = 0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x90, 0x91,
    [0x47] = 0x24, 0x26, 0x21, 0x6d, 0x25, 0x0c, 0x27, 0x6b, 0x23, 0x28, 0x22, 0x2d, 0x2e, 0x2c, [0x57] = 0x7a, 0x7b};

// The layout of the session for a handle that names none of anyOS
static const LayoutKeys *layout_of(uintptr_t handle) {
    for (int again = 0; again < 2; ++again, handle = GetKeyboardLayout(0))
        for (u32 i = 0; i < LAYOUTS; ++i)
            if (layout_keys[i].language == (handle & 0xffff)) return layout_keys + i;
    return layout_keys;
}
static u32 key_at(const LayoutKeys *layout, u32 scan) {
    if (scan < SCANS) return fixed[scan] ? fixed[scan] : layout->key[scan];
    const ExtendedKey *entry = scan >> 8 == 0xe0 ? after_e0 : scan >> 8 == 0xe1 ? after_e1 : NULL;
    for (; entry && entry->scan; ++entry)
        if (entry->scan == (scan & 0xff)) return entry->key & 0xff;
    return 0;
}
// With the prefix in the upper byte
static u32 scan_of(const LayoutKeys *layout, u32 key) {
    static const uint8_t pad[10] = {0x52, 0x4f, 0x50, 0x51, 0x4b, 0x4c, 0x4d, 0x47, 0x48, 0x49};
    if (!key || key > 0xff) return 0;
    if (key >= SHIFT && key <= MENU) key = LEFT_SHIFT + (key - SHIFT) * 2;
    if (key >= 0x60 && key <= 0x69) return pad[key - 0x60];
    if (key == 0x6e) return 0x53;
    // Keys that exist twice, such as the cursor keys, are the extended ones.
    for (const ExtendedKey *entry = after_e0; entry->scan; ++entry)
        if ((entry->key & 0xff) == key && key != 13) return 0xe000 | entry->scan;
    if (key == after_e1->key) return 0xe100 | after_e1->scan;
    for (u32 scan = 1; scan < SCANS; ++scan)
        if (key_at(layout, scan) == key) return scan;
    return 0;
}
static u16 character_of(const LayoutKeys *layout, u32 key) {
    if ((key >= 'A' && key <= 'Z') || key == 8 || key == 9 || key == 13 || key == 27 || key == 32) return (u16)key;
    if (key >= 0x60 && key <= 0x6f) return L"0123456789*+,-./"[key - 0x60];
    for (u32 scan = 1; key && scan < SCANS; ++scan)
        if (layout->key[scan] == key) return layout->character[scan];
    return 0;
}

u32 WIN(MapVirtualKeyExW, 12) MapVirtualKeyExW(u32 code, u32 type, uintptr_t handle) {
    const LayoutKeys *layout = layout_of(handle);
    u32 result;
    switch (type) {
    case 0: // MAPVK_VK_TO_VSC has no room for a prefix, Pause has no other code
        result = scan_of(layout, code);
        return result >> 8 == 0xe1 ? 0 : result & 0xff;
    case 1: // MAPVK_VSC_TO_VK does not tell left from right
        result = key_at(layout, code);
        return result >= LEFT_SHIFT && result <= RIGHT_MENU ? SHIFT + (result - LEFT_SHIFT) / 2 : result;
    case 2: return character_of(layout, code); // none waits for a second key, as in ToUnicode
    case 3: return key_at(layout, code);
    case 4: return scan_of(layout, code);
    }
    SetLastError(87);
    return 0;
}
u32 WIN(MapVirtualKeyExA, 12) MapVirtualKeyExA(u32 code, u32 type, uintptr_t handle) { return MapVirtualKeyExW(code, type, handle); }
u32 WIN(MapVirtualKeyW, 8) MapVirtualKeyW(u32 code, u32 type) { return MapVirtualKeyExW(code, type, 0); }
u32 WIN(MapVirtualKeyA, 8) MapVirtualKeyA(u32 code, u32 type) { return MapVirtualKeyExW(code, type, 0); }

static const u16 *key_name(u32 scan, int extended, u16 *one) {
    static const u16 *const pad[13] = {L"Num 7", L"Num 8", L"Num 9", L"Num -", L"Num 4", L"Num 5", L"Num 6",
                                       L"Num +", L"Num 1", L"Num 2", L"Num 3", L"Num 0", L"Num Del"};
    static const u16 *const grey[13] = {L"Home", L"Up", L"Page Up", NULL, L"Left", NULL, L"Right",
                                        NULL, L"End", L"Down", L"Page Down", L"Insert", L"Delete"};
    static const u16 *const function[12] = {L"F1", L"F2", L"F3", L"F4", L"F5", L"F6",
                                            L"F7", L"F8", L"F9", L"F10", L"F11", L"F12"};
    if (scan >= 0x47 && scan <= 0x53) return extended ? grey[scan - 0x47] : pad[scan - 0x47];
    if (scan >= 0x3b && scan <= 0x44) return function[scan - 0x3b];
    if (scan == 0x57 || scan == 0x58) return function[scan - 0x57 + 10];
    switch (scan) {
    case 0x01: return L"Esc";
    case 0x0e: return L"Backspace";
    case 0x0f: return L"Tab";
    case 0x1c: return extended ? L"Num Enter" : L"Enter";
    case 0x1d: return extended ? L"Right Ctrl" : L"Ctrl";
    case 0x2a: return L"Shift";
    case 0x35: if (extended) return L"Num /"; break;
    case 0x36: return L"Right Shift";
    case 0x37: return extended ? L"Prnt Scrn" : L"Num *";
    case 0x38: return extended ? L"Right Alt" : L"Alt";
    case 0x39: return L"Space";
    case 0x3a: return L"Caps Lock";
    case 0x45: return extended ? L"Num Lock" : L"Pause";
    case 0x46: return extended ? L"Break" : L"Scroll Lock";
    case 0x5b: return L"Left Windows";
    case 0x5c: return L"Right Windows";
    case 0x5d: return L"Application";
    }
    const LayoutKeys *layout = layout_of(0);
    one[0] = scan < SCANS && !extended ? character_of(layout, layout->key[scan]) : 0;
    one[1] = 0;
    return one;
}
int WIN(GetKeyNameTextW, 12) GetKeyNameTextW(int data, u16 *out, int capacity) {
    u16 one[2];
    int n = 0;
    if (!out || capacity <= 0) {
        SetLastError(87);
        return 0;
    }
    const u16 *name = key_name(data >> 16 & 0xff, data >> 24 & 1, one);
    for (; name && name[n] && n < capacity - 1; ++n) out[n] = name[n];
    out[n] = 0;
    return n;
}
int WIN(GetKeyNameTextA, 12) GetKeyNameTextA(int data, char *out, int capacity) {
    u16 wide[32];
    if (!out || capacity <= 0) {
        SetLastError(87);
        return 0;
    }
    int n = GetKeyNameTextW(data, wide, 32);
    n = n ? WideCharToMultiByte(0, 0, wide, n < capacity ? n : capacity - 1, out, capacity - 1, NULL, NULL) : 0;
    out[n] = 0;
    return n;
}
