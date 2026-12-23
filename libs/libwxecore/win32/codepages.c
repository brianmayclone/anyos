// SPDX-License-Identifier: MIT
// Code pages for both Windows ABIs. UTF-8 and 1252 are converted by the
// kernel, the other single-byte pages by table in the calling process.
#ifdef _M_IX86
#include "runtime.h"
#else
#include <stddef.h>
#include <stdint.h>
typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
#define WIN(name, bytes) __declspec(dllexport)
__declspec(dllimport) void SetLastError(u32);
// The import library of kernel32 already defines the public names.
#define MultiByteToWideChar WxeMultiByteToWideChar
#define WideCharToMultiByte WxeWideCharToMultiByte
__declspec(dllimport) int WxeToWide(u32, u32, const char *, int, u16 *, int);
__declspec(dllimport) int WxeFromWide(u32, u32, const u16 *, int, char *, int, const char *, int *);
#endif
#ifdef _M_IX86
u32 __stdcall GetACP(void);
#endif
#include "codepages.h"
#include "codepages.inc"
const u32 wxe_code_page_count = sizeof wxe_code_pages / sizeof *wxe_code_pages;
const CodePage *wxe_code_page(u32 number) {
    for (u32 j = 0; j < wxe_code_page_count; ++j)
        if (wxe_code_pages[j].number == number) return wxe_code_pages + j;
    return NULL;
}
static int fail(u32 code) {
    SetLastError(code);
    return 0;
}
// UTF-16 is a name for MLang, not a page of the functions below.
int WIN(IsValidCodePage, 4) IsValidCodePage(u32 cp) { return cp != 1200 && cp != 1201 && wxe_code_page(cp); }
static u32 code_page(u32 cp) {
    if (cp != 0 && cp != 1 && cp != 3) return cp;
#ifdef _M_IX86
    return GetACP();
#else
    return 1252;
#endif
}
int WIN(GetCPInfo, 8) GetCPInfo(u32 cp, u32 *out) {
    cp = code_page(cp);
    if (!out || !IsValidCodePage(cp)) return fail(87);
    out[0] = cp == 65001 ? 4 : 1;
    out[1] = '?';
    out[2] = out[3] = out[4] = 0;
    return 1;
}
int WIN(GetCPInfoExW, 12) GetCPInfoExW(u32 cp, u32 flags, u32 *out) {
    if (flags) return fail(87);
    if (!GetCPInfo(cp, out)) return 0;
    cp = code_page(cp);
    ((u16 *)out)[9] = '?';
    out[5] = cp;
    u16 *dst = (u16 *)(out + 6);
    u32 scale = 10000;
    while (scale > cp) scale /= 10;
    for (; scale; scale /= 10) *dst++ = '0' + cp / scale % 10;
    *dst++ = ' ';
    *dst++ = '(';
    const char *name = cp == 65001 ? "UTF-8" : cp == 1252 ? "ANSI - Latin I" : wxe_code_page(cp)->text;
    while (*name) *dst++ = *name++;
    *dst++ = ')';
    *dst = 0;
    return 1;
}

int WIN(MultiByteToWideChar, 24) MultiByteToWideChar(u32 cp, u32 flags, const char *src, int len, u16 *dst, int cap) {
    cp = code_page(cp);
    if (!IsValidCodePage(cp) || !src || !len || len < -1 || cap < 0 || (cap && !dst)) return fail(87);
    if (cp == 65001 || cp == 1252) {
        // The converter records the precise failure in this thread's TEB.
#ifdef _M_IX86
        return wxe_call8(0x264, cp, flags, U(src), len, U(dst), cap, 0, 0);
#else
        return WxeToWide(cp, flags, src, len, dst, cap);
#endif
    }
    int table = wxe_code_page(cp)->table, n = 0;
    if ((const void *)dst == src) return fail(87);
    for (;; ++n) {
        if (len >= 0 && n == len) return n;
        u8 c = src[n];
        u16 wide = c < 128 ? c : table < 0 ? c & 127 : wxe_upper_halves[table][c - 128];
        if (wide == 0xfffd && flags & 8) return fail(1113);
        if (cap) {
            if (n == cap) return fail(122);
            dst[n] = wide;
        }
        if (len < 0 && !c) return n + 1;
        if (n == 0x7ffffffe) return fail(87);
    }
}
int WIN(WideCharToMultiByte, 32) WideCharToMultiByte(u32 cp, u32 flags, const u16 *src, int len, char *dst,
                                                     int cap, const char *def, int *used) {
    cp = code_page(cp);
    if (!IsValidCodePage(cp) || !src || !len || len < -1 || cap < 0 || (cap && !dst)) return fail(87);
    if (cp == 65001 || cp == 1252) {
        // The converter reports substitutions and failures for both explicit
        // CP_UTF8 and the PE32 ACP aliases, including unpaired surrogates.
#ifdef _M_IX86
        return wxe_call8(0x265, cp, flags, U(src), len, U(dst), cap, U(def), U(used));
#else
        return WxeFromWide(cp, flags, src, len, dst, cap, def, used);
#endif
    }
    int table = wxe_code_page(cp)->table, n = 0, replaced = 0;
    if ((const void *)src == dst) return fail(87);
    for (int j = 0; len < 0 || j < len; ++j, ++n) {
        u16 wide = src[j];
        int c = wide < 128 ? wide : -1;
        for (int k = 0; c < 0 && table >= 0 && wide != 0xfffd && k < 128; ++k)
            if (wxe_upper_halves[table][k] == wide) c = k + 128;
        if (c < 0) {
            // One replacement stands for both halves of a surrogate pair.
            if ((wide & 0xfc00) == 0xd800 && (len < 0 || j + 1 < len) && (src[j + 1] & 0xfc00) == 0xdc00) ++j;
            c = def ? (u8)*def : '?';
            replaced = 1;
        }
        if (cap) {
            if (n == cap) return fail(122);
            dst[n] = c;
        }
        if (n == 0x7ffffffe) return fail(87);
        if (len < 0 && !wide) {
            ++n;
            break;
        }
    }
    if (used) *used = replaced;
    return n;
}
