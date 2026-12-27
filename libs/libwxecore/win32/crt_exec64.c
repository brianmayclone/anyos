// SPDX-License-Identifier: MIT
// PE32+ CRT: starting programs with text of the ANSI code page.
#include "dispatcher.h"
#define CRT __declspec(dllexport)
DISPATCH_IMPORT int *_errno(void);
DISPATCH_IMPORT void *calloc(size_t, size_t);
DISPATCH_IMPORT void *malloc(size_t);
DISPATCH_IMPORT void free(void *);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, uint16_t *, int);
DISPATCH_IMPORT u32 SearchPathW(const uint16_t *, const uint16_t *, const uint16_t *, u32, uint16_t *, uint16_t **);
intptr_t _wspawnve(int mode, const uint16_t *path, const uint16_t *const *args, const uint16_t *const *env);
enum { OVERLAY = 2 };

static uint16_t *widened(const char *text) {
    const int n = MultiByteToWideChar(0, 0, text, -1, 0, 0);
    uint16_t *out = n > 0 ? malloc((size_t)n * 2) : 0;
    if (out) MultiByteToWideChar(0, 0, text, -1, out, n);
    return out;
}
static intptr_t start(int mode, const char *path, const char *const *args, int search) {
    if (!path || !*path || !args || !args[0]) {
        *_errno() = 22;
        return -1;
    }
    size_t n = 0;
    while (args[n]) ++n;
    intptr_t result = -1;
    uint16_t found[1024], *file = widened(path), **list = calloc(n + 1, sizeof *list);
    int ready = file && list;
    for (size_t i = 0; ready && i < n; ++i) ready = (list[i] = widened(args[i])) != 0;
    if (!ready) *_errno() = 12;
    else {
        for (const char *p = path; *p; ++p)
            if (*p == '/' || *p == '\\' || *p == ':') search = 0;
        const u32 length = search ? SearchPathW(0, file, L".exe", 1024, found, 0) : 0;
        result = _wspawnve(mode, length && length < 1024 ? found : file, (const uint16_t *const *)list, 0);
    }
    for (size_t i = 0; list && i < n; ++i) free(list[i]);
    free(list);
    free(file);
    return result;
}
CRT intptr_t _spawnv(int mode, const char *path, const char *const *args) { return start(mode, path, args, 0); }
CRT intptr_t _spawnvp(int mode, const char *path, const char *const *args) { return start(mode, path, args, 1); }
CRT intptr_t _execv(const char *path, const char *const *args) { return start(OVERLAY, path, args, 0); }
CRT intptr_t _execvp(const char *path, const char *const *args) { return start(OVERLAY, path, args, 1); }

static intptr_t listed(const char *path, const char *first, __builtin_va_list more, int search) {
    __builtin_va_list count;
    __builtin_va_copy(count, more);
    size_t n = first != 0;
    while (first && __builtin_va_arg(count, const char *)) ++n;
    __builtin_va_end(count);
    const char **args = calloc(n + 1, sizeof *args);
    if (!args) {
        *_errno() = 12;
        return -1;
    }
    args[0] = first;
    for (size_t i = 1; i < n; ++i) args[i] = __builtin_va_arg(more, const char *);
    const intptr_t result = start(OVERLAY, path, args, search);
    free(args);
    return result;
}
CRT intptr_t _execl(const char *path, const char *first, ...) {
    __builtin_va_list more;
    __builtin_va_start(more, first);
    const intptr_t result = listed(path, first, more, 0);
    __builtin_va_end(more);
    return result;
}
CRT intptr_t _execlp(const char *path, const char *first, ...) {
    __builtin_va_list more;
    __builtin_va_start(more, first);
    const intptr_t result = listed(path, first, more, 1);
    __builtin_va_end(more);
    return result;
}
