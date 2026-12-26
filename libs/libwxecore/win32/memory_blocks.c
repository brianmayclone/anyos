// SPDX-License-Identifier: MIT
// The memory functions of the C runtime for PE32. Old programs move whole
// pictures and vertex buffers with them. No function reads outside of its
// blocks. The two that look for the end of a string only read aligned blocks,
// which never cross into another page.
#include <emmintrin.h>
#include <stddef.h>
#include <stdint.h>
#ifndef CRT
#define CRT __declspec(dllexport)
#endif
#define LOAD(p) _mm_loadu_si128((const __m128i *)(p))
#define STORE(p, v) _mm_storeu_si128((__m128i *)(p), v)
typedef unsigned char Byte;
typedef uint32_t __attribute__((aligned(1), may_alias)) Word;
typedef uint16_t __attribute__((aligned(1), may_alias)) Half;
// From this size on the string instructions of the processor are faster.
enum { STRING = 2048 };

// Everything is read before the first write, so the blocks may overlap.
static inline void move_short(Byte *to, const Byte *from, size_t n) {
    if (n >= 32) {
        __m128i a = LOAD(from), b = LOAD(from + 16), c = LOAD(from + n - 32), d = LOAD(from + n - 16);
        STORE(to, a), STORE(to + 16, b), STORE(to + n - 32, c), STORE(to + n - 16, d);
    } else if (n >= 16) {
        __m128i a = LOAD(from), b = LOAD(from + n - 16);
        STORE(to, a), STORE(to + n - 16, b);
    } else if (n >= 8) {
        __m128i a = _mm_loadl_epi64((const __m128i *)from), b = _mm_loadl_epi64((const __m128i *)(from + n - 8));
        _mm_storel_epi64((__m128i *)to, a), _mm_storel_epi64((__m128i *)(to + n - 8), b);
    } else if (n >= 4) {
        uint32_t a = *(const Word *)from, b = *(const Word *)(from + n - 4);
        *(Word *)to = a, *(Word *)(to + n - 4) = b;
    } else if (n) {
        Byte a = from[0], b = from[n / 2], c = from[n - 1];
        to[0] = a, to[n / 2] = b, to[n - 1] = c;
    }
}

CRT void *memmove(void *target, const void *source, size_t n) {
    Byte *to = target;
    const Byte *from = source;
    if (n <= 64) return move_short(to, from, n), target;
    if ((uintptr_t)to - (uintptr_t)from >= n) { // no byte is overwritten before it is read
        if (n >= STRING && (uintptr_t)from - (uintptr_t)to >= 64) {
            __asm__ volatile("rep movsb" : "+D"(to), "+S"(from), "+c"(n) : : "memory");
            return target;
        }
        __m128i last[4];
        for (int i = 0; i < 4; ++i) last[i] = LOAD(from + n - 64 + i * 16);
        Byte *end = to + n - 64;
        for (; to < end; to += 64, from += 64) {
            __m128i a = LOAD(from), b = LOAD(from + 16), c = LOAD(from + 32), d = LOAD(from + 48);
            STORE(to, a), STORE(to + 16, b), STORE(to + 32, c), STORE(to + 48, d);
        }
        for (int i = 0; i < 4; ++i) STORE(end + i * 16, last[i]);
        return target;
    }
    __m128i first[4];
    for (int i = 0; i < 4; ++i) first[i] = LOAD(from + i * 16);
    for (; n > 64; n -= 64) {
        const Byte *p = from + n - 64;
        __m128i a = LOAD(p), b = LOAD(p + 16), c = LOAD(p + 32), d = LOAD(p + 48);
        Byte *q = to + n - 64;
        STORE(q, a), STORE(q + 16, b), STORE(q + 32, c), STORE(q + 48, d);
    }
    for (int i = 0; i < 4; ++i) STORE(to + i * 16, first[i]);
    return target;
}
// Programs that pass overlapping blocks by mistake work with the runtime of
// Windows, which moves them as well.
CRT void *memcpy(void *target, const void *source, size_t n) { return memmove(target, source, n); }

CRT void *memset(void *target, int value, size_t n) {
    Byte *to = target;
    if (n >= STRING) {
        __asm__ volatile("rep stosb" : "+D"(to), "+c"(n) : "a"(value) : "memory");
        return target;
    }
    if (n >= 16) {
        __m128i v = _mm_set1_epi8((char)value);
        Byte *end = to + n - 16;
        for (; to < end; to += 16) STORE(to, v);
        STORE(end, v);
    } else {
        uint32_t v = (Byte)value * 0x01010101u;
        if (n >= 4) {
            for (size_t i = 0; i + 4 < n; i += 4) *(Word *)(to + i) = v;
            *(Word *)(to + n - 4) = v;
        } else if (n) {
            to[0] = to[n / 2] = to[n - 1] = (Byte)value;
        }
    }
    return target;
}

CRT int memcmp(const void *first, const void *second, size_t n) {
    const Byte *a = first, *b = second;
    for (; n >= 16; a += 16, b += 16, n -= 16) {
        unsigned differ = (unsigned)_mm_movemask_epi8(_mm_cmpeq_epi8(LOAD(a), LOAD(b))) ^ 0xffff;
        if (differ) {
            unsigned i = (unsigned)__builtin_ctz(differ);
            return a[i] - b[i];
        }
    }
    for (; n >= 4 && *(const Word *)a == *(const Word *)b; a += 4, b += 4, n -= 4) {}
    for (; n; ++a, ++b, --n)
        if (*a != *b) return *a - *b;
    return 0;
}

CRT void *memchr(const void *block, int c, size_t n) {
    const Byte *p = block;
    __m128i wanted = _mm_set1_epi8((char)c);
    for (; n >= 16; p += 16, n -= 16) {
        unsigned found = (unsigned)_mm_movemask_epi8(_mm_cmpeq_epi8(LOAD(p), wanted));
        if (found) return (void *)(p + __builtin_ctz(found));
    }
    for (; n; ++p, --n)
        if (*p == (Byte)c) return (void *)p;
    return NULL;
}

CRT size_t strlen(const char *s) {
    size_t skip = (uintptr_t)s & 15;
    const __m128i *p = (const __m128i *)(s - skip), none = _mm_setzero_si128();
    unsigned found = (unsigned)_mm_movemask_epi8(_mm_cmpeq_epi8(_mm_load_si128(p), none)) >> skip;
    if (found) return (size_t)__builtin_ctz(found);
    do found = (unsigned)_mm_movemask_epi8(_mm_cmpeq_epi8(_mm_load_si128(++p), none)); while (!found);
    return (size_t)((const char *)p - s) + (size_t)__builtin_ctz(found);
}

CRT size_t wcslen(const uint16_t *s) {
    size_t skip = (uintptr_t)s & 15;
    if (skip & 1) { // Not aligned. Blocks would split its characters.
        const Half *end = s;
        while (*end) ++end;
        return (size_t)(end - (const Half *)s);
    }
    const __m128i *p = (const __m128i *)((uintptr_t)s - skip), none = _mm_setzero_si128();
    unsigned found = (unsigned)_mm_movemask_epi8(_mm_cmpeq_epi16(_mm_load_si128(p), none)) >> skip;
    if (found) return (size_t)__builtin_ctz(found) / 2;
    do found = (unsigned)_mm_movemask_epi8(_mm_cmpeq_epi16(_mm_load_si128(++p), none)); while (!found);
    return ((uintptr_t)p - (uintptr_t)s + (size_t)__builtin_ctz(found)) / 2;
}
