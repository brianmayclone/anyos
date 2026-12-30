// SPDX-License-Identifier: MIT
// Build with build-legacy-crt32.sh and run via wxe run.
#include <stdarg.h>
typedef int (*Callback)(void);
#define IMPORT __declspec(dllimport)
IMPORT void __stdcall ExitProcess(unsigned);
IMPORT Callback __dllonexit(Callback, Callback **, Callback **);
IMPORT Callback _onexit(Callback);
IMPORT void _cexit(void);
IMPORT void free(void *);
IMPORT int sprintf(char *, const char *, ...);
IMPORT int _vsnprintf(char *, unsigned, const char *, va_list);
IMPORT int _fmode, _commode, *__p__fmode(void), *__p__commode(void);
IMPORT char **__initenv;
IMPORT unsigned short **__winitenv, *_wcmdln;
IMPORT void __set_app_type(int);
IMPORT int __getmainargs(int *, char ***, char ***, int, const int *);
IMPORT int __wgetmainargs(int *, unsigned short ***, unsigned short ***, int, const int *);
static unsigned order;
static int one(void) { return order = order * 10 + 1; }
static int two(void) { return order = order * 10 + 2; }
static int exact(char *dst, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int n = _vsnprintf(dst, 3, fmt, ap);
    va_end(ap);
    return n;
}
static unsigned test(void) {
    Callback *first = 0, *last = 0;
    if (__dllonexit(0, &first, &last) || __dllonexit(one, 0, &last))
        return 1;
    if (__dllonexit(one, &first, &last) != one || __dllonexit(two, &first, &last) != two ||
        last != first + 2 || _onexit(one) != one)
        return 2;
    while (last != first)
        (*--last)();
    free(first);
    if (order != 21)
        return 3;
    _cexit();
    if (order != 211)
        return 4;
    char buf[12];
    if (sprintf(buf, "%04d", 71) != 4 || buf[0] != '0' || buf[2] != '7' || buf[3] != '1' || buf[4])
        return 5;
    if (exact(buf, "%s", "abc") != 3 || buf[2] != 'c' || buf[3] != '1')
        return 6;
    // The start code of old programs writes both variables directly.
    _fmode = 0x8000;
    _commode = 0x4000;
    if (&_fmode != __p__fmode() || &_commode != __p__commode() || *__p__fmode() != 0x8000)
        return 7;
    int argc = 0;
    char **argv = 0, **env = 0;
    unsigned short **wargv = 0, **wenv = 0;
    __set_app_type(1);
    __getmainargs(&argc, &argv, &env, 0, 0);
    if (__initenv != env) return 11;
    __initenv = env;
    if (argc != 1 || !argv || !argv[0] || !env || __initenv != env) return 8;
    argc = 0;
    __wgetmainargs(&argc, &wargv, &wenv, 0, 0);
    __winitenv = wenv;
    if (argc != 1 || !wargv || wargv[0][0] != (unsigned char)argv[0][0] || !wenv || __winitenv != wenv) return 9;
    if (!_wcmdln || !_wcmdln[0]) return 10;
    return 0;
}
void mainCRTStartup(void) { ExitProcess(test()); }
