// SPDX-License-Identifier: MIT
// Win64 legacy CRT entry points used by MinGW-built graphics providers.
static int compare_scaled(void *order, const void *left, const void *right) {
    return *(int *)order * (*(const int *)left - *(const int *)right);
}

static int descending(const void *key, const void *item) {
    return *(const int *)item - *(const int *)key;
}

static __declspec(noinline) void jump_nested(void (*restore)(void *, int), void *buf, int code) {
    restore(buf, code);
}

static int test_legacy_msvcrt(HANDLE lib) {
    int (*save)(void *, void *) = GetProcAddress(lib, "_setjmp");
    void (*restore)(void *, int) = GetProcAddress(lib, "longjmp");
    if (!save || !restore) return 0;
    __declspec(align(16)) uintptr_t env[33];
    env[32] = 123;
    volatile int step = 0;
    int result = save(env, env);
    if (!step && !result) {
        step = 1;
        jump_nested(restore, env, 0);
        return 0;
    }
    if (step == 1 && result == 1) {
        step = 2;
        restore(env, -7);
        return 0;
    }
    if (step != 2 || result != -7 || env[0] != (uintptr_t)env || env[32] != 123) return 0;
    void *(*resize)(void *, size_t, size_t) = GetProcAddress(lib, "_aligned_realloc");
    void (*sort)(void *, size_t, size_t, int (*)(void *, const void *, const void *), void *) =
        GetProcAddress(lib, "qsort_s");
    int (*measure)(const char *, const uintptr_t *) = GetProcAddress(lib, "_vscprintf");
    int (*render)(char *, size_t, const char *, const uintptr_t *) = GetProcAddress(lib, "_vsnprintf");
    size_t (*span)(const char *, const char *) = GetProcAddress(lib, "strspn");
    if (!resize || !sort || !measure || !render || !span || span("++ok", "+") != 2)
        return 0;
    unsigned char *p = resize(NULL, 17, 16);
    if (!p) return 0;
    p[0] = 45;
    p[16] = 89;
    if (resize(p, SIZE_MAX, 16)) return 0;
    p = resize(p, 1031, 128);
    if (!p || ((uintptr_t)p & 127) || p[0] != 45 || p[16] != 89) return 0;
    p = resize(p, 7, 32);
    if (!p || ((uintptr_t)p & 31) || p[0] != 45 || resize(p, 0, 32)) return 0;
    int values[] = {2, 1, 3, 2}, order = -1;
    sort(values, 4, sizeof(int), compare_scaled, &order);
    if (values[0] != 3 || values[1] != 2 || values[2] != 2 || values[3] != 1) return 0;
    void *(*find)(const void *, const void *, size_t, size_t, int (*)(const void *, const void *)) =
        GetProcAddress(lib, "bsearch");
    int missing = 4;
    if (!find || find(&values[3], values, 4, sizeof(int), descending) != &values[3] ||
        find(&missing, values, 4, sizeof(int), descending)) return 0;
    const uintptr_t args[] = {(uintptr_t)"GL", 13};
    char buf[6] = {'?', '?', '?', '?', '?', '!'};
    int (*print)(char *, size_t, const char *, ...) = GetProcAddress(lib, "_snprintf");
    if (!print || print(buf, 5, "%s:%d", "DX", 11) != 5 || buf[0] != 'D' || buf[1] != 'X' ||
        buf[2] != ':' || buf[3] != '1' || buf[4] != '1' || buf[5] != '!' ||
        print(buf, 3, "%s:%d", "DX", 11) != -1 || buf[3] != '1') return 0;
    return measure("%s:%d", args) == 5 && render(buf, 5, "%s:%d", args) == 5 &&
           buf[0] == 'G' && buf[1] == 'L' && buf[2] == ':' && buf[3] == '1' &&
           buf[4] == '3' && buf[5] == '!' && render(buf, 4, "%s:%d", args) == -1;
}
