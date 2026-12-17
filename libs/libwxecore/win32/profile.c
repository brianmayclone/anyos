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

// MulDiv rounds halves away from zero. Divide the unsigned magnitude so
// INT_MIN inputs are valid and check the high word before DIV can fault.
static u32 magnitude(int x) { return x < 0 ? 0u - (u32)x : (u32)x; }
int WIN(MulDiv, 12) MulDiv(int a, int b, int divisor) {
    u32 d = magnitude(divisor);
    uint64_t n = (uint64_t)magnitude(a) * magnitude(b) + d / 2;
    if ((u32)(n >> 32) >= d)
        return -1;
    u32 q, r;
    __asm__ volatile("divl %4" : "=a"(q), "=d"(r) : "a"((u32)n), "d"((u32)(n >> 32)), "rm"(d) : "cc");
    int neg = (a < 0) ^ (b < 0) ^ (divisor < 0);
    if (q > 0x7fffffffu + (unsigned)neg)
        return -1;
    return (int)(neg ? 0u - q : q);
}

u32 __stdcall GetDpiForSystem(void);
int __stdcall GetSystemMetrics(int);
static void ui_font(u32 *out) {
    static const u16 family[] = L"Segoe UI";
    for (unsigned i = 0; i < 23; i++)
        out[i] = 0;
    out[0] = -MulDiv(9, GetDpiForSystem(), 72);
    out[4] = 400;
    ((u8 *)out)[23] = 1;
    for (unsigned i = 0; i < sizeof family / 2; i++)
        ((u16 *)(out + 7))[i] = family[i];
}
int WIN(SystemParametersInfoW, 16) SystemParametersInfoW(u32 action, u32 size, u32 *out, u32 flags) {
    (void)flags;
    if (!out) {
        SetLastError(87);
        return 0;
    }
    switch (action) {
    case 0x1f: // SPI_GETICONTITLELOGFONT
        if (size < 92)
            break;
        ui_font(out);
        return 1;
    case 0x29: // SPI_GETNONCLIENTMETRICS
        if ((size != 500 && size != 504) || *out != size)
            break;
        out[1] = GetSystemMetrics(5);
        out[2] = GetSystemMetrics(2);
        out[3] = GetSystemMetrics(3);
        out[4] = GetSystemMetrics(30);
        out[5] = GetSystemMetrics(4);
        ui_font(out + 6);
        out[29] = GetSystemMetrics(49);
        out[30] = GetSystemMetrics(50);
        ui_font(out + 31);
        out[54] = out[55] = GetSystemMetrics(15);
        ui_font(out + 56);
        ui_font(out + 79);
        ui_font(out + 102);
        if (size == 504)
            out[125] = 0;
        return 1;
    case 0x30: // SPI_GETWORKAREA, primary WXE display
        out[0] = out[1] = 0;
        out[2] = GetSystemMetrics(0);
        out[3] = GetSystemMetrics(1);
        return out[2] && out[3];
    default:
        SetLastError(50);
        return 0;
    }
    SetLastError(87);
    return 0;
}

// LOGFONTA has a 32-byte family field in place of LOGFONTW's 32 WCHARs.
static void narrow_font(u32 *out, const u32 *font) {
    for (unsigned i = 0; i < 7; i++)
        out[i] = font[i];
    for (unsigned i = 0; i < 32; i++)
        ((u8 *)(out + 7))[i] = (u8)((const u16 *)(font + 7))[i];
}
int WIN(SystemParametersInfoA, 16) SystemParametersInfoA(u32 action, u32 size, u32 *out, u32 flags) {
    if (action != 0x1f && action != 0x29)
        return SystemParametersInfoW(action, size, out, flags);
    u32 buf[126];
    if (!out) {
        SetLastError(87);
        return 0;
    }
    if (action == 0x1f && size >= 60) {
        ui_font(buf);
        narrow_font(out, buf);
        return 1;
    }
    if (action != 0x29 || (size != 340 && size != 344) || *out != size) {
        SetLastError(87);
        return 0;
    }
    buf[0] = size + 160;
    if (!SystemParametersInfoW(action, buf[0], buf, flags))
        return 0;
    for (unsigned i = 1; i < 6; i++)
        out[i] = buf[i];
    narrow_font(out + 6, buf + 6);
    out[21] = buf[29];
    out[22] = buf[30];
    narrow_font(out + 23, buf + 31);
    out[38] = buf[54];
    out[39] = buf[55];
    for (unsigned i = 0; i < 3; i++)
        narrow_font(out + 40 + 15 * i, buf + 56 + 23 * i);
    if (size == 344)
        out[85] = buf[125];
    return 1;
}

