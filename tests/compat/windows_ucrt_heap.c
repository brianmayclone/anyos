// SPDX-License-Identifier: MIT
// Win64 VC runtime libraries and applications use both names for the same heap.
#include <stddef.h>
#include <stdint.h>
#define CRT __declspec(dllimport)
CRT __declspec(noreturn) void __stdcall ExitProcess(unsigned);
CRT void *_calloc_base(size_t, size_t);
CRT void *_malloc_base(size_t);
CRT void *_realloc_base(void *, size_t);
CRT void _free_base(void *);
CRT void *malloc(size_t);
CRT void *realloc(void *, size_t);
CRT void free(void *);

void start(void) {
    unsigned char *p = _calloc_base(13, 17);
    if (!p) ExitProcess(21);
    for (unsigned i = 0; i < 221; ++i) {
        if (p[i]) ExitProcess(22);
        p[i] = (unsigned char)(i + 1);
    }
    p = realloc(p, 5000);
    if (!p) ExitProcess(23);
    for (unsigned i = 0; i < 221; ++i)
        if (p[i] != i + 1) ExitProcess(24);
    _free_base(p);

    p = malloc(32);
    if (!p) ExitProcess(25);
    p[31] = 87;
    p = _realloc_base(p, 8192);
    if (!p || p[31] != 87) ExitProcess(26);
    free(p);
    p = _malloc_base(128);
    if (!p) ExitProcess(27);
    free(p);
    _free_base(NULL);
    if (_calloc_base(SIZE_MAX / 2 + 1, 2)) ExitProcess(28);
    ExitProcess(0);
}
