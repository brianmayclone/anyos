// SPDX-License-Identifier: MIT
// PE32 CRT: what the Visual C++ 2015 and later libraries import from the
// universal CRT. The heap functions with "_base" skip a debug heap that WXE
// does not have.
#include "runtime.h"

extern int *_errno(void);
extern void *malloc(size_t), *calloc(size_t, size_t), *realloc(void *, size_t);
extern void free(void *);
extern size_t _msize(void *);
extern uintptr_t _beginthreadex(const u32 *, u32, u32(__stdcall *)(void *), void *, u32, u32 *);
extern void __declspec(noreturn) _endthreadex(u32);
extern int _seh_filter_exe(u32, void *);
extern int _gmtime64_s(int *, const int64_t *);
extern int _wcsicmp(const u16 *, const u16 *);
extern int iswctype(u16, u16);
extern char *fgets(char *, int, void *);
extern int fputs(const char *, void *);
extern u32 __stdcall ResumeThread(u32), GetCurrentProcess(void), TlsAlloc(void);
extern int __stdcall CloseHandle(u32), TlsSetValue(u32, void *), TlsFree(u32);
extern void *__stdcall TlsGetValue(u32);
extern int __stdcall GetProcessTimes(u32, int64_t *, int64_t *, int64_t *, int64_t *);
extern void __stdcall GetSystemTimeAsFileTime(int64_t *);
extern u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
extern int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
extern int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

CRT void *_malloc_base(size_t n) { return malloc(n); }
CRT void *_calloc_base(size_t n, size_t width) { return calloc(n, width); }
CRT void *_realloc_base(void *p, size_t n) { return realloc(p, n); }
CRT void _free_base(void *p) { free(p); }
CRT void *_expand(void *p, size_t n) { return p && n <= _msize(p) ? p : NULL; }
CRT void *_recalloc(void *p, size_t n, size_t width) {
    if (width && n > UINT32_MAX / width) {
        *_errno() = 12;
        return NULL;
    }
    size_t bytes = n * width, before = p ? _msize(p) : 0;
    char *out = realloc(p, bytes);
    for (size_t i = before; out && i < bytes; i++) out[i] = 0;
    return out;
}

CRT int _seh_filter_dll(u32 code, void *info) { return code == 0xe06d7363 ? _seh_filter_exe(code, info) : 0; }
CRT void _c_exit(void) {}

