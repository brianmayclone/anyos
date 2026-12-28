// SPDX-License-Identifier: MIT
// PE32 date and time pictures, and ANSI forms of path and locale calls.
// The ANSI code page is UTF-8.
#include "runtime.h"
void *malloc(size_t);
void free(void *);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
int __stdcall GetLocaleInfoW(u32, u32, u16 *, int);
int __stdcall LCMapStringW(u32, u32, const u16 *, int, u16 *, int);
u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
u32 __stdcall GetCurrentDirectoryW(u32, u16 *);
int __stdcall SetEnvironmentVariableW(const u16 *, const u16 *);
int __stdcall IsBadReadPtr(const void *, u32);
void __stdcall OutputDebugStringA(const char *);
u32 __stdcall CreateFileW(const u16 *, u32, u32, const u32 *, u32, u32, u32);
u32 __stdcall CreateFileA(const char *, u32, u32, const u32 *, u32, u32, u32);
int __stdcall ReadFile(u32, void *, u32, u32 *, void *);
int __stdcall WriteFile(u32, const void *, u32, u32 *, void *);
int __stdcall SetEndOfFile(u32);
int __stdcall CloseHandle(u32);
u32 __stdcall SetFilePointer(u32, int, int *, u32);
int __stdcall GetVolumeInformationW(const u16 *, u16 *, u32, u32 *, u32 *, u32 *, u16 *, u32);
void __declspec(noreturn) __stdcall ExitProcess(u32);

typedef struct {
    u16 year, month, weekday, day, hour, minute, second, ms;
} Calendar;
void __stdcall GetLocalTime(Calendar *);
int __stdcall SystemTimeToFileTime(const Calendar *, void *);
int __stdcall FileTimeToSystemTime(const void *, Calendar *);

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
static u16 *widen(const char *text, int n, int *units) {
    *units = MultiByteToWideChar(0, 0, text, n, NULL, 0);
    u16 *wide = *units > 0 ? malloc(*units * sizeof(u16)) : NULL;
    if (wide) MultiByteToWideChar(0, 0, text, n, wide, *units);
    return wide;
}

// A bounded result. Units past the limit are an error, never truncated.
enum { LIMIT = 256 };
typedef struct {
    u16 text[LIMIT];
    int n;
} Text;
static void add(Text *out, u16 c) {
    if (out->n < LIMIT) out->text[out->n] = c;
    ++out->n;
}
static void number(Text *out, u32 value, int digits) {
    u16 buffer[10];
    int n = 0;
    do buffer[n++] = (u16)('0' + value % 10);
    while (value /= 10);
    while (digits-- > n) add(out, '0');
    while (n) add(out, buffer[--n]);
}
static void locale_text(Text *out, u32 locale, u32 type, int most) {
    u16 text[80];
    int n = GetLocaleInfoW(locale, type, text, 80);
    for (int i = 0; i + 1 < n && i < most; ++i) add(out, text[i]);
}

