// SPDX-License-Identifier: MIT
// Recent texts of a program, for both widths. The window host draws the masks;
// a program that writes the same labels in every frame asks only once.
#include <stddef.h>
#include <stdint.h>
#if defined(_M_IX86) || defined(WXE_HOST_TEST)
void *malloc(size_t);
void free(void *);
#else
__declspec(dllimport) void *malloc(size_t);
__declspec(dllimport) void free(void *);
#endif
int wxe_text_host(uintptr_t surface, const uint16_t *, int, void *request);

// The host uses a fixed typeface. Match every request field and the counted
// UTF-16 input. Never hold a bucket across a host request or keep pointers of
// the caller. Four entries for colliding requests, replaced in turn.
enum { WAYS = 4, MASKS = 64, EXTENTS = 128, TEXT = 64, MASK_BYTES = 32768 };
typedef struct {
    uintptr_t surface;
    unsigned count, args[6], result[3];
    uint16_t text[TEXT];
    uint8_t *mask;
    size_t room;
} Entry;
typedef struct {
    uint8_t busy, next;
    Entry entries[WAYS];
} Bucket;
static Bucket extents[EXTENTS], masks[MASKS];

static int take(Bucket *b) { return !__atomic_test_and_set(&b->busy, __ATOMIC_ACQUIRE); }
static void leave(Bucket *b) { __atomic_clear(&b->busy, __ATOMIC_RELEASE); }

// data: args[6], the address of the mask, result[3]; see gdi_text.h.
int wxe_text_cached(uintptr_t surface, const uint16_t *s, int n, void *data, int *hit) {
    unsigned args[6];
    uintptr_t to;
    __builtin_memcpy(args, data, sizeof args);
    __builtin_memcpy(&to, (uint8_t *)data + sizeof args, sizeof to);
    uint8_t *reply = (uint8_t *)data + sizeof args + sizeof to;
    const uint64_t bytes = (uint64_t)args[2] * args[5];
    if (n < 1 || n > TEXT || args[4] || ((args[0] & 0x400) ? args[5] != 0 : !bytes || !to || bytes > MASK_BYTES))
        return wxe_text_host(surface, s, n, data);
    uint16_t text[TEXT];
    unsigned hash = (unsigned)surface;
    for (int i = 0; i < 6; ++i) hash = hash * 31 + args[i];
    for (int i = 0; i < n; ++i) hash = hash * 31 + (text[i] = s[i]);
    hash ^= hash >> 16;
    Bucket *b = bytes ? &masks[hash % MASKS] : &extents[hash % EXTENTS];
    if (take(b)) {
        for (unsigned way = 0; way < WAYS; ++way) {
            Entry *e = &b->entries[way];
            if (e->surface != surface || e->count != (unsigned)n || __builtin_memcmp(e->args, args, sizeof args) ||
                __builtin_memcmp(e->text, text, n * sizeof *text)) continue;
            __builtin_memcpy(reply, e->result, sizeof e->result);
            if (bytes) __builtin_memcpy((void *)to, e->mask, bytes);
            leave(b);
            *hit = 1;
            return 1;
        }
        leave(b);
    }
    if (!wxe_text_host(surface, text, n, data)) return 0;
    if (!take(b)) return 1;
    Entry *e = &b->entries[b->next];
    b->next = (b->next + 1) % WAYS;
    e->count = 0; // matches nothing until it is complete
    if (bytes > e->room) {
        free(e->mask);
        e->mask = malloc(bytes);
        e->room = e->mask ? bytes : 0;
    }
    if (bytes <= e->room) {
        e->surface = surface;
        __builtin_memcpy(e->args, args, sizeof args);
        __builtin_memcpy(e->text, text, n * sizeof *text);
        __builtin_memcpy(e->result, reply, sizeof e->result);
        if (bytes) __builtin_memcpy(e->mask, (void *)to, bytes);
        e->count = n;
    }
    leave(b);
    return 1;
}
