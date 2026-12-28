// SPDX-License-Identifier: MIT
// PE32+ CRT: characters that arrive byte by byte. The state keeps the bytes of
// a UTF-8 character that is not complete yet.
#include "dispatcher.h"
#define CRT __declspec(dllexport)
DISPATCH_IMPORT int *_errno(void);
DISPATCH_IMPORT int ___mb_cur_max_func(void);
typedef struct { u32 value; uint16_t left, width; } State; // mbstate_t

CRT size_t mbrtowc(uint16_t *out, const char *text, size_t limit, State *state) {
    static State own; // one for the program, as documented
    State *s = state ? state : &own;
    if (!text) { // back to the start, which only fits between two characters
        const int inside = s->left;
        *s = (State){0};
        if (!inside) return 0;
        *_errno() = 42; // EILSEQ
        return (size_t)-1;
    }
    for (size_t used = 0; used < limit;) {
        const uint8_t c = (uint8_t)text[used++];
        if (!s->left) {
            if (c < 128 || ___mb_cur_max_func() == 1) {
                if (out) *out = c;
                return c ? used : 0;
            }
            if (c < 0xc2 || c > 0xf4) goto invalid;
            s->width = c < 0xe0 ? 2 : c < 0xf0 ? 3 : 4;
            s->left = s->width - 1;
            s->value = c & (0x7fu >> s->width);
            continue;
        }
        if ((c & 0xc0) != 0x80) goto invalid;
        s->value = s->value << 6 | (c & 63);
        if (--s->left) continue;
        const u32 value = s->value, width = s->width;
        *s = (State){0};
        if ((width == 3 && value < 0x800) || (width == 4 && value < 0x10000) || value > 0x10ffff ||
            (value >= 0xd800 && value < 0xe000)) goto invalid;
        // One wchar_t holds no character beyond the first 65536.
        if (out) *out = (uint16_t)(value > 0xffff ? 0xfffd : value);
        return used;
    }
    return (size_t)-2;
invalid:
    *s = (State){0};
    *_errno() = 42;
    return (size_t)-1;
}
CRT size_t mbrlen(const char *text, size_t limit, State *state) {
    static State own; // one for the program, as documented
    return mbrtowc(0, text, limit, state ? state : &own);
}
CRT int mblen(const char *text, size_t limit) {
    if (!text) return 0; // no states between characters
    State fresh = {0};
    const size_t n = mbrtowc(0, text, limit, &fresh);
    return n >= (size_t)-2 ? -1 : (int)n;
}
// Without room for the result only counts, and leaves *text alone.
CRT size_t mbsrtowcs(uint16_t *out, const char **text, size_t room, State *state) {
    static State own;
    State *s = state ? state : &own;
    const char *at = *text;
    for (size_t n = 0;; ++n) {
        if (out && n == room) return *text = at, n;
        uint16_t c;
        const size_t used = mbrtowc(&c, at, 5, s);
        if (used >= (size_t)-2) {
            if (out) *text = at;
            return (size_t)-1;
        }
        if (out) out[n] = c;
        if (!used) {
            if (out) *text = 0;
            return n;
        }
        at += used;
    }
}
