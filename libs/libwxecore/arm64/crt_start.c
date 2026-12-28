// SPDX-License-Identifier: MIT
// Process startup for MSVCRT (MinGW) and the Universal CRT. The actual
// mainCRTStartup entry point and the initializer arrays belong to the EXE.
#include <stdint.h>
#include <stddef.h>

typedef uint16_t W;
typedef void (*Init)(void);
typedef int (*Check)(void);
typedef void (*Callback)(void *, unsigned, void *);
#define IMPORT __attribute__((dllimport))
IMPORT uintptr_t GetProcessHeap(void);
IMPORT void *HeapAlloc(uintptr_t, unsigned, size_t);
IMPORT void *HeapReAlloc(uintptr_t, unsigned, void *, size_t);
IMPORT int HeapFree(uintptr_t, unsigned, void *);
IMPORT void EnterCriticalSection(void *);
IMPORT void LeaveCriticalSection(void *);
IMPORT __attribute__((noreturn)) void ExitProcess(unsigned);
IMPORT uintptr_t GetStdHandle(int);
IMPORT unsigned GetFileType(uintptr_t);
int *_errno(void);

#define CRT
#include "../crt_exit.h"

void _c_exit(void) {} // Write-through streams. Do not execute callbacks.
void _Exit(int code) { _exit(code); }
void abort(void) { _exit(3); }
void _amsg_exit(int code) { (void)code; _exit(255); }
int _XcptFilter(unsigned code, void *p) { (void)code; (void)p; return 0; }
int _seh_filter_exe(unsigned code, void *p) { return _XcptFilter(code, p); }
void _fpreset(void) { __asm__ volatile ("msr fpcr, xzr\nmsr fpsr, xzr"); }

void _initterm(Init *start, Init *end) {
    for (; start < end; start++) if (*start) (*start)();
}

int _initterm_e(Check *start, Check *end) {
    for (; start < end; start++) {
        if (!*start) continue;
        int code = (*start)();
        if (code) return code;
    }
    return 0;
}

// The Win64 loader builds both vectors once, including argv[0] and the
// terminating NULL entries for empty environments. Use the same writable
// slots as crt_variable() in kernel/src/task/loader/windows.rs, including
// on worker threads with their own TEB. The PE exports supply import-library
// data symbols for MinGW. WXE resolves these symbols to the process block.
static unsigned char *scratch(void) {
    unsigned char *teb;
    __asm__ volatile ("mov %0, x18" : "=r"(teb));
    return *(unsigned char **)(teb + 0x60) + 0x6000;
}
#define SLOT(offset, type) ((type *)(scratch() + (offset)))
typedef struct { char *ptr; int count, error; char *base; uint64_t rest[3]; } File;
_Static_assert(sizeof(File) == 48, "MSVCRT FILE size");
File _iob[20];
File *__p__iob(void) { return SLOT(0x80, File); }
File *__iob_func(void) { return __p__iob(); }
File *__acrt_iob_func(unsigned i) {
    if (i < 3) return __p__iob() + i;
    *_errno() = 22;
    return NULL;
}
intptr_t _get_osfhandle(int fd) {
    uintptr_t h = (unsigned)fd < 3 ? GetStdHandle(-10 - fd) : (uintptr_t)fd;
    if (fd >= 0 && GetFileType(h)) return (intptr_t)h;
    *_errno() = 9;
    return -1;
}

int _get_stream_buffer_pointers(File *s, char ***base, char ***ptr, int **count) {
    if (!s) return *_errno() = 22;
    if (base) *base = &s->base;
    if (ptr) *ptr = &s->ptr;
    if (count) *count = &s->count;
    return 0;
}

int __argc, _fmode, _commode, __mb_cur_max = 1;
char **__argv, **_environ, **__initenv, *_acmdln;
W **__wargv, **_wenviron, **__winitenv, *_wcmdln;
static int app_type, new_mode;
int *__p__fmode(void) { return SLOT(0x610, int); }
int *__p__commode(void) { return SLOT(0x614, int); }
int *__p___argc(void) { return SLOT(0x08, int); }
char ***__p___argv(void) { return SLOT(0x10, char **); }
W ***__p___wargv(void) { return SLOT(0x18, W **); }
char ***__p__environ(void) { return SLOT(0x820, char **); }
W ***__p__wenviron(void) { return SLOT(0x828, W **); }
char **__p__acmdln(void) { return SLOT(0x620, char *); }
W **__p__wcmdln(void) { return SLOT(0x608, W *); }
char **__p__pgmptr(void) { return *__p___argv(); }
int _get_pgmptr(char **out) {
    if (!out || !__p__pgmptr()) return *_errno() = 22;
    *out = *__p__pgmptr();
    return 0;
}

