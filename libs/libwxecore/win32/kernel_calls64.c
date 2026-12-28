// SPDX-License-Identifier: MIT
// Smaller KERNEL32 functions of 64-bit programs: local memory with a lock,
// dates in the ANSI code page, win.ini, date formats and pages in memory.
#include "dispatcher.h"
typedef struct { u16 year, month, weekday, day, hour, minute, second, thousandth; } Time;
#define EXPORT __declspec(dllexport)
extern void *malloc(size_t);
extern void free(void *);
DISPATCH_IMPORT size_t WxeHeapSize(const void *);
DISPATCH_IMPORT int IsBadReadPtr(const void *, uintptr_t);
int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
int GetDateFormatW(u32, u32, const Time *, const u16 *, u16 *, int);
int GetTimeFormatW(u32, u32, const Time *, const u16 *, u16 *, int);
int GetLocaleInfoEx(const u16 *, u32, u16 *, int);
u32 GetPrivateProfileStringA(const char *, const char *, const char *, char *, u32, const char *);
u32 GetPrivateProfileStringW(const u16 *, const u16 *, const u16 *, u16 *, u32, const u16 *);
u32 GetSystemDefaultUILanguage(void);
int LCIDToLocaleName(u32, u16 *, int, u32);

static int fail(u32 error) { return SetLastError(error), 0; }

// ---- local memory ----
// It is always fixed: the handle is the address and has no lock count.
static size_t known(const void *p) { return p ? WxeHeapSize(p) : 0; }
EXPORT void *LocalLock(void *p) {
    if (known(p)) return p;
    return SetLastError(6), NULL;
}
EXPORT int LocalUnlock(void *p) { return fail(known(p) ? 158 : 6); } // ERROR_NOT_LOCKED
EXPORT size_t LocalSize(void *p) {
    size_t bytes = known(p);
    if (!bytes) SetLastError(6);
    return bytes;
}
EXPORT u32 LocalFlags(void *p) { return known(p) ? 0 : (SetLastError(6), 0x8000); } // LMEM_INVALID_HANDLE

// ---- dates ----
typedef int Formatter(u32, u32, const Time *, const u16 *, u16 *, int);
static int ansi(Formatter *w, u32 locale, u32 flags, const Time *t, const char *format, char *out, int cap) {
    u16 *wide = NULL, text[256];
    if (cap < 0 || (cap && !out)) return fail(87);
    if (format) {
        int n = MultiByteToWideChar(0, 0, format, -1, NULL, 0);
        if (!n) return 0;
        if (!(wide = malloc((size_t)n * 2))) return fail(8);
        MultiByteToWideChar(0, 0, format, -1, wide, n);
    }
    int n = w(locale, flags, t, wide, text, 256);
    free(wide);
    return n ? WideCharToMultiByte(0, 0, text, n, out, cap, NULL, NULL) : 0;
}
EXPORT int GetDateFormatA(u32 locale, u32 flags, const Time *t, const char *format, char *out, int cap) {
    return ansi(GetDateFormatW, locale, flags, t, format, out, cap);
}
EXPORT int GetTimeFormatA(u32 locale, u32 flags, const Time *t, const char *format, char *out, int cap) {
    return ansi(GetTimeFormatW, locale, flags, t, format, out, cap);
}
EXPORT int EnumDateFormatsExEx(int (*each)(u16 *, u32, intptr_t), const u16 *locale, u32 flags, intptr_t own) {
    u32 kind = flags & 0x8b;
    u16 text[80];
    if (!each) return fail(87);
    if (kind & (kind - 1) || flags & ~0x8bu) return fail(1004);
    // LOCALE_SSHORTDATE, LOCALE_SLONGDATE, LOCALE_SYEARMONTH, LOCALE_SMONTHDAY
    u32 what = kind == 2 ? 0x20 : kind == 8 ? 0x1006 : kind == 0x80 ? 0x78 : 0x1f;
    if (!GetLocaleInfoEx(locale, what, text, 80)) return 0;
    each(text, 1, own); // the Gregorian calendar
    return 1;
}
EXPORT int EnumUILanguagesW(int (*each)(u16 *, intptr_t), u32 flags, intptr_t own) {
    enum { AS_NAME = 8, AS_ID = 4 };
    u32 id = GetSystemDefaultUILanguage();
    u16 text[86];
    if (!each) return fail(87);
    if (flags & ~0x3cu || (flags & AS_NAME && flags & AS_ID)) return fail(1004);
    if (flags & AS_NAME) {
        if (!LCIDToLocaleName(id, text, 85, 0)) return 0;
    } else {
        for (int i = 0; i < 4; ++i) text[i] = (u16)"0123456789abcdef"[id >> (12 - 4 * i) & 15];
        text[4] = 0;
    }
    each(text, own);
    return 1;
}

// ---- win.ini ----
EXPORT u32 GetProfileStringA(const char *section, const char *key, const char *fallback, char *out, u32 cap) {
    return GetPrivateProfileStringA(section, key, fallback, out, cap, "C:\\Windows\\win.ini");
}
EXPORT u32 GetProfileStringW(const u16 *section, const u16 *key, const u16 *fallback, u16 *out, u32 cap) {
    return GetPrivateProfileStringW(section, key, fallback, out, cap, L"C:\\Windows\\win.ini");
}

// ---- pages ----
EXPORT int IsBadHugeReadPtr(const void *p, uintptr_t bytes) { return IsBadReadPtr(p, bytes); }
// anyOS has no page file: a page that was used once stays in memory.
EXPORT int VirtualLock(void *address, size_t bytes) {
    uintptr_t at = (uintptr_t)address, last = at + bytes - 1;
    if (!address || !bytes || last < at) return fail(87);
    if (IsBadReadPtr(address, bytes)) return fail(998); // ERROR_NOACCESS
    for (;; at = (at & ~(uintptr_t)4095) + 4096) {
        (void)*(volatile uint8_t *)at;
        if ((last ^ at) < 4096) return 1;
    }
}
// Which pages are in memory is not told to programs.
EXPORT int K32QueryWorkingSet(void *process, void *out, u32 bytes) { return (void)process, (void)out, (void)bytes, fail(50); }
EXPORT int K32QueryWorkingSetEx(void *process, void *out, u32 bytes) { return (void)process, (void)out, (void)bytes, fail(50); }

// Only valid inside a recovery callback, which nothing calls here.
EXPORT u32 ApplicationRecoveryInProgress(int *cancelled) {
    if (!cancelled) return 0x80070057;
    return *cancelled = 0, 0x80004005;
}
EXPORT void ApplicationRecoveryFinished(int success) { (void)success; }
