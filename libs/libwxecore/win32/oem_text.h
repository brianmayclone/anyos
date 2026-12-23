// SPDX-License-Identifier: MIT
// Conversions between the ANSI and the OEM code page.
// The OEM code page is 437 or 850, the conversion passes through UTF-16.
static int recode(u32 from, u32 to, const char *in, char *out, u32 n) {
    if (!in || !out) return 0;
    for (u32 i = 0; i < n; ++i) {
        u16 wide;
        char c = in[i];
        if (MultiByteToWideChar(from, 0, &c, 1, &wide, 1) == 1) WideCharToMultiByte(to, 0, &wide, 1, &c, 1, NULL, NULL);
        out[i] = c;
    }
    return 1;
}
int WIN(CharToOemBuffA, 12) CharToOemBuffA(const char *in, char *out, u32 n) { return recode(0, 1, in, out, n); }
int WIN(OemToCharBuffA, 12) OemToCharBuffA(const char *in, char *out, u32 n) { return recode(1, 0, in, out, n); }
static u32 oem_length(const char *s) {
    u32 n = 0;
    while (s && s[n++]) {}
    return n;
}
int WIN(CharToOemA, 8) CharToOemA(const char *in, char *out) { return recode(0, 1, in, out, oem_length(in)); }
int WIN(OemToCharA, 8) OemToCharA(const char *in, char *out) { return recode(1, 0, in, out, oem_length(in)); }