// WXE's system locale is en-US. Input layouts are selected independently
// by the anyOS keyboard service.
u16 WIN(GetSystemDefaultLangID, 0) GetSystemDefaultLangID(void) { return 0x409; }
u16 WIN(GetUserDefaultLangID, 0) GetUserDefaultLangID(void) { return 0x409; }
u16 WIN(GetSystemDefaultUILanguage, 0) GetSystemDefaultUILanguage(void) { return 0x409; }
u16 WIN(GetUserDefaultUILanguage, 0) GetUserDefaultUILanguage(void) { return 0x409; }
u32 WIN(GetUserDefaultLCID, 0) GetUserDefaultLCID(void) { return 0x409; }
u32 WIN(GetSystemDefaultLCID, 0) GetSystemDefaultLCID(void) { return 0x409; }

static const struct {
    u16 id;
    const u16 *name;
} locales[] = {{0x7f, L""},       {0x409, L"en-US"}, {0x809, L"en-GB"}, {0xc09, L"en-AU"}, {0x1009, L"en-CA"},
               {0x407, L"de-DE"}, {0x807, L"de-CH"}, {0xc07, L"de-AT"}, {0x40c, L"fr-FR"}, {0xc0c, L"fr-CA"},
               {0x410, L"it-IT"}, {0xc0a, L"es-ES"}, {0x80a, L"es-MX"}, {0x413, L"nl-NL"}, {0x415, L"pl-PL"},
               {0x416, L"pt-BR"}, {0x816, L"pt-PT"}, {0x419, L"ru-RU"}, {0x411, L"ja-JP"}, {0x412, L"ko-KR"},
               {0x804, L"zh-CN"}, {0x404, L"zh-TW"}, {0x41d, L"sv-SE"}, {0x406, L"da-DK"}, {0x41f, L"tr-TR"}};
