// SPDX-License-Identifier: MIT
// Run with the single argument "alpha".
#include <stdint.h>
#define IMPORT __declspec(dllimport)
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
IMPORT int _configure_narrow_argv(int);
IMPORT int _configure_wide_argv(int);
IMPORT int _initialize_narrow_environment(void);
IMPORT int _initialize_wide_environment(void);
IMPORT char **_get_initial_narrow_environment(void);
IMPORT uint16_t **_get_initial_wide_environment(void);
IMPORT char ***__p__environ(void);
IMPORT uint16_t ***__p__wenviron(void);
IMPORT char ***__p___argv(void);
IMPORT uint16_t ***__p___wargv(void);
IMPORT int *__p___argc(void);
IMPORT int *_errno(void);

void mainCRTStartup(void) {
    if (_configure_narrow_argv(3) != 22 || *_errno() != 22 || _configure_wide_argv(2) != 40)
        ExitProcess(1);
    *__p___argv() = 0;
    *__p___wargv() = 0;
    *__p___argc() = 0;
    if (_configure_narrow_argv(0) || *__p___argv() || _configure_narrow_argv(1) ||
        _configure_wide_argv(1) || *__p___argc() != 2)
        ExitProcess(2);
    char **a = *__p___argv();
    uint16_t **w = *__p___wargv();
    if (!a || !w || !a[1] || !w[1] || a[2] || w[2])
        ExitProcess(3);
    for (unsigned i = 0; i < sizeof("alpha"); i++)
        if (a[1][i] != "alpha"[i] || w[1][i] != (uint16_t)"alpha"[i])
            ExitProcess(4);
    *__p__environ() = 0;
    *__p__wenviron() = 0;
    if (_initialize_narrow_environment() || _initialize_wide_environment() ||
        !*__p__environ() || !*__p__wenviron() ||
        *__p__environ() != _get_initial_narrow_environment() ||
        *__p__wenviron() != _get_initial_wide_environment() ||
        !**__p__environ() || !**__p__wenviron())
        ExitProcess(5);
    ExitProcess(0);
}
