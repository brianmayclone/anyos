// SPDX-License-Identifier: MIT
// Only layer_pixels.h uses this subset of the SSE2 spelling. Keep this
// include path private to gdi.c. Clang lowers the four lanes to ARM SIMD.
#pragma once
typedef unsigned __m128i __attribute__((vector_size(16)));

static inline __m128i _mm_set1_epi32(int n) {
    unsigned v = (unsigned)n;
    return (__m128i){v, v, v, v};
}
static inline __m128i _mm_setzero_si128(void) { return (__m128i){0}; }
static inline __m128i _mm_loadu_si128(const __m128i *in) {
    __m128i v;
    __builtin_memcpy(&v, in, sizeof v);
    return v;
}
static inline void _mm_storeu_si128(__m128i *out, __m128i v) {
    __builtin_memcpy(out, &v, sizeof v);
}
static inline __m128i _mm_or_si128(__m128i a, __m128i b) { return a | b; }
static inline __m128i _mm_and_si128(__m128i a, __m128i b) { return a & b; }
static inline __m128i _mm_cmpeq_epi32(__m128i a, __m128i b) { return (__m128i)(a == b); }
static inline int _mm_movemask_epi8(__m128i v) {
    const unsigned char *p = (const unsigned char *)&v;
    int mask = 0;
    for (int i = 0; i < 16; ++i) mask |= (p[i] >> 7) << i;
    return mask;
}
