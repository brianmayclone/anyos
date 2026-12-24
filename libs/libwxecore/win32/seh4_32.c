// SPDX-License-Identifier: MIT
// MSVC x86 SEH4: the frame of SEH3 with a scope table that is XORed with the
// security cookie of the module and names the cookies to check.
#include "exception32.h"

__declspec(noreturn) void __stdcall ExitProcess(u32);
enum { NONE = -2 };
typedef struct {
    int parent;
    int (__cdecl *filter)(Pointers *);
    void (__cdecl *body)(void);
} Scope;
typedef struct {
    int cookie, cookie_base, frame_cookie, frame_cookie_base;
    Scope scopes[];
} Table;
typedef struct {
    Frame registration;
    u32 table;
    int level;
    u32 saved_ebp;
} Seh4Frame;
_Static_assert(offsetof(Seh4Frame, saved_ebp) == 16 && sizeof(Scope) == 12 && offsetof(Table, scopes) == 16, "SEH4 ABI");
typedef void(__fastcall *Check)(u32);

// The check ends the process if the stack was overwritten.
static void check_cookies(const Table *t, u32 base, Check check) {
    if (t->cookie != NONE) check(DWORD(base + t->cookie) ^ (base + t->cookie_base));
    check(DWORD(base + t->frame_cookie) ^ (base + t->frame_cookie_base));
}
static const Scope *scope(const Table *t, int level) {
    // Each enclosing scope precedes its children, so no walk is endless.
    if (level < 0 || (u32)level >= (UINT32_MAX - U(t->scopes)) / sizeof(Scope)) ExitProcess(0xc0000029);
    const Scope *s = t->scopes + level;
    if (s->parent < NONE || s->parent == -1 || s->parent >= level || !s->body) ExitProcess(0xc0000029);
    return s;
}
static void unwind(Seh4Frame *frame, const Table *t, int stop) {
    while (frame->level != stop) {
        const Scope *s = scope(t, frame->level);
        // Before the cleanup, which may raise an exception of its own
        frame->level = s->parent;
        if (!s->filter) wxe_seh_call(U(s->body), U(&frame->saved_ebp), NULL);
    }
}

CRT int __cdecl _except_handler4_common(const u32 *cookie, Check check, Record *record, Frame *registration,
                                        Context *context, void *dispatcher) {
    __asm__ volatile("cld" : : : "cc");
    (void)dispatcher;
    Seh4Frame *frame = (Seh4Frame *)registration;
    const Table *t = PTR(frame->table ^ *cookie);
    u32 base = U(&frame->saved_ebp);
    check_cookies(t, base, check);
    if (record->flags & (2 | 4)) {
        if (frame->level != NONE) {
            unwind(frame, t, NONE);
            check_cookies(t, base, check);
        }
        return 1;
    }
    Pointers info = {record, context};
    DWORD(U(frame) - 4) = U(&info);
    int filtered = 0;
    for (int level = frame->level; level != NONE;) {
        const Scope *s = scope(t, level);
        if (s->filter) {
            int result = wxe_seh_call(U(s->filter), base, &info);
            filtered = 1;
            if (result < 0) {
                check_cookies(t, base, check);
                return 0; // ExceptionContinueExecution
            }
            if (result > 0) {
                // Its own unwind record keeps the exception for the handler.
                RtlUnwind(frame, NULL, NULL, 0);
                unwind(frame, t, level);
                frame->level = s->parent;
                check_cookies(t, base, check);
                wxe_seh_call(U(s->body), base, NULL);
                ExitProcess(0xc0000026); // __except never comes back
            }
        }
        level = s->parent;
    }
    if (filtered) check_cookies(t, base, check);
    return 1; // ExceptionContinueSearch
}