enum { NO_SECONDS = 2, NO_MARKER = 4, FORCE_24 = 8, NO_MINUTES = 1 };
static void picture(Text *out, u32 locale, const u16 *f, const Calendar *t, int date, u32 flags) {
    int kept = 0; // Length up to the last field, for a dropped separator.
    while (*f) {
        u16 c = *f;
        if (c == '\'') {
            for (++f; *f; ++f) {
                if (*f == '\'' && *++f != '\'') break;
                add(out, *f);
            }
            continue;
        }
        int run = 1;
        while (f[run] == c) ++run;
        int handled = 1;
        if (date) {
            switch (c) {
            case 'd':
                if (run < 3) number(out, t->day, run);
                else locale_text(out, locale, (run == 3 ? 0x31 : 0x2a) + (t->weekday + 6) % 7, LIMIT);
                break;
            case 'M':
                if (run < 3) number(out, t->month, run);
                else locale_text(out, locale, (run == 3 ? 0x44 : 0x38) + t->month - 1, LIMIT);
                break;
            case 'y':
                if (run < 3) number(out, t->year % 100, run);
                else number(out, t->year, 4);
                break;
            case 'g': break; // One era without a name.
            default: handled = 0;
            }
        } else {
            u32 hour = c == 'h' && !(flags & FORCE_24) ? (t->hour + 11) % 12 + 1 : t->hour;
            int drop = (c == 's' && flags & (NO_SECONDS | NO_MINUTES)) || (c == 'm' && flags & NO_MINUTES);
            switch (c) {
            case 'h':
            case 'H': number(out, hour, run < 2 ? 1 : 2); break;
            case 'm':
            case 's':
                if (drop) out->n = kept;
                else number(out, c == 'm' ? t->minute : t->second, run < 2 ? 1 : 2);
                break;
            case 't':
                if (flags & NO_MARKER) out->n = kept;
                else locale_text(out, locale, t->hour < 12 ? 0x28 : 0x29, run == 1 ? 1 : LIMIT);
                break;
            default: handled = 0;
            }
        }
        if (handled) {
            kept = out->n;
        } else {
            for (int i = 0; i < run; ++i) add(out, c);
        }
        f += run;
    }
}
static int valid(const Calendar *t, int date) {
    return date ? t->month >= 1 && t->month <= 12 && t->day >= 1 && t->day <= 31
                : t->hour < 24 && t->minute < 60 && t->second < 60;
}
static int format(Text *out, u32 locale, u32 flags, const Calendar *time, const u16 *f, int date) {
    Calendar now;
    if (time) now = *time;
    else GetLocalTime(&now);
    if (!valid(&now, date)) return fail(87);
    if (date) {
        // The weekday member is ignored on input.
        Calendar day = {now.year, now.month, 0, now.day, 0, 0, 0, 0};
        u32 ticks[2];
        if (!SystemTimeToFileTime(&day, ticks) || !FileTimeToSystemTime(ticks, &now)) return fail(87);
    }
    u16 standard[80];
    if (!f) {
        u32 type = !date ? 0x1003 : flags & 8 ? 0x1006 : flags & 2 ? 0x20 : 0x1f;
        if (!GetLocaleInfoW(locale, type, standard, 80)) return 0;
        f = standard;
    } else if (date ? flags & 0xb : 0) {
        return fail(1004); // A picture excludes the standard formats.
    }
    out->n = 0;
    picture(out, locale, f, &now, date, flags);
    add(out, 0);
    return out->n <= LIMIT || fail(122);
}
static int wide_result(const Text *t, u16 *out, int cap) {
    if (cap < 0 || (cap && !out)) return fail(87);
    if (!cap) return t->n;
    if (cap < t->n) return fail(122);
    __builtin_memcpy(out, t->text, t->n * sizeof(u16));
    return t->n;
}
static int ansi_format(u32 locale, u32 flags, const Calendar *time, const char *f, char *out, int cap, int date) {
    if (cap < 0 || (cap && !out)) return fail(87);
    int units = 0;
    u16 *wide = f ? widen(f, -1, &units) : NULL;
    if (f && !wide) return fail(8);
    Text text;
    int ok = format(&text, locale, flags, time, wide, date);
    free(wide);
    return ok ? WideCharToMultiByte(0, 0, text.text, text.n, out, cap, NULL, NULL) : 0;
}
int WIN(GetDateFormatW, 24)
GetDateFormatW(u32 locale, u32 flags, const Calendar *time, const u16 *f, u16 *out, int cap) {
    Text text;
    return format(&text, locale, flags, time, f, 1) ? wide_result(&text, out, cap) : 0;
}
int WIN(GetTimeFormatW, 24)
GetTimeFormatW(u32 locale, u32 flags, const Calendar *time, const u16 *f, u16 *out, int cap) {
    Text text;
    return format(&text, locale, flags, time, f, 0) ? wide_result(&text, out, cap) : 0;
}
u32 __stdcall LocaleNameToLCID(const u16 *, u32);
int WIN(GetDateFormatEx, 28)
GetDateFormatEx(const u16 *name, u32 flags, const Calendar *time, const u16 *f, u16 *out, int cap,
                const u16 *calendar) {
    if (calendar) return fail(87);
    u32 locale = LocaleNameToLCID(name, 0);
    return locale ? GetDateFormatW(locale, flags, time, f, out, cap) : 0;
}
int WIN(GetTimeFormatEx, 24)
GetTimeFormatEx(const u16 *name, u32 flags, const Calendar *time, const u16 *f, u16 *out, int cap) {
    u32 locale = LocaleNameToLCID(name, 0);
    return locale ? GetTimeFormatW(locale, flags, time, f, out, cap) : 0;
}
int WIN(GetDateFormatA, 24)
GetDateFormatA(u32 locale, u32 flags, const Calendar *time, const char *f, char *out, int cap) {
    return ansi_format(locale, flags, time, f, out, cap, 1);
}
int WIN(GetTimeFormatA, 24)
GetTimeFormatA(u32 locale, u32 flags, const Calendar *time, const char *f, char *out, int cap) {
    return ansi_format(locale, flags, time, f, out, cap, 0);
}

