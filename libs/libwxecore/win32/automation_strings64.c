// SPDX-License-Identifier: MIT
// OLEAUT32 on PE32+: single conversions between text and numbers.
// VariantChangeTypeEx in automation64.c does the general work.
#include "automation.h"
#define OLE __declspec(dllexport)
enum {
    VT_R8 = 5, VT_CY = 6, VT_I8 = 20,
    BAD_ARG = 0x80070057u, MISMATCH = 0x80020005u, OVERFLOWED = 0x8002000au,
    VAR_LOCALE_US = 8, DECIMAL_POINT = 0x0e, GROUP_MARK = 0x0f
};
u32 WxeVariantChangeTypeEx(Variant *, const Variant *, u32, u16, u16);
u32 VarR8FromStr(const u16 *, u32, u32, double *);
u32 VarR4FromR8(double, float *);
u32 LHashValOfNameSys(int, u32, const u16 *);
int GetLocaleInfoW(u32, u32, u16 *, int);
int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);

// The version of the library that came with Windows XP or later: programs
// compare the upper half with the oldest one they work with.
OLE u32 OaBuildVersion(void) { return 40u << 16 | 0xffff; }

OLE u32 LHashValOfNameSysA(int system, u32 locale, const char *name) {
    u16 wide[1024];
    return name && MultiByteToWideChar(0, 0, name, -1, wide, 1024) ? LHashValOfNameSys(system, locale, wide) : 0;
}

static u16 mark(u32 lcid, u32 flags, u32 field) {
    u16 text[8];
    if (!(flags & VAR_LOCALE_US) && GetLocaleInfoW(lcid ? lcid : 0x400, field, text, 8) > 1) return text[0];
    return field == DECIMAL_POINT ? '.' : ',';
}
static int blank(u16 c) { return c == ' ' || (c >= 9 && c <= 13) || c == 0xa0; }
// Reads text that is a plain number into a value scaled by 10^places without
// going through a double. Returns 0 if the text is anything else.
static int exact_number(const u16 *s, u32 lcid, u32 flags, int places, int64_t *out) {
    const u16 point = mark(lcid, flags, DECIMAL_POINT), group = mark(lcid, flags, GROUP_MARK);
    uint64_t value = 0;
    int digits = 0, fraction = -1, negative = 0;
    while (blank(*s)) ++s;
    if (*s == '-' || *s == '+') negative = *s++ == '-';
    for (; *s; ++s) {
        if (*s == point && fraction < 0) { fraction = 0; continue; }
        if (*s == group && digits && fraction < 0 && s[1] >= '0' && s[1] <= '9') continue;
        if (*s < '0' || *s > '9') break;
        if (fraction >= 0 && fraction++ == places) return 0;
        if (__builtin_mul_overflow(value, 10, &value) || __builtin_add_overflow(value, *s - '0', &value)) return 0;
        ++digits;
    }
    while (blank(*s)) ++s;
    if (*s || !digits) return 0;
    for (int i = fraction < 0 ? 0 : fraction; i < places; ++i)
        if (__builtin_mul_overflow(value, 10, &value)) return 0;
    if (value > (uint64_t)INT64_MAX + negative) return 0;
    *out = (int64_t)(negative ? 0 - value : value);
    return 1;
}
static u32 from_real(double real, u32 lcid, u16 type, uint64_t *bits) {
    Variant in = {.type = VT_R8}, out = {0};
    __builtin_memcpy(&in.bits, &real, 8);
    u32 hr = WxeVariantChangeTypeEx(&out, &in, lcid, 0, type);
    if (!hr) *bits = out.bits;
    return hr;
}
static u32 from_text(const u16 *s, u32 lcid, u32 flags, u16 type, uint64_t *bits) {
    int64_t whole;
    double real;
    if (!s) return MISMATCH;
    if (exact_number(s, lcid, flags, type == VT_CY ? 4 : 0, &whole)) {
        if ((type == VT_I2 && whole != (int16_t)whole) || (type == VT_I4 && whole != (int32_t)whole)) return OVERFLOWED;
        *bits = (uint64_t)whole;
        return 0;
    }
    u32 hr = VarR8FromStr(s, lcid, flags, &real);
    return hr ? hr : from_real(real, lcid, type, bits);
}
OLE u32 VarI2FromStr(const u16 *s, u32 lcid, u32 flags, int16_t *out) {
    uint64_t bits;
    if (!out) return BAD_ARG;
    u32 hr = from_text(s, lcid, flags, VT_I2, &bits);
    if (!hr) *out = (int16_t)bits;
    return hr;
}
OLE u32 VarI4FromStr(const u16 *s, u32 lcid, u32 flags, int32_t *out) {
    uint64_t bits;
    if (!out) return BAD_ARG;
    u32 hr = from_text(s, lcid, flags, VT_I4, &bits);
    if (!hr) *out = (int32_t)bits;
    return hr;
}
OLE u32 VarI8FromStr(const u16 *s, u32 lcid, u32 flags, int64_t *out) {
    uint64_t bits;
    if (!out) return BAD_ARG;
    u32 hr = from_text(s, lcid, flags, VT_I8, &bits);
    if (!hr) *out = (int64_t)bits;
    return hr;
}
OLE u32 VarCyFromStr(const u16 *s, u32 lcid, u32 flags, int64_t *out) {
    uint64_t bits;
    if (!out) return BAD_ARG;
    u32 hr = from_text(s, lcid, flags, VT_CY, &bits);
    if (!hr) *out = (int64_t)bits;
    return hr;
}
OLE u32 VarR4FromStr(const u16 *s, u32 lcid, u32 flags, float *out) {
    double real;
    if (!out) return BAD_ARG;
    u32 hr = VarR8FromStr(s, lcid, flags, &real);
    return hr ? hr : VarR4FromR8(real, out);
}
OLE u32 VarI4FromR8(double v, int32_t *out) {
    uint64_t bits;
    if (!out) return BAD_ARG;
    u32 hr = from_real(v, 0, VT_I4, &bits);
    if (!hr) *out = (int32_t)bits;
    return hr;
}

static u32 to_text(u16 type, int64_t bits, u32 lcid, u16 **out) {
    if (!out) return BAD_ARG;
    const Variant in = {.type = type, .bits = (uint64_t)bits};
    Variant text = {0};
    u32 hr = WxeVariantChangeTypeEx(&text, &in, lcid, 0, VT_BSTR);
    if (!hr) *out = text.string;
    return hr;
}
OLE u32 VarBstrFromI2(int16_t v, u32 lcid, u32 flags, u16 **out) { (void)flags; return to_text(VT_I2, v, lcid, out); }
OLE u32 VarBstrFromI8(int64_t v, u32 lcid, u32 flags, u16 **out) { (void)flags; return to_text(VT_I8, v, lcid, out); }
OLE u32 VarBstrFromCy(int64_t v, u32 lcid, u32 flags, u16 **out) {
    return to_text(VT_CY, v, flags & VAR_LOCALE_US ? 0x409 : lcid, out);
}
