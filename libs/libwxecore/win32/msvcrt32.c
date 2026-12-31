// SPDX-License-Identifier: MIT
// Names of the old msvcrt.dll that the Universal CRT no longer has, for PE32.
#include "runtime.h"
void _set_app_type(int);
int _itow_s(int, u16 *, size_t, int);
int _configure_narrow_argv(int);
int _initialize_narrow_environment(void);
int _set_new_mode(int);
int *__p___argc(void);
char ***__p___argv(void);
char ***__p__environ(void);
int _configure_wide_argv(int);
int _initialize_wide_environment(void);
u16 ***__p___wargv(void);
u16 ***__p__wenviron(void);
u16 **_get_initial_wide_environment(void);
char *__stdcall GetCommandLineA(void);
u16 *__stdcall GetCommandLineW(void);
int __stdcall SetEnvironmentVariableA(const char *, const char *);
int *_errno(void);
void *malloc(size_t);
void free(void *);

// The start code of every program calls __set_app_type before anything else.
// It fills the command line that WinMain programs read as a variable.
CRT char *_acmdln;
CRT u16 *_wcmdln;
// Some programs also store the environment here themselves.
CRT char **__initenv;
CRT u16 **__winitenv;
CRT char **__p__acmdln(void) { return &_acmdln; }
CRT void __set_app_type(int type) {
    _acmdln = GetCommandLineA();
    _wcmdln = GetCommandLineW();
    _set_app_type(type);
}
CRT int __getmainargs(int *argc, char ***argv, char ***env, int wildcards, const int *start) {
    (void)wildcards; // arguments are never expanded, as in the Universal CRT here
    _configure_narrow_argv(1);
    _initialize_narrow_environment();
    *argc = *__p___argc();
    *argv = *__p___argv();
    *env = __initenv = *__p__environ();
    if (start) _set_new_mode(*start);
    return 0;
}
CRT int __wgetmainargs(int *argc, u16 ***argv, u16 ***env, int wildcards, const int *start) {
    (void)wildcards;
    _configure_wide_argv(1);
    _initialize_wide_environment();
    *argc = *__p___argc();
    *argv = *__p___wargv();
    *env = __winitenv = *__p__wenviron();
    if (start) _set_new_mode(*start);
    return 0;
}
CRT u16 ***__p___winitenv(void) {
    if (!__winitenv) __winitenv = _get_initial_wide_environment();
    return &__winitenv;
}
// The Windows code page 1252 has no characters of two bytes.
CRT int _ismbblead(unsigned c) { return (void)c, 0; }
// 33 characters hold every number in every base.
CRT u16 *_itow(int value, u16 *out, int base) {
    _itow_s(value, out, 33, base);
    return out;
}
CRT const u16 *wcsstr(const u16 *text, const u16 *part) {
    for (;; ++text) {
        size_t n = 0;
        while (part[n] && part[n] == text[n]) ++n;
        if (!part[n]) return text;
        if (!*text) return NULL;
    }
}
CRT int __lconv_init(void) { return 0; } // localeconv needs no preparation
CRT u32 *__doserrno(void) { return &SYSTEM_ERRNO; }

// Old programs and libraries look into the table of open files for the kind of
// a handle. All handles are binary files here, as in msvcrt64.c.
typedef struct {
    int handle;
    char state, peeked;
    int locked;
    u32 lock[6];
    char kind, line_ends[2];
} OpenFile;
_Static_assert(sizeof(OpenFile) == 40, "ioinfo of msvcrt.dll");
enum { FILES = 32, TABLES = 64 };
static OpenFile binary[FILES];
CRT OpenFile *__pioinfo[TABLES] = {[0 ... TABLES - 1] = binary};

// "NAME=text" sets a variable, "NAME=" removes it.
CRT int _putenv(const char *text) {
    size_t at = 0, end;
    while (text && text[at] && text[at] != '=') ++at;
    if (!text || !at || !text[at]) return *_errno() = 22, -1;
    for (end = at; text[end];) ++end;
    char *name = malloc(end + 1);
    if (!name) return *_errno() = 12, -1;
    __builtin_memcpy(name, text, end + 1);
    name[at] = 0;
    // Removing a variable that does not exist is no failure.
    const int ok = SetEnvironmentVariableA(name, at + 1 < end ? name + at + 1 : NULL) || at + 1 == end;
    free(name);
    return ok ? 0 : (*_errno() = 22, -1);
}