static int locale_copy(const u16 *name, int n, u16 *out, int cap) {
    if (cap < 0 || (cap && !out)) {
        SetLastError(87);
        return 0;
    }
    if (!cap)
        return n + 1;
    if (cap <= n) {
        SetLastError(122);
        return 0;
    }
    for (int i = 0; i < n; i++)
        out[i] = name[i];
    out[n] = 0;
    return n + 1;
}
int WIN(LCIDToLocaleName, 16) LCIDToLocaleName(u32 id, u16 *out, int cap, u32 flags) {
    if (flags & ~0x08000000u) {
        SetLastError(1004);
        return 0;
    }
    if (id == 0x400 || id == 0x800 || id == 0)
        id = 0x409;
    for (unsigned i = 0; i < sizeof locales / sizeof locales[0]; i++) {
        if (id == locales[i].id)
            return locale_copy(locales[i].name, id == 0x7f ? 0 : 5, out, cap);
        if (id < 0x400 && id == (locales[i].id & 0x3ff))
            return locale_copy(locales[i].name, flags ? 2 : 5, out, cap);
    }
    SetLastError(87);
    return 0;
}
u32 WIN(LocaleNameToLCID, 8) LocaleNameToLCID(const u16 *name, u32 flags) {
    if (flags & ~0x08000000u) {
        SetLastError(1004);
        return 0;
    }
    if (!name)
        return 0x409;
    for (unsigned i = 0; i < sizeof locales / sizeof locales[0]; i++) {
        const u16 *a = locales[i].name;
        int n = 0;
        while (
            name[n] && a[n] &&
            (a[n] == name[n] || ((a[n] | 32) >= 'a' && (a[n] | 32) <= 'z' && (a[n] | 32) == (name[n] | 32))))
            n++;
        if (!name[n] && (!a[n] || (n == 2 && a[n] == '-')))
            return n == 2 && flags ? locales[i].id & 0x3ff : locales[i].id;
    }
    SetLastError(87);
    return 0;
}
int WIN(GetSystemDefaultLocaleName, 8) GetSystemDefaultLocaleName(u16 *out, int n) {
    return LCIDToLocaleName(0x800, out, n, 0);
}
int WIN(GetUserDefaultLocaleName, 8) GetUserDefaultLocaleName(u16 *out, int n) {
    return LCIDToLocaleName(0x400, out, n, 0);
}
u32 WIN(GetThreadLocale, 0) GetThreadLocale(void) { return 0x409; }
static int preferred(u32 flags, u32 *count, u16 *out, u32 *size) {
    if (!count || !size || (!out && *size)) {
        SetLastError(87);
        return 0;
    }
    if (flags && flags != 4 && flags != 8) {
        SetLastError(1004);
        return 0;
    }
    const u16 *s = flags == 4 ? L"0409\0" : L"en-US\0";
    u32 need = flags == 4 ? 6 : 7, cap = *size;
    *count = 1;
    *size = need;
    if (!out)
        return 1;
    if (cap < need) {
        SetLastError(122);
        return 0;
    }
    for (u32 i = 0; i < need; i++)
        out[i] = s[i];
    return 1;
}
int WIN(GetSystemPreferredUILanguages, 16)
    GetSystemPreferredUILanguages(u32 flags, u32 *count, u16 *out, u32 *size) {
    return preferred(flags, count, out, size);
}
int WIN(GetUserPreferredUILanguages, 16)
    GetUserPreferredUILanguages(u32 flags, u32 *count, u16 *out, u32 *size) {
    return preferred(flags, count, out, size);
}

#include "../keyboard.h"

int WIN(IsValidLocaleName, 4) IsValidLocaleName(const u16 *name) { return LocaleNameToLCID(name, 0) != 0; }

