/*
 * Copyright (c) 2024-2026 Christian Moeller
 * SPDX-License-Identifier: MIT
 *
 * libc64 — x86_64 C runtime startup.
 * Called from crt0.S _start. Parses args from kernel and calls main(argc, argv).
 */

#include <sys/syscall.h>

extern long _syscall(long num, long a1, long a2, long a3, long a4, long a5);
extern int main(int argc, char **argv);
extern void exit(int status);
extern void __init_environ(void);

/* .init_array constructors — linker script provides these symbols */
typedef void (*init_func)(void);
extern init_func __init_array_start[];
extern init_func __init_array_end[];
#define MAX_ARGS    512
#define ARG_BUF_SIZE 4096

void __libc_start_main(void) {
    static char arg_buf[ARG_BUF_SIZE];
    static char *argv[MAX_ARGS + 1];
    int argc = 0;

    /* Get the raw args string from the kernel */
    long len = _syscall(SYS_GETARGS, (long)arg_buf, ARG_BUF_SIZE - 1, 0, 0, 0);
    if (len < 0) len = 0;
    arg_buf[len] = '\0';

    /* Split at blanks. Quotes and backslashes keep an argument together,
       with the same rules as anyos_std::args::tokenize. */
    char *p = arg_buf, *out = arg_buf;
    while (argc < MAX_ARGS) {
        while (*p == ' ' || *p == '\t') p++;
        if (*p == '\0') break;
        argv[argc++] = out;
        char quote = 0;
        for (; *p != '\0' && (quote || (*p != ' ' && *p != '\t')); p++) {
            if (quote ? *p == quote : (*p == '"' || *p == '\'')) {
                quote = quote ? 0 : *p;
                continue;
            }
            if (*p == '\\' && quote != '\'' && p[1] != '\0'
                && (!quote || p[1] == '"' || p[1] == '\\')) p++;
            *out++ = *p;
        }
        /* The end of the text must be seen before it is overwritten. */
        if (*p != '\0') p++;
        *out++ = '\0';
    }

    argv[argc] = (char *)0;

    /* Populate environ from kernel env store */
    __init_environ();

    /* Run .init_array constructors */
    for (init_func *fn = __init_array_start; fn < __init_array_end; fn++) {
        if (*fn) (*fn)();
    }

    int ret = main(argc, argv);
    exit(ret);
}
