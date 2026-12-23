// SPDX-License-Identifier: MIT
// Conversions between the ANSI page and the OEM page (437) through UTF-16.
// CP_OEMCP follows the process page in PE32, so name the page itself.
// The result never needs more bytes than the source: a character that is
// one OEM byte but several bytes in a UTF-8 process page becomes '?'.
u32 __stdcall GetACP(void);
static int to_oem(const char *in, char *out, u32 n) {
    if (!in || !out) return 0;
    int utf8 = GetACP() == 65001;
    u32 at = 0;
    for (u32 i = 0, len; i < n; i += len) {
        u8 c = (u8)in[i];
        len = !utf8 || c < 0xc0 ? 1 : c < 0xe0 ? 2 : c < 0xf0 ? 3 : 4;
        u16 wide[2];
        char byte = in[i];
        if (len > n - i) len = 1;
        if (c >= 0x80 && MultiByteToWideChar(0, 0, in + i, (int)len, wide, 2) == 1)
            WideCharToMultiByte(437, 0, wide, 1, &byte, 1, NULL, NULL);
        else if (len > 1) byte = '?';
        out[at++] = byte;
    }
    while (at < n) out[at++] = 0;
    return 1;
}
static int from_oem(const char *in, char *out, u32 n) {
    if (!in || !out) return 0;
    for (u32 i = 0; i < n; ++i) {
        u16 wide;
        char c = in[i];
        if ((u8)c >= 0x80 && (MultiByteToWideChar(437, 0, &c, 1, &wide, 1) != 1 ||
                              WideCharToMultiByte(0, 0, &wide, 1, &c, 1, NULL, NULL) != 1)) c = '?';
        out[i] = c;
    }
    return 1;
}
int WIN(CharToOemBuffA, 12) CharToOemBuffA(const char *in, char *out, u32 n) { return to_oem(in, out, n); }
int WIN(OemToCharBuffA, 12) OemToCharBuffA(const char *in, char *out, u32 n) { return from_oem(in, out, n); }
static u32 oem_length(const char *s) {
    u32 n = 0;
    while (s && s[n++]) {}
    return n;
}
int WIN(CharToOemA, 8) CharToOemA(const char *in, char *out) { return to_oem(in, out, oem_length(in)); }
int WIN(OemToCharA, 8) OemToCharA(const char *in, char *out) { return from_oem(in, out, oem_length(in)); }
