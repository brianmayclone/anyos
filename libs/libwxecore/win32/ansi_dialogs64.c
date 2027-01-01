// SPDX-License-Identifier: MIT
// GetOpenFileNameA and GetSaveFileNameA for PE32+ over the wide forms. The
// 32-bit ones are in ansi32.c.
#include "dispatcher.h"
#include <stddef.h>
void *malloc(size_t);
void free(void *);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

typedef struct {
    u32 size;
    uintptr_t owner, instance;
    void *filters, *custom;
    u32 custom_capacity, index;
    void *file;
    u32 capacity;
    void *title;
    u32 title_capacity;
    const void *folder, *caption;
    u32 flags;
    u16 offset, extension_offset;
    const void *extension;
    uintptr_t data, hook, template_name, reserved;
    u32 reserved_flags, flags_ex;
} OpenName;
_Static_assert(sizeof(OpenName) == 152 && offsetof(OpenName, file) == 48 && offsetof(OpenName, flags) == 96, "OPENFILENAME");
DISPATCH_IMPORT int GetOpenFileNameW(OpenName *);
DISPATCH_IMPORT int GetSaveFileNameW(OpenName *);
enum { MULTIPLE = 0x200, ENABLE_HOOK = 0x20, OLD_SIZE = offsetof(OpenName, reserved) };

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
// COUNT is -1 for a text up to its zero. NULL stays NULL, *OK is cleared on
// failure. The result is from malloc.
static u16 *wide(const char *s, int count, int *ok) {
    int units = s ? MultiByteToWideChar(0, 0, s, count, NULL, 0) : 0;
    u16 *out = units > 0 ? malloc((size_t)units * sizeof *out) : NULL;
    if (out) MultiByteToWideChar(0, 0, s, count, out, units);
    else if (s) *ok = 0;
    return out;
}
// The length of a list of texts with its empty one at the end.
static int list_length(const char *s) {
    int n = 0;
    while (s && s[n])
        while (s[n++]) {}
    return n + 1;
}
static void give_back(OpenName *n, const OpenName *w) {
    const char *file = n->file;
    u32 name = 0, dot = 0, i = 0;
    for (; file[i]; ++i) {
        if (file[i] == '\\') name = i + 1, dot = 0;
        if (file[i] == '.') dot = i + 1;
    }
    // With several names, the first text is only the folder.
    if (n->flags & MULTIPLE && i + 1 < n->capacity && file[i + 1]) name = i + 1, dot = 0;
    n->index = w->index;
    n->flags = w->flags | (n->flags & ENABLE_HOOK);
    n->offset = (u16)name;
    n->extension_offset = (u16)dot;
    char *title = n->title;
    if (!title || !n->title_capacity) return;
    for (i = 0; file[name + i] && i + 1 < n->title_capacity; ++i) title[i] = file[name + i];
    title[i] = 0;
}
static int choose(OpenName *n, int (*dialog)(OpenName *)) {
    if (!n || (n->size != sizeof *n && n->size != OLD_SIZE)) return dialog(n); // it reports the error
    if (!n->file || !n->capacity || n->capacity > 65536) return fail(87);
    OpenName w = {0};
    __builtin_memcpy(&w, n, n->size);
    int ok = 1, chosen = 0;
    u16 *filters = wide(n->filters, list_length(n->filters), &ok), *folder = wide(n->folder, -1, &ok);
    u16 *caption = wide(n->caption, -1, &ok), *extension = wide(n->extension, -1, &ok);
    u16 *file = malloc(n->capacity * sizeof *file);
    w.flags &= ~(u32)ENABLE_HOOK; // the procedure expects the narrow form
    w.custom = w.title = NULL;
    w.custom_capacity = w.title_capacity = 0;
    w.filters = filters, w.folder = folder, w.caption = caption, w.extension = extension, w.file = file;
    if (!ok || !file) {
        fail(8);
    } else if (!MultiByteToWideChar(0, 0, n->file, -1, file, (int)n->capacity)) {
        fail(87);
    } else if (dialog(&w)) {
        u32 units = 0;
        int several = (n->flags & MULTIPLE) != 0; // they end with an empty one
        do {
            while (units < n->capacity && file[units++]) {}
        } while (several && units < n->capacity && file[units]);
        if (several && units < n->capacity) ++units;
        chosen = WideCharToMultiByte(0, 0, file, (int)units, n->file, (int)n->capacity, NULL, NULL) > 0;
        if (chosen) give_back(n, &w);
    }
    free(filters), free(folder), free(caption), free(extension), free(file);
    return chosen;
}
int WIN(GetOpenFileNameA, 4) GetOpenFileNameA(OpenName *n) { return choose(n, GetOpenFileNameW); }
int WIN(GetSaveFileNameA, 4) GetSaveFileNameA(OpenName *n) { return choose(n, GetSaveFileNameW); }