int WIN(LCMapStringA, 24) LCMapStringA(u32 locale, u32 flags, const char *src, int n, char *out, int cap) {
    if (!src || !n || cap < 0 || (cap && !out)) return fail(87);
    int units;
    u16 *wide = widen(src, n, &units);
    if (!wide) return fail(units ? 8 : 1113);
    int result = 0;
    if (flags & 0x400) { // A sort key is a byte string in both forms.
        result = LCMapStringW(locale, flags, wide, units, (u16 *)out, cap);
    } else {
        int mapped = LCMapStringW(locale, flags, wide, units, NULL, 0);
        u16 *text = mapped > 0 ? malloc(mapped * sizeof(u16)) : NULL;
        if (text && LCMapStringW(locale, flags, wide, units, text, mapped))
            result = WideCharToMultiByte(0, 0, text, mapped, out, cap, NULL, NULL);
        free(text);
    }
    free(wide);
    return result;
}

// The result excludes the terminator, a required size includes it.
static u32 narrow_path(const u16 *path, char *out, u32 cap) {
    u32 bytes = WideCharToMultiByte(0, 0, path, -1, NULL, 0, NULL, NULL);
    if (!bytes || cap < bytes || !out) return bytes;
    WideCharToMultiByte(0, 0, path, -1, out, cap, NULL, NULL);
    return bytes - 1;
}
u32 WIN(GetFullPathNameA, 16) GetFullPathNameA(const char *path, u32 cap, char *out, char **part) {
    if (part) *part = NULL;
    int units;
    u16 *wide = path ? widen(path, -1, &units) : NULL;
    if (!wide) return fail(87);
    u16 full[1024];
    u32 n = GetFullPathNameW(wide, 1024, full, NULL);
    free(wide);
    if (!n || n >= 1024) return n ? (u32)fail(206) : 0;
    n = narrow_path(full, out, cap);
    if (part && out && n && n < cap)
        for (u32 i = n; i && out[i - 1] != '\\'; --i) *part = out + i - 1;
    return n;
}
u32 WIN(GetCurrentDirectoryA, 8) GetCurrentDirectoryA(u32 cap, char *out) {
    u16 path[1024];
    u32 n = GetCurrentDirectoryW(1024, path);
    return n && n < 1024 ? narrow_path(path, out, cap) : 0;
}
int WIN(SetEnvironmentVariableA, 8) SetEnvironmentVariableA(const char *key, const char *value) {
    int units;
    u16 *name = key ? widen(key, -1, &units) : NULL;
    u16 *text = value ? widen(value, -1, &units) : NULL;
    int ok = name && (text || !value) ? SetEnvironmentVariableW(name, text) : fail(87);
    free(name);
    free(text);
    return ok;
}
int WIN(IsBadStringPtrW, 8) IsBadStringPtrW(const u16 *text, u32 most) {
    if (!text) return most != 0;
    for (u32 i = 0; i < most; ++i) {
        // Probe once per page and at the start.
        if ((!i || !(U(text + i) & 4095)) && IsBadReadPtr(text + i, 2)) return 1;
        if (!text[i]) return 0;
    }
    return 0;
}
int WIN(FreeResource, 4) FreeResource(u32 resource) {
    (void)resource; // Resources stay mapped with their module.
    return 0;
}
void __declspec(noreturn) WIN(FatalAppExitA, 8) FatalAppExitA(u32 action, const char *text) {
    (void)action;
    if (text) OutputDebugStringA(text);
    ExitProcess(3);
}
typedef int(__stdcall *LocaleProcA)(const char *);
int WIN(EnumSystemLocalesA, 8) EnumSystemLocalesA(LocaleProcA callback, u32 flags) {
    (void)flags;
    if (!callback) return fail(87);
    static const char ids[][9] = {"00000409", "00000407", "00000807", "0000040c", "00000415"};
    for (unsigned i = 0; i < sizeof ids / sizeof *ids && callback(ids[i]); ++i) {}
    return 1;
}

