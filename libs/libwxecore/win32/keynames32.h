// SPDX-License-Identifier: MIT
// Scan code set 1 of the standard keyboard, shared by the key queries.
static const u8 scan_vk[0x59] = {
    0, 0x1b, '1', '2', '3', '4', '5', '6', '7', '8', '9', '0', 0xbd, 0xbb, 8, 9,
    'Q', 'W', 'E', 'R', 'T', 'Y', 'U', 'I', 'O', 'P', 0xdb, 0xdd, 13, 0x11, 'A', 'S',
    'D', 'F', 'G', 'H', 'J', 'K', 'L', 0xba, 0xde, 0xc0, 0x10, 0xdc, 'Z', 'X', 'C', 'V',
    'B', 'N', 'M', 0xbc, 0xbe, 0xbf, 0x10, 0x6a, 0x12, 0x20, 0x14, 0x70, 0x71, 0x72, 0x73, 0x74,
    0x75, 0x76, 0x77, 0x78, 0x79, 0x90, 0x91, 0x24, 0x26, 0x21, 0x6d, 0x25, 0x0c, 0x27, 0x6b, 0x23,
    0x28, 0x22, 0x2d, 0x2e, 0x2c, 0, 0xe2, 0x7a, 0x7b};

static u32 vk_scan(u32 vk) {
    static const u8 keypad[10] = {0x52, 0x4f, 0x50, 0x51, 0x4b, 0x4c, 0x4d, 0x47, 0x48, 0x49};
    static const u8 sides[6] = {0x2a, 0x36, 0x1d, 0x1d, 0x38, 0x38};
    if (vk >= 0x60 && vk <= 0x69) return keypad[vk - 0x60];
    if (vk >= 0xa0 && vk <= 0xa5) return sides[vk - 0xa0];
    switch (vk) {
    case 0x5b: case 0x5c: case 0x5d: return vk;
    case 0x6e: return 0x53;
    case 0x6f: return 0x35;
    case 0x13: return 0x45;
    }
    for (u32 i = 1; i < sizeof scan_vk; ++i)
        if (vk && scan_vk[i] == vk) return i;
    return 0;
}
static u32 vk_char(u32 vk) {
    if ((vk >= '0' && vk <= '9') || (vk >= 'A' && vk <= 'Z')) return vk;
    if (vk == 8 || vk == 9 || vk == 13 || vk == 27 || vk == 32) return vk;
    if (vk >= 0x60 && vk <= 0x6f) return "0123456789*+,-./"[vk - 0x60];
    if (vk >= 0xba && vk <= 0xc0) return ";=,-./`"[vk - 0xba];
    if (vk >= 0xdb && vk <= 0xde) return "[\\]'"[vk - 0xdb];
    return 0;
}
u32 WIN(MapVirtualKeyW, 8) MapVirtualKeyW(u32 code, u32 type) {
    u32 vk = code < sizeof scan_vk ? scan_vk[code] : 0;
    switch (type) {
    case 0: return vk_scan(code);
    case 1: return vk;
    case 2: return vk_char(code);
    case 3: return code == 0x36 ? 0xa1 : vk == 0x10 ? 0xa0 : vk == 0x11 ? 0xa2 : vk == 0x12 ? 0xa4 : vk;
    }
    return fail(87);
}
u32 WIN(MapVirtualKeyA, 8) MapVirtualKeyA(u32 code, u32 type) { return MapVirtualKeyW(code, type); }

static const char *key_name(u32 scan, int extended, char *one) {
    static const char *const pad[13] = {"Num 7", "Num 8", "Num 9", "Num -", "Num 4", "Num 5", "Num 6",
                                        "Num +", "Num 1", "Num 2", "Num 3", "Num 0", "Num Del"};
    static const char *const grey[13] = {"Home", "Up", "Page Up", NULL, "Left", NULL, "Right",
                                         NULL, "End", "Down", "Page Down", "Insert", "Delete"};
    static const char *const function[12] = {"F1", "F2", "F3", "F4", "F5", "F6",
                                             "F7", "F8", "F9", "F10", "F11", "F12"};
    if (scan >= 0x47 && scan <= 0x53) return extended ? grey[scan - 0x47] : pad[scan - 0x47];
    if (scan >= 0x3b && scan <= 0x44) return function[scan - 0x3b];
    if (scan == 0x57 || scan == 0x58) return function[scan - 0x57 + 10];
    switch (scan) {
    case 0x01: return "Esc";
    case 0x0e: return "Backspace";
    case 0x0f: return "Tab";
    case 0x1c: return extended ? "Num Enter" : "Enter";
    case 0x1d: return extended ? "Right Ctrl" : "Ctrl";
    case 0x2a: return "Shift";
    case 0x35: if (extended) return "Num /"; break;
    case 0x36: return "Right Shift";
    case 0x37: return extended ? "Prnt Scrn" : "Num *";
    case 0x38: return extended ? "Right Alt" : "Alt";
    case 0x39: return "Space";
    case 0x3a: return "Caps Lock";
    case 0x45: return extended ? "Num Lock" : "Pause";
    case 0x46: return extended ? "Break" : "Scroll Lock";
    case 0x5b: return "Left Windows";
    case 0x5c: return "Right Windows";
    case 0x5d: return "Application";
    }
    one[0] = scan < sizeof scan_vk ? (char)vk_char(scan_vk[scan]) : 0;
    one[1] = 0;
    return one[0] ? one : NULL;
}
static int key_text(int l, void *out, int cap, int wide) {
    char one[2];
    const char *name = key_name((l >> 16) & 255, (l >> 24) & 1, one);
    if (!out || cap <= 0) return fail(87);
    int n = 0;
    for (; name && name[n] && n < cap - 1; ++n) {
        if (wide) ((u16 *)out)[n] = (u8)name[n];
        else ((char *)out)[n] = name[n];
    }
    if (wide) ((u16 *)out)[n] = 0;
    else ((char *)out)[n] = 0;
    return n;
}
int WIN(GetKeyNameTextW, 12) GetKeyNameTextW(int l, u16 *out, int cap) { return key_text(l, out, cap, 1); }
int WIN(GetKeyNameTextA, 12) GetKeyNameTextA(int l, char *out, int cap) { return key_text(l, out, cap, 0); }

// Keys follow the native keyboard, not each queued message. Mouse buttons do.
short __stdcall GetAsyncKeyState(int);
short WIN(GetKeyState, 4) GetKeyState(int vk) {
    int down = vk > 0 && vk != 3 && vk < 7 ? queue_button(vk) : -1;
    if (down < 0) down = GetAsyncKeyState(vk) < 0;
    return down ? -128 : 0; // Windows sets all upper bits, Qt looks at 0x80.
}