// The thread of _beginthread closes its own handle at the end.
typedef struct {
    void(__cdecl *proc)(void *);
    void *arg;
    u32 handle;
} Start;
static volatile u32 start_slot; // TLS index + 1
static u32 slot(void) {
    if (!start_slot) {
        u32 index = TlsAlloc(), none = 0;
        if (index != UINT32_MAX &&
            !__atomic_compare_exchange_n(&start_slot, &none, index + 1, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            TlsFree(index);
    }
    return start_slot;
}
CRT __declspec(noreturn) void _endthread(void) {
    Start *start = start_slot ? TlsGetValue(start_slot - 1) : NULL;
    if (start) {
        CloseHandle(start->handle);
        free(start);
    }
    _endthreadex(0);
}
static u32 __stdcall started(void *arg) {
    Start *start = arg;
    TlsSetValue(start_slot - 1, start);
    start->proc(start->arg);
    _endthread();
}
CRT uintptr_t _beginthread(void(__cdecl *proc)(void *), u32 stack, void *arg) {
    Start *start = proc && slot() ? malloc(sizeof *start) : NULL;
    if (!start) {
        *_errno() = proc ? 12 : 22;
        return UINT32_MAX;
    }
    *start = (Start){proc, arg, 0};
    u32 handle = _beginthreadex(NULL, stack, started, start, 4, NULL); // CREATE_SUSPENDED
    if (!handle) {
        free(start);
        return UINT32_MAX;
    }
    start->handle = handle;
    ResumeThread(handle);
    return handle;
}

// Milliseconds since the process started.
CRT int clock(void) {
    int64_t created, unused, now;
    if (!GetProcessTimes(GetCurrentProcess(), &created, &unused, &unused, &unused)) return -1;
    GetSystemTimeAsFileTime(&now);
    uint64_t past = now > created ? (uint64_t)(now - created) : 0;
    u32 rest, high = (u32)(past >> 32) % 10000, ms;
    __asm__("divl %4" : "=a"(ms), "=d"(rest) : "a"((u32)past), "d"(high), "rm"(10000u) : "cc");
    return (int)ms;
}
// The local time zone is UTC. Fields out of range carry into the next one.
CRT int64_t _mktime64(int *tm) {
    if (!tm) {
        *_errno() = 22;
        return -1;
    }
    int month = tm[4] % 12;
    int64_t year = (int64_t)tm[5] + tm[4] / 12 + 1900;
    if (month < 0) month += 12, year--;
    int64_t seconds = -1;
    if (year >= 1969 && year <= 3001) {
        static const u16 before[] = {0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334};
        int past = (int)year - (month < 2);
        int64_t days = (year - 1970) * 365 + (past / 4 - past / 100 + past / 400) - 477 + before[month] + tm[3] - 1;
        seconds = days * 86400 + (int64_t)tm[2] * 3600 + (int64_t)tm[1] * 60 + tm[0];
    }
    if (seconds < 0 || _gmtime64_s(tm, &seconds)) {
        *_errno() = 22;
        return -1;
    }
    return seconds;
}
CRT int64_t _mkgmtime64(int *tm) { return _mktime64(tm); }
CRT int mktime(int *tm) { // MSVCRT keeps a 32-bit time_t
    int64_t seconds = _mktime64(tm);
    return seconds > INT32_MAX ? -1 : (int)seconds;
}

CRT int iswprint(u16 c) { return iswctype(c, 0x157); }
CRT int _wcsicoll(const u16 *a, const u16 *b) { return _wcsicmp(a, b); }
CRT u16 *_wcsrev(u16 *text) {
    u16 *end = text;
    while (*end) end++;
    for (u16 *from = text; from < end;) {
        u16 c = *from;
        *from++ = *--end;
        *end = c;
    }
    return text;
}
CRT u16 *_wfullpath(u16 *out, const u16 *path, size_t room) {
    if (!path || !*path) path = u".";
    u32 need = GetFullPathNameW(path, 0, NULL, NULL);
    if (!need || (out && need > room)) {
        *_errno() = need ? 34 : 22;
        return NULL;
    }
    u16 *to = out ? out : malloc(need * sizeof *to);
    if (to && GetFullPathNameW(path, need, to, NULL) < need) return to;
    if (!out) free(to);
    return NULL;
}
CRT u16 *fgetws(u16 *out, int room, void *stream) {
    char *bytes = out && room > 0 ? malloc((size_t)room) : NULL;
    int ok = bytes && fgets(bytes, room, stream) && MultiByteToWideChar(0, 0, bytes, -1, out, room);
    free(bytes);
    return ok ? out : NULL;
}
CRT int fputws(const u16 *text, void *stream) {
    int need = WideCharToMultiByte(0, 0, text, -1, NULL, 0, NULL, NULL), result = -1;
    char *bytes = need > 0 ? malloc((size_t)need) : NULL;
    if (bytes && WideCharToMultiByte(0, 0, text, -1, bytes, need, NULL, NULL)) result = fputs(bytes, stream);
    free(bytes);
    return result;
}

// Take a snapshot before calling user code. The handler can replace itself.
typedef int (__cdecl *NewHandler)(size_t);
static NewHandler new_handler;

CRT NewHandler _set_new_handler(NewHandler handler) {
    return __atomic_exchange_n(&new_handler, handler, __ATOMIC_ACQ_REL);
}

CRT NewHandler _query_new_handler(void) {
    return __atomic_load_n(&new_handler, __ATOMIC_ACQUIRE);
}

CRT int _callnewh(size_t size) {
    NewHandler handler = _query_new_handler();
    return handler && handler(size);
}
