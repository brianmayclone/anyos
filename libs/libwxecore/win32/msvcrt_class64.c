// SPDX-License-Identifier: MIT
// The class std::exception of the old msvcrt.dll in 64 bit, and what else the
// debugging libraries of Microsoft import from it.
#include "dispatcher.h"
#define CRT __declspec(dllexport)
DISPATCH_IMPORT void *malloc(size_t);
DISPATCH_IMPORT void free(void *);
char *_ctime64(const int64_t *);

typedef struct {
    const void *const *table;
    struct Text { const char *what; uint8_t owns; } text;
} Exception;
void __std_exception_copy(const struct Text *, struct Text *);
void __std_exception_destroy(struct Text *);

CRT void exception_end(Exception *) __asm__("??1exception@@UEAA@XZ");
void exception_end(Exception *self) { __std_exception_destroy(&self->text); }
CRT const char *exception_what(const Exception *) __asm__("?what@exception@@UEBAPEBDXZ");
const char *exception_what(const Exception *self) { return self->text.what ? self->text.what : "Unknown exception"; }
static void *exception_delete(Exception *self, u32 flags) {
    exception_end(self);
    if (flags & 1) free(self);
    return self;
}
static const void *const exception_table[] = {(const void *)exception_delete, (const void *)exception_what};

static Exception *begin(Exception *self, const char *what, int owns) {
    const struct Text from = {what, (uint8_t)owns};
    self->table = exception_table;
    __std_exception_copy(&from, &self->text);
    return self;
}
CRT Exception *exception_new(Exception *) __asm__("??0exception@@QEAA@XZ");
Exception *exception_new(Exception *self) { return begin(self, NULL, 0); }
// This one copies the text, the one with a number keeps the pointer.
CRT Exception *exception_text(Exception *, const char *const *) __asm__("??0exception@@QEAA@AEBQEBD@Z");
Exception *exception_text(Exception *self, const char *const *what) { return begin(self, *what, 1); }
CRT Exception *exception_kept(Exception *, const char *const *, int) __asm__("??0exception@@QEAA@AEBQEBDH@Z");
Exception *exception_kept(Exception *self, const char *const *what, int unused) { return (void)unused, begin(self, *what, 0); }
CRT Exception *exception_copy(Exception *, const Exception *) __asm__("??0exception@@QEAA@AEBV0@@Z");
Exception *exception_copy(Exception *self, const Exception *from) { return begin(self, from->text.what, from->text.owns); }

// A decorated name stays as it is, as on Windows if it cannot be taken apart
// (dbghelp.h). Without a buffer the caller's allocator gives one.
CRT char *__unDName(char *out, const char *name, int size, void *(*allocate)(size_t), void (*release)(void *), unsigned short flags) {
    (void)release, (void)flags;
    if (!name || (out && size <= 0)) return NULL;
    size_t n = 0;
    while (name[n]) ++n;
    if (out && n >= (size_t)size) n = (size_t)size - 1;
    if (!out && (!allocate || !(out = allocate(n + 1)))) return NULL;
    for (size_t i = 0; i < n; ++i) out[i] = name[i];
    out[n] = 0;
    return out;
}

CRT u16 *_wctime64(const int64_t *t) {
    static u16 wide[26];
    const char *text = _ctime64(t);
    if (!text) return NULL;
    u32 i = 0;
    for (; i < 25 && text[i]; ++i) wide[i] = (uint8_t)text[i];
    wide[i] = 0;
    return wide;
}
