// SPDX-License-Identifier: MIT
// Version, encoding and C locale for the x86 view of WXE's Win10 profile.
#include "runtime.h"
static int version(u32 *out, int wide) {
    u32 min = wide ? 276 : 148;
    if (!out || (*out != min && *out != min + 8)) {
        SetLastError(87);
        return 0;
    }
    u32 peb = DWORD(teb() + 0x30);
    out[1] = DWORD(peb + 0xa4);
    out[2] = DWORD(peb + 0xa8);
    out[3] = DWORD(peb + 0xac) & 0xffff;
    out[4] = DWORD(peb + 0xb0);
    for (unsigned i = 5; i < *out / 4; i++)
        out[i] = 0;
    if (*out > min)
        out[min / 4 + 1] = 1u << 16; // VER_NT_WORKSTATION
    return 1;
}
int WIN(GetVersionExW, 4) GetVersionExW(u32 *out) { return version(out, 1); }
int WIN(GetVersionExA, 4) GetVersionExA(u32 *out) { return version(out, 0); }
u32 WIN(RtlGetVersion, 4) RtlGetVersion(u32 *out) { return version(out, 1) ? 0 : 0xc000000d; }
uint64_t WIN(VerSetConditionMask, 16) VerSetConditionMask(uint64_t old, u32 type, u8 op) {
    for (unsigned i = 0; i < 8; i++)
        if (type == (1u << i))
            return old | ((op & 7u) << (3 * i));
    return old;
}
static int compare(u32 a, u32 b, unsigned op) {
    switch (op) {
    case 1:
        return a == b;
    case 2:
        return a > b;
    case 3:
        return a >= b;
    case 4:
        return a < b;
    case 5:
        return a <= b;
    default:
        return 0;
    }
}
static u32 component(const u32 *v, u32 part) {
    switch (part) {
    case 0:
        return v[2];
    case 1:
        return v[1];
    case 2:
        return v[3];
    case 3:
        return v[4];
    case 4:
        return v[69] >> 16;
    case 5:
        return v[69] & 0xffff;
    case 6:
        return v[70] & 0xffff;
    default:
        return (v[70] >> 16) & 255;
    }
}
int WIN(VerifyVersionInfoW, 16) VerifyVersionInfoW(const u32 *other, u32 fields, uint64_t mask) {
    u32 current[71];
    current[0] = sizeof(current);
    if (!other || *other != sizeof(current) || !fields || fields > 255 || !version(current, 1)) {
        SetLastError(87);
        return 0;
    }
    static const u8 order[] = {1, 0, 5, 4, 2, 3, 6, 7};
    unsigned op = 0;
    int done = 0;
    for (unsigned i = 0; i < 8; i++) {
        unsigned part = order[i];
        if (!(fields & (1u << part)))
            continue;
        u32 a = component(current, part), b = component(other, part);
        unsigned test = ((u32)mask >> (3 * part)) & 7;
        if (part == 6) {
            if ((test == 6 && (a & b) == b) || (test == 7 && (!b || (a & b))))
                continue;
            goto mismatch;
        }
        if (!test || test > 5) {
            SetLastError(87);
            return 0;
        }
        if (i < 4) {
            if (done)
                continue;
            if (!op || op == 1)
                op = test;
            if (a == b)
                continue;
            done = 1;
            test = op;
        }
        if (!compare(a, b, test))
            goto mismatch;
    }
    if (done || (op != 2 && op != 4))
        return 1;
mismatch:
    SetLastError(1150);
    return 0;
}

u32 WIN(GetACP, 0) GetACP(void) { return 65001; }
u32 WIN(GetOEMCP, 0) GetOEMCP(void) { return GetACP(); }
int WIN(IsValidCodePage, 4) IsValidCodePage(u32 cp) { return cp == 65001 || cp == 1252; }
static u32 code_page(u32 cp) { return (cp == 0 || cp == 1 || cp == 3) ? GetACP() : cp; }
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

// The MSVCRT C locale represents unspecified monetary attributes with
// CHAR_MAX. /J clients request the unsigned-char variant during startup.
typedef struct {
    char *decimal, *thousands, *grouping, *currency_int, *currency, *money_decimal, *money_thousands,
        *money_grouping, *positive, *negative;
    u8 monetary[8];
    u16 *wide[8];
} Locale;
static u16 dot[] = {'.', 0}, empty[] = {0};
static Locale locale = {".",
                        "",
                        "",
                        "",
                        "",
                        "",
                        "",
                        "",
                        "",
                        "",
                        {127, 127, 127, 127, 127, 127, 127, 127},
                        {dot, empty, empty, empty, empty, empty, empty, empty}};
CRT int __initialize_lconv_for_unsigned_char(void) {
    for (unsigned i = 0; i < 8; i++)
        locale.monetary[i] = 255;
    return 0;
}
CRT Locale *localeconv(void) { return &locale; }
CRT u32 ___lc_codepage_func(void) { return 0; }