// Volumes are known by drive letter only and have no volume names.
u32 WIN(FindFirstVolumeW, 8) FindFirstVolumeW(u16 *name, u32 cap) {
    if (name && cap) *name = 0;
    SetLastError(18); // ERROR_NO_MORE_FILES
    return UINT32_MAX;
}
int WIN(FindNextVolumeW, 12) FindNextVolumeW(u32 find, u16 *name, u32 cap) {
    (void)find;
    if (name && cap) *name = 0;
    return fail(18);
}
int WIN(FindVolumeClose, 4) FindVolumeClose(u32 find) { return (void)find, fail(6); }

int WIN(IsSystemResumeAutomatic, 0) IsSystemResumeAutomatic(void) { return 0; } // only a person wakes the computer

#include "multimedia_io.h"

// No event sounds yet. Stopping them always succeeds, playing one reports failure.
int WIN(sndPlaySoundA, 8) sndPlaySoundA(const char *name, u32 flags) {
    (void)flags;
    return !name;
}
int WIN(PlaySoundA, 12) PlaySoundA(const char *name, u32 module, u32 flags) {
    (void)module; (void)flags;
    return !name;
}
int WIN(PlaySoundW, 12) PlaySoundW(const u16 *name, u32 module, u32 flags) {
    (void)module; (void)flags;
    return !name;
}

void WIN(DebugBreak, 0) DebugBreak(void) { __asm__ volatile("int3"); }

