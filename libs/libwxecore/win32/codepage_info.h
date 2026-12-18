// SPDX-License-Identifier: MIT
// Both ABIs support the same explicit code pages. The i386 wrappers
// resolve implicit pages to UTF-8. Win64 converts implicit ANSI as CP1252.
int WIN(IsValidCodePage, 4) IsValidCodePage(u32 cp) { return cp == 65001 || cp == 1252; }
static u32 code_page(u32 cp) {
    if (cp != 0 && cp != 1 && cp != 3)
        return cp;
#ifdef _M_IX86
    return GetACP();
#else
    return 1252;
#endif
}
int WIN(GetCPInfo, 8) GetCPInfo(u32 cp, u32 *out) {
    cp = code_page(cp);
    if (!out || !IsValidCodePage(cp)) {
        SetLastError(87);
        return 0;
    }
    out[0] = cp == 65001 ? 4 : 1;
    out[1] = '?';
    out[2] = out[3] = out[4] = 0;
    return 1;
}
int WIN(GetCPInfoExW, 12) GetCPInfoExW(u32 cp, u32 flags, u32 *out) {
    if (flags) {
        SetLastError(87);
        return 0;
    }
    if (!GetCPInfo(cp, out))
        return 0;
    cp = code_page(cp);
    ((u16 *)out)[9] = '?';
    out[5] = cp;
    const char *name = cp == 65001 ? "65001 (UTF-8)" : "1252 (ANSI - Latin I)";
    u16 *dst = (u16 *)(out + 6);
    do {
        *dst++ = *name;
    } while (*name++);
    return 1;
}
