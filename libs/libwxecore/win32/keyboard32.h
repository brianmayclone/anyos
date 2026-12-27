// SPDX-License-Identifier: MIT
// Keyboard and window queries only the PE32 surface lacks beside messages.c.
int __stdcall ToUnicodeEx(u32, u32, const u8 *, u16 *, int, u32, uintptr_t);
u32 WIN(MapVirtualKeyExW, 12) MapVirtualKeyExW(u32 code, u32 type, u32 layout) { return (void)layout, MapVirtualKeyW(code, type); }
u32 WIN(MapVirtualKeyExA, 12) MapVirtualKeyExA(u32 code, u32 type, u32 layout) { return (void)layout, MapVirtualKeyW(code, type); }
int WIN(ToAsciiEx, 24) ToAsciiEx(u32 key, u32 scan, const u8 *state, u16 *out, u32 flags, u32 layout) {
    u16 wide[4];
    char bytes[8] = {0};
    if (!out) return 0;
    int n = ToUnicodeEx(key, scan, state, wide, 4, flags, layout), count = n < 0 ? 1 : n > 2 ? 2 : n;
    // Two bytes are all the record holds, in every process code page.
    if (count && !WideCharToMultiByte(0, 0, wide, count, bytes, sizeof bytes, NULL, NULL)) return 0;
    if (bytes[0] && bytes[2]) return 0;
    *out = (u16)((u8)bytes[0] | (u8)bytes[1] << 8);
    return n < 0 ? n : count;
}
int WIN(ToAscii, 20) ToAscii(u32 key, u32 scan, const u8 *state, u16 *out, u32 flags) {
    return ToAsciiEx(key, scan, state, out, flags, 0);
}
int WIN(GetKeyboardType, 4) GetKeyboardType(int what) { return what == 0 ? 4 : what == 2 ? 12 : 0; }
// Popups of another window are not tracked here. The window itself is the
// documented result when it has no active popup.
u32 WIN(GetLastActivePopup, 4) GetLastActivePopup(u32 h) { return wxe_own_window(h) ? h : (u32)fail(1400); }