// An aggregated IMarshal. Its owner lives in one address space and may be
// called from any thread, so nothing is ever written to a stream.
typedef struct Unknown {
    void *const *vt;
} Unknown;
typedef struct {
    void *const *inner, *const *marshal;
    Unknown *outer;
    u32 refs;
} Marshaler;
#define COM_REF(o, slot) ((u32(__stdcall *)(void *))(o)->vt[slot])(o)
static Marshaler *from_marshal(void *self) { return (Marshaler *)((u8 *)self - offsetof(Marshaler, marshal)); }
static u32 __stdcall marshaler_add(Marshaler *m) { return __atomic_add_fetch(&m->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall marshaler_release(Marshaler *m) {
    u32 refs = __atomic_sub_fetch(&m->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) free(m);
    return refs;
}
static u32 __stdcall marshaler_query(Marshaler *m, const u32 *iid, void **out) {
    if (!out) return 0x80004003;
    *out = NULL;
    // IUnknown is 0, IMarshal is 3, both in the OLE range.
    if (!iid || (iid[0] != 0 && iid[0] != 3) || iid[1] || iid[2] != 0xc0 || iid[3] != 0x46000000) return 0x80004002;
    if (iid[0]) {
        *out = &m->marshal;
        COM_REF(m->outer, 1);
    } else {
        *out = m;
        marshaler_add(m);
    }
    return 0;
}
static u32 __stdcall outer_query(void *self, const void *iid, void **out) {
    return ((u32(__stdcall *)(void *, const void *, void **))from_marshal(self)->outer->vt[0])(from_marshal(self)->outer, iid, out);
}
static u32 __stdcall outer_add(void *self) { return COM_REF(from_marshal(self)->outer, 1); }
static u32 __stdcall outer_release(void *self) { return COM_REF(from_marshal(self)->outer, 2); }
static u32 __stdcall no_class(void *a, void *b, void *c, u32 d, void *e, u32 f, void *g) {
    return (void)a, (void)b, (void)c, (void)d, (void)e, (void)f, (void)g, 0x80004001;
}
static u32 __stdcall no_marshal(void *a, void *b, void *c, void *d, u32 e, void *f, u32 g) {
    return (void)a, (void)b, (void)c, (void)d, (void)e, (void)f, (void)g, 0x80004001;
}
static u32 __stdcall no_unmarshal(void *a, void *b, void *c, void **d) {
    if (d) *d = NULL;
    return (void)a, (void)b, (void)c, 0x80004001;
}
static u32 __stdcall no_release(void *a, void *b) { return (void)a, (void)b, 0x80004001; }
static u32 __stdcall disconnect(void *a, u32 b) { return (void)a, (void)b, 0; }
u32 WIN(CoCreateFreeThreadedMarshaler, 8) CoCreateFreeThreadedMarshaler(Unknown *outer, void **out) {
    static void *const inner[] = {marshaler_query, marshaler_add, marshaler_release};
    static void *const methods[] = {outer_query, outer_add, outer_release, no_class, no_class,
                                    no_marshal, no_unmarshal, no_release, disconnect};
    if (!out) return 0x80004003;
    Marshaler *m = malloc(sizeof *m);
    *out = m;
    if (!m) return 0x8007000e;
    *m = (Marshaler){inner, methods, outer ? outer : (Unknown *)m, 1};
    return 0;
}

// The initial APIC ID identifies the current virtual CPU.
u32 WIN(GetCurrentProcessorNumber, 0) GetCurrentProcessorNumber(void) {
    u32 a = 1, b, c, d;
    __asm__ volatile("cpuid" : "+a"(a), "=b"(b), "=c"(c), "=d"(d));
    return b >> 24;
}

// File functions of 16-bit Windows. The linker drops the underscore of names
// exported here, build.rs lists them.
u32 __stdcall _lopen(const char *path, int mode) {
    static const u32 access[4] = {0x80000000u, 0x40000000u, 0xc0000000u, 0}, share[8] = {3, 0, 1, 2, 3, 3, 3, 3};
    if (!path || (mode & 3) == 3) return fail(87) - 1u;
    return CreateFileA(path, access[mode & 3], share[mode >> 4 & 7], NULL, 3, 0x80, 0);
}
u32 __stdcall _lcreat(const char *path, int attributes) {
    if (!path) return fail(87) - 1u;
    return CreateFileA(path, 0xc0000000u, 3, NULL, 2, attributes & 7 ? (u32)attributes & 7 : 0x80, 0);
}
u32 __stdcall _lread(u32 file, void *data, u32 bytes) {
    u32 done = 0;
    return ReadFile(file, data, bytes, &done, NULL) ? done : UINT32_MAX;
}
u32 __stdcall _lwrite(u32 file, const void *data, u32 bytes) {
    u32 done = 0;
    if (!bytes) return SetEndOfFile(file) ? 0 : UINT32_MAX;
    return WriteFile(file, data, bytes, &done, NULL) ? done : UINT32_MAX;
}
u32 __stdcall _llseek(u32 file, int offset, int origin) {
    return SetFilePointer(file, offset, NULL, (u32)origin);
}
u32 __stdcall _lclose(u32 file) { return CloseHandle(file) ? 0 : UINT32_MAX; }

int WIN(GetVolumeInformationA, 32)
GetVolumeInformationA(const char *root, char *name, u32 room, u32 *serial, u32 *longest, u32 *flags, char *system,
                      u32 system_room) {
    u16 label[261], kind[261];
    int units;
    u16 *wide = root ? widen(root, -1, &units) : NULL;
    if (root && !wide) return fail(87);
    int ok = GetVolumeInformationW(wide, label, 261, serial, longest, flags, kind, 261);
    free(wide);
    if (!ok) return 0;
    if (name && !WideCharToMultiByte(0, 0, label, -1, name, (int)room, NULL, NULL)) return fail(234);
    if (system && !WideCharToMultiByte(0, 0, kind, -1, system, (int)system_room, NULL, NULL)) return fail(234);
    return 1;
}

// The access a caller asks for is not narrower than what it gets. Timers here
// are exact, so CREATE_WAITABLE_TIMER_HIGH_RESOLUTION asks for nothing more.
u32 __stdcall CreateWaitableTimerW(const void *, int, const u16 *);
u32 __stdcall CreateWaitableTimerA(const void *, int, const char *);
u32 WIN(CreateWaitableTimerExW, 16) CreateWaitableTimerExW(const void *attrs, const u16 *name, u32 flags, u32 access) {
    (void)access;
    return flags & ~3u ? (SetLastError(87), 0) : CreateWaitableTimerW(attrs, flags & 1, name);
}
u32 WIN(CreateWaitableTimerExA, 16) CreateWaitableTimerExA(const void *attrs, const char *name, u32 flags, u32 access) {
    (void)access;
    return flags & ~3u ? (SetLastError(87), 0) : CreateWaitableTimerA(attrs, flags & 1, name);
}