// Both Windows ABIs share the kernel's UTF-8/1252 conversion functions.
int WIN(MultiByteToWideChar, 24)
    MultiByteToWideChar(u32 cp, u32 flags, const char *src, int len, u16 *dst, int cap) {
    cp = code_page(cp);
    if (!IsValidCodePage(cp) || !src || !len || len < -1 || cap < 0 || (cap && !dst)) {
        SetLastError(87);
        return 0;
    }
    int n = wxe_call8(0x264, cp, flags, U(src), len, U(dst), cap, 0, 0);
    if (!n)
        SetLastError(cap ? 122 : 1113);
    return n;
}
int WIN(WideCharToMultiByte, 32) WideCharToMultiByte(u32 cp, u32 flags, const u16 *src, int len, char *dst,
                                                     int cap, const char *def, int *used) {
    cp = code_page(cp);
    if (!IsValidCodePage(cp) || !src || !len || len < -1 || cap < 0 || (cap && !dst) ||
        (cp == 65001 && (def || used))) {
        SetLastError(87);
        return 0;
    }
    int n = wxe_call8(0x265, cp, flags, U(src), len, U(dst), cap, U(def), U(used));
    if (!n)
        SetLastError(cap ? 122 : 1113);
    return n;
}
CRT char *setlocale(int category, const char *name) {
    if (category < 0 || category > 5)
        return NULL;
    if (name && *name && (name[0] != 'C' || name[1]))
        return NULL;
    return "C";
}
CRT u16 **___lc_locale_name_func(void) {
    static u16 *names[6]; // The C locale has no Windows locale name.
    return names;
}

// C locale classification masks. Keep a zero entry for EOF at table[-1].
CRT const u16 *__pctype_func(void) {
    static u16 table[257];
    if (!table[1])
        for (unsigned c = 0; c < 128; c++) {
            unsigned mask = 0;
            if (c < ' ' || c == 127)
                mask |= 0x20;
            if (c == ' ' || (c >= 9 && c <= 13))
                mask |= 8;
            if (c == ' ' || c == 9)
                mask |= 0x40;
            if (c >= '0' && c <= '9')
                mask |= 4 | 0x80;
            else if (c >= 'A' && c <= 'Z')
                mask |= 0x101 | (c <= 'F' ? 0x80 : 0);
            else if (c >= 'a' && c <= 'z')
                mask |= 0x102 | (c <= 'f' ? 0x80 : 0);
            else if (c > ' ' && c < 127)
                mask |= 16;
            table[c + 1] = mask;
        }
    return table + 1;
}

CRT int ___mb_cur_max_func(void) { return 1; } // Single-byte C locale

int __stdcall CompareStringEx(const u16 *, u32, const u16 *, int, const u16 *, int, const void *,
                              const void *, intptr_t);
void *malloc(size_t);
void free(void *);

int WIN(CompareStringW, 24)
    CompareStringW(u32 locale, u32 flags, const u16 *a, int na, const u16 *b, int nb) {
    if (locale && locale != 0x400 && locale != 0x800 && locale != 0x7f && locale != 0x409) {
        SetLastError(87);
        return 0;
    }
    return CompareStringEx(NULL, flags, a, na, b, nb, NULL, NULL, 0);
}
int WIN(CompareStringA, 24)
    CompareStringA(u32 locale, u32 flags, const char *a, int na, const char *b, int nb) {
    if (!a || !b || na < -1 || nb < -1) {
        SetLastError(87);
        return 0;
    }
    int x = na ? MultiByteToWideChar(0, 0, a, na, NULL, 0) : 0;
    int y = nb ? MultiByteToWideChar(0, 0, b, nb, NULL, 0) : 0;
    if ((na && !x) || (nb && !y))
        return 0;
    size_t units = (size_t)x + y;
    if (units > SIZE_MAX / 2) {
        SetLastError(8);
        return 0;
    }
    u16 local[256], *buf = units > 256 ? malloc(units * 2) : local;
    if (!buf) {
        SetLastError(8);
        return 0;
    }
    int result = 0;
    if ((!na || MultiByteToWideChar(0, 0, a, na, buf, x)) &&
        (!nb || MultiByteToWideChar(0, 0, b, nb, buf + x, y)))
        result = CompareStringW(locale, flags, buf, x - (na < 0), buf + x, y - (nb < 0));
    if (buf != local)
        free(buf);
    return result;
}

// x86 returns double in ST(0). Limit the x87 control-word change to the
// rounding instruction so a caller's rounding mode survives the call.
int _fltused = 0;
static double integral(double x, u16 mode) {
    u16 saved;
    double out;
    __asm__ volatile("fnstcw %0" : "=m"(saved));
    u16 control = (saved & ~0xc00) | mode;
    __asm__ volatile("fldcw %1; fldl %2; frndint; fstpl %0; fldcw %3"
                     : "=m"(out)
                     : "m"(control), "m"(x), "m"(saved)
                     : "st");
    return out;
}
CRT double ceil(double x) { return integral(x, 0x800); }
CRT double floor(double x) { return integral(x, 0x400); }
CRT double round(double x) {
    double whole = integral(x, 0xc00);
    if (whole == x)
        return whole;
    double fraction = x - whole;
    if (fraction >= 0.5)
        return whole + 1;
    if (fraction <= -0.5)
        return whole - 1;
    return whole;
}