int _initialize_narrow_environment(void) {
    _environ = *__p__environ();
    return _environ ? 0 : 12;
}
int _initialize_wide_environment(void) {
    _wenviron = *__p__wenviron();
    return _wenviron ? 0 : 12;
}
char **_get_initial_narrow_environment(void) { return *SLOT(0x618, char **); }
W **_get_initial_wide_environment(void) { return *SLOT(0x600, W **); }
int _configure_narrow_argv(int mode) {
    if ((unsigned)mode > 2) return *_errno() = 22;
    return mode && !*__p___argv() ? 12 : 0;
}
int _configure_wide_argv(int mode) {
    if ((unsigned)mode > 2) return *_errno() = 22;
    return mode && !*__p___wargv() ? 12 : 0;
}

static char lower(char c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
char *getenv(const char *name) {
    if (!name || !*name) return NULL;
    for (char **s = *__p__environ(); s && *s; ++s) {
        size_t i = 0;
        while (name[i] && lower(name[i]) == lower((*s)[i])) ++i;
        if (!name[i] && (*s)[i] == '=') return *s + i + 1;
    }
    return NULL;
}

void _set_app_type(int type) { app_type = type; }
void __set_app_type(int type) { _set_app_type(type); }
int _query_app_type(void) { return app_type; }
int _query_new_mode(void) { return new_mode; }
int _set_new_mode(int mode) {
    if ((unsigned)mode > 1) { *_errno() = 22; return -1; }
    int old = new_mode;
    new_mode = mode;
    return old;
}

// The common PE32+ setter keeps its callback private. Share this slot
// between the ARM64 setter and _callnewh, including calls from other threads.
typedef int (*NewHandler)(size_t);
static NewHandler new_handler;

NewHandler _set_new_handler(NewHandler next) {
    return __atomic_exchange_n(&new_handler, next, __ATOMIC_ACQ_REL);
}

int _callnewh(size_t size) {
    NewHandler handler = __atomic_load_n(&new_handler, __ATOMIC_ACQUIRE);
    return handler && handler(size);
}

// Use the same Unicode case table as the shared bounded comparison.
int _wcsnicmp(const W *, const W *, size_t);
int _wcsicmp(const W *a, const W *b) {
    return _wcsnicmp(a, b, SIZE_MAX);
}

// WXE preserves unexpanded words for both CRTs, as for PE32.
int __getmainargs(int *argc, char ***args, char ***env, int wildcards, const int *start) {
    (void)wildcards;
    if (!argc || !args || !env) return *_errno() = 22;
    int code = _initialize_narrow_environment();
    if (code) return code;
    *argc = *__p___argc();
    *args = *__p___argv();
    *env = _environ;
    if (start) _set_new_mode(*start);
    return 0;
}
int __wgetmainargs(int *argc, W ***args, W ***env, int wildcards, const int *start) {
    (void)wildcards;
    if (!argc || !args || !env) return *_errno() = 22;
    int code = _initialize_wide_environment();
    if (code) return code;
    *argc = *__p___argc();
    *args = *__p___wargv();
    *env = _wenviron;
    if (start) _set_new_mode(*start);
    return 0;
}

// An API-set terminate import can occur without a linked vcruntime.
// Avoid a circular import while honoring its per-thread handler if loaded.
IMPORT uintptr_t GetModuleHandleA(const char *);
IMPORT void (*GetProcAddress(uintptr_t, const char *))(void);
__attribute__((noreturn)) void terminate(void) {
    uintptr_t module = GetModuleHandleA("vcruntime140.dll");
    Init fn = module ? GetProcAddress(module, "terminate") : NULL;
    if (fn) fn();
    ExitProcess(0x40000015u);
}