// A locale name is independent of the keyboard layout and the process ACP.
// Only advertise regional formatting data for profiles we actually supply.
static int locale_info(u32 id, u32 type, u16 *out, int cap) {
    u16 name[6], number[12];
    if (cap < 0 || (cap && !out)) {
        SetLastError(87);
        return 0;
    }
    const u32 field = type & 0xffff;
    const int numeric = !!(type & 0x20000000);
    if (type & 0x1fff0000)
        goto invalid;
    if (id == 0 || id == 0x400 || id == 0x800)
        id = 0x409;
    int n = LCIDToLocaleName(id, name, 6, 0x08000000);
    if (!n)
        return 0;
    const u16 *text = NULL;
    int value = -1;
    switch (field) {
    case 1:
    case 9:
        value = id;
        break;
    case 0x5c:
        text = name;
        break;
    case 0x59:
    case 0x6d:
        if (n == 1)
            text = field == 0x59 ? L"iv" : L"";
        else {
            name[field == 0x6d && n == 3 ? 0 : 2] = 0;
            text = name;
        }
        break;
    case 0x5a:
        text = n == 1 ? L"IV" : n == 3 ? L"" : name + 3;
        break;
    case 0x71:
        value = n == 3;
        break;
    default:
        if (id != 0x409 && id != 9 && id != 0x7f)
            goto invalid;
        switch (field) {
        case 0xb:
            value = 437;
            break;
        case 0x1004:
            value = 1252;
            break;
        case 0x1011:
            value = 10000;
            break;
        case 0xc:
        case 0xf:
        case 0x17:
            text = L",";
            break;
        case 0xe:
        case 0x16:
            text = L".";
            break;
        case 0x10:
        case 0x18:
            text = L"3;0";
            break;
        case 0x11:
        case 0x19:
        case 0x1a:
            value = 2;
            break;
        case 0x12:
        case 0x1010:
            value = 1;
            break;
        case 0x13:
            text = L"0123456789";
            break;
        case 0x1d:
            text = L"/";
            break;
        case 0x1e:
            text = L":";
            break;
        case 0x28:
            text = L"AM";
            break;
        case 0x29:
            text = L"PM";
            break;
        case 0x50:
            text = L"";
            break;
        case 0x51:
            text = L"-";
            break;
        default:
            if (id == 0x7f)
                goto invalid;
            switch (field) {
            case 2:
            case 0x72:
            case 0x73:
                text = n == 3 ? L"English" : L"English (United States)";
                break;
            case 3:
                text = L"ENU";
                break;
            case 4:
            case 0x6f:
            case 0x1001:
                text = L"English";
                break;
            case 5:
            case 10:
            case 13:
            case 0x1c:
            case 0x54:
            case 0x56:
                value = 1;
                break;
            case 6:
            case 8:
            case 0x1002:
                text = L"United States";
                break;
            case 7:
            case 0x68:
                text = L"USA";
                break;
            case 0x67:
                text = L"eng";
                break;
            case 0x14:
                text = L"$";
                break;
            case 0x15:
                text = L"USD";
                break;
            case 0x1b:
            case 0x21:
            case 0x23:
            case 0x55:
            case 0x57:
            case 0x100d:
                value = 0;
                break;
            case 0x1f:
                text = L"M/d/yyyy";
                break;
            case 0x20:
                text = L"dddd, MMMM d, yyyy";
                break;
            case 0x1003:
                text = L"h:mm:ss tt";
                break;
            case 0x100c:
                value = 6;
                break;
            default:
                goto invalid;
            }
        }
    }
    if (numeric) {
        if (value < 0)
            goto invalid;
        if (!cap)
            return 2;
        if (cap < 2) {
            SetLastError(122);
            return 0;
        }
        out[0] = value;
        out[1] = (u32)value >> 16;
        return 2;
    }
    if (value >= 0) {
        u16 *p = number + 11;
        *p = 0;
        int base = (field == 1 || field == 9) ? 16 : 10;
        do {
            *--p = L"0123456789abcdef"[value % base];
            value /= base;
        } while (value || (base == 16 && p > number + 7));
        text = p;
    }
    int len = 0;
    while (text[len])
        len++;
    return locale_copy(text, len, out, cap);
invalid:
    SetLastError(1004);
    return 0;
}
int WIN(GetLocaleInfoEx, 16) GetLocaleInfoEx(const u16 *name, u32 type, u16 *out, int cap) {
    u32 id = LocaleNameToLCID(name, 0x08000000);
    return id ? locale_info(id, type, out, cap) : 0;
}
int WIN(GetLocaleInfoW, 16) GetLocaleInfoW(u32 id, u32 type, u16 *out, int cap) {
    return locale_info(id, type, out, cap);
}

// The anyOS clock currently provides millisecond wall time. This entry
// point uses its best available resolution without inventing sub-ticks.
void __stdcall GetSystemTimeAsFileTime(int64_t *);
void WIN(GetSystemTimePreciseAsFileTime, 4) GetSystemTimePreciseAsFileTime(int64_t *time) {
    GetSystemTimeAsFileTime(time);
}
int WIN(GetSystemPowerStatus, 4) GetSystemPowerStatus(u32 *out) {
    if (!out) {
        SetLastError(87);
        return 0;
    }
    // No battery telemetry or battery-saver policy is available yet.
    out[0] = 0x00ffffff; // AC, battery flags and percentage unknown
    out[1] = out[2] = UINT32_MAX;
    return 1;
}

