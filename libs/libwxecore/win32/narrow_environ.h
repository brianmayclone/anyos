// SPDX-License-Identifier: MIT
// The list that getenv and _environ show. Setting a variable through the CRT
// changes this list as well as the environment of the process.
#pragma once
char ***__p__environ(void); // process.c
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

static int names_entry(const char *entry, const char *name, size_t length) {
    for (size_t i = 0; i < length; ++i)
        if (upper((u8)entry[i]) != upper((u8)name[i])) return 0;
    return entry[length] == '=';
}
// The caller holds entries_lock. Pointers that getenv gave out stay valid, so
// neither old texts nor old lists are released.
static int note_variable(const u16 *name, const u16 *value) {
    char ***list = __p__environ();
    if (!*list) return 1; // the program uses only wide characters so far
    const int n = WideCharToMultiByte(0, 0, name, -1, 0, 0, 0, 0), v = WideCharToMultiByte(0, 0, value, -1, 0, 0, 0, 0);
    char *text = n > 1 && v > 0 ? malloc((size_t)n + (size_t)v) : 0;
    if (!text) return 0;
    WideCharToMultiByte(0, 0, name, -1, text, n, 0, 0);
    WideCharToMultiByte(0, 0, value, -1, text + n, v, 0, 0);
    text[n - 1] = '=';
    size_t count = 0, at = 0;
    while ((*list)[count]) ++count;
    while (at < count && !names_entry((*list)[at], text, (size_t)n - 1)) ++at;
    if (!*value) {
        free(text);
        for (; at < count; ++at) (*list)[at] = (*list)[at + 1];
    } else if (at < count) __atomic_store_n(*list + at, text, __ATOMIC_RELEASE);
    else {
        char **longer = malloc((count + 2) * sizeof *longer);
        if (!longer) return free(text), 0;
        for (size_t i = 0; i < count; ++i) longer[i] = (*list)[i];
        longer[count] = text;
        longer[count + 1] = 0;
        __atomic_store_n(list, longer, __ATOMIC_RELEASE);
    }
    return 1;
}