// CSIDL paths match the WXE drive and process profile. WXE has no
// redirection policy so current and default destinations coincide.
u32 __stdcall GetFileAttributesW(const u16 *);
int __stdcall CreateDirectoryW(const u16 *, const u32 *);
static const u16 *folder_path(u32 kind) {
    switch (kind) {
    case 0:
    case 16:
        return L"C:\\Users\\Default\\Desktop";
    case 2:
        return L"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs";
    case 5:
        return L"C:\\Users\\Default\\Documents";
    case 11:
        return L"C:\\Users\\Default\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu";
    case 22:
        return L"C:\\ProgramData\\Microsoft\\Windows\\Start Menu";
    case 23:
        return L"C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs";
    case 25:
        return L"C:\\Users\\Public\\Desktop";
    case 26:
        return L"C:\\Users\\Default\\AppData\\Roaming";
    case 28:
        return L"C:\\Users\\Default\\AppData\\Local";
    case 35:
        return L"C:\\ProgramData";
    case 36:
        return L"C:\\Windows";
    case 37:
    case 41:
        return L"C:\\Windows\\SysWOW64";
    case 38:
    case 42:
        return L"C:\\Program Files (x86)";
    case 40:
        return L"C:\\Users\\Default";
    case 43:
    case 44:
        return L"C:\\Program Files (x86)\\Common Files";
    case 46:
        return L"C:\\Users\\Public\\Documents";
    default:
        return NULL;
    }
}
static int folder_exists(u16 *path, int create) {
    for (unsigned i = 3;; i++) {
        u16 ch = path[i];
        if (ch && (ch != '\\' || !create))
            continue;
        path[i] = 0;
        u32 attr = GetFileAttributesW(path);
        if (attr == UINT32_MAX && create) {
            CreateDirectoryW(path, NULL);
            attr = GetFileAttributesW(path);
        }
        path[i] = ch;
        if (attr == UINT32_MAX || !(attr & 16))
            return 0;
        if (!ch)
            return 1;
    }
}
u32 WIN(SHGetFolderPathW, 20) SHGetFolderPathW(u32 hwnd, u32 folder, u32 token, u32 mode, u16 *out) {
    (void)hwnd;
    if (!out)
        return 0x80070057;
    out[0] = 0;
    if ((token && token != UINT32_MAX) || mode > 1 || (folder & ~0xd0ffu))
        return 0x80070057;
    const u16 *p = folder_path(folder & 255);
    if (!p)
        return 0x80070057;
    for (unsigned i = 0;; i++)
        if (!(out[i] = p[i]))
            break;
    if (!(folder & 0x4000) && !folder_exists(out, folder & 0x8000)) {
        out[0] = 0;
        return 0x80070003;
    }
    return 0;
}
u32 WIN(SHGetFolderPathA, 20) SHGetFolderPathA(u32 hwnd, u32 folder, u32 token, u32 mode, char *out) {
    if (!out)
        return 0x80070057;
    u16 path[260];
    u32 result = SHGetFolderPathW(hwnd, folder, token, mode, path);
    for (unsigned i = 0;; i++)
        if (!(out[i] = (char)path[i]))
            break;
    return result;
}
int WIN(SHGetSpecialFolderPathA, 16) SHGetSpecialFolderPathA(u32 hwnd, char *out, u32 id, int create) {
    return SHGetFolderPathA(hwnd, id | (create ? 0x8000 : 0), 0, 0, out) == 0;
}
int WIN(SHGetSpecialFolderPathW, 16) SHGetSpecialFolderPathW(u32 hwnd, u16 *out, u32 id, int create) {
    return SHGetFolderPathW(hwnd, id | (create ? 0x8000 : 0), 0, 0, out) == 0;
}
