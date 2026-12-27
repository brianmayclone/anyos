// SPDX-License-Identifier: MIT
// Native host side of unwind.py. The register expectations come from the
// instructions emitted by Clang, independently of the exception directory.
#include <stdio.h>
#include <string.h>
#include "seh.h"

typedef struct {
    const char *name;
    U32 row, length, offset, depth, fp;
    U32 slots[20]; // X19..X30, D8..D15
} Sample;
static const Sample samples[] = {
#include "samples.inc"
};

static _Alignas(16) U8 image[1024 * 1024];
static _Alignas(16) U64 stack[4096];
static U32 size;
static int errors;

#define CHECK(test) do { if (!(test)) { \
    fprintf(stderr, "%s+%u: %s failed at line %d\n", s->name, s->offset, #test, __LINE__); \
    ++errors; return; \
} } while (0)

static U64 *reg(Context *c, int i) {
    return i < 12 ? &c->x[i + 19] : &c->v[i - 4].lo;
}

static U64 **location(Pointers *p, int i) {
    return i < 12 ? &p->x[i] : &p->d[i - 12];
}

static void exercise(const Sample *s) {
    const Function *f = (const Function *)(image + s->row);
    int packed = !strcmp(s->name, "packed") || !strcmp(s->name, "vector");
    CHECK((f->data & 3) == (U32)packed);
    CHECK(wxe_length(image, size, f) == s->length);
    Bounds b = {(U64)stack, (U64)(stack + 4096)};
    U64 top = b.high - 32;
    CHECK(s->depth <= top - b.low && !(s->depth & 15));
    Context expected = { .flags = 0x400007, .sp = top };
    for (int i = 0; i < 31; ++i) expected.x[i] = 0x100000000ull + 16 * i;
    for (int i = 0; i < 32; ++i) {
        expected.v[i].lo = 0x8000000000000000ull + i;
        expected.v[i].hi = 0xf000000000000000ull + i;
    }
    expected.pc = expected.x[30];
    Context c = expected;
    c.pc = (U64)image + f->begin + s->offset;
    c.sp -= s->depth;
    memset(stack, 0x47, sizeof stack);
    Pointers ptrs = {0}, wanted = {0};
    for (int i = 0; i < 20; ++i) {
        if (!s->slots[i]) continue;
        CHECK(s->slots[i] <= s->depth && !(s->slots[i] & 7));
        U64 *slot = (U64 *)(top - s->slots[i]);
        *location(&wanted, i) = slot;
        *slot = *reg(&expected, i);
        *reg(&c, i) = 0xcccc0000u + i;
        if (!strcmp(s->name, "quads") && i >= 12) {
            slot[1] = expected.v[i - 4].hi;
            c.v[i - 4].hi = 0xdeadbeef;
        }
    }
    if (s->fp) c.x[29] = top - s->fp;
    Unwind out = {0};
    CHECK(wxe_unwind(image, size, f->begin + s->offset, f, &c, b, &ptrs, &out));
    CHECK(c.pc == expected.pc && c.sp == top && out.frame == top);
    CHECK(!out.handler && !out.data);
    CHECK(c.flags == (expected.flags | 0x20000000u));
    CHECK(!memcmp(c.x, expected.x, sizeof c.x));
    CHECK(!memcmp(c.v, expected.v, sizeof c.v));
    CHECK(!memcmp(&ptrs, &wanted, sizeof ptrs));
}

static void malformed(const Sample *s) {
    Function f = *(const Function *)(image + s->row);
    Bounds b = {(U64)stack, (U64)(stack + 4096)};
    Context c = { .sp = b.high - 32 - s->depth, .pc = (U64)image + f.begin + s->offset };
    c.x[30] = 0x1234;
    Context old = c;
    Pointers ptrs = {0}, original = ptrs;
    Unwind out;
#define REJECT(limit) do { \
    CHECK(!wxe_unwind(image, (limit), f.begin + s->offset, &f, &c, b, &ptrs, &out)); \
    CHECK(!memcmp(&old, &c, sizeof c) && !memcmp(&ptrs, &original, sizeof ptrs)); \
} while (0)
    U32 data = f.data;
    f.data |= 3; // reserved encoding
    CHECK(!wxe_length(image, size, &f));
    REJECT(size);
    f.data = data;
    b.high = c.sp + 16; // valid initial SP, truncated register saves
    REJECT(size);
    b.high = (U64)(stack + 4096);
    if ((data & 3) == 1) {
        f.data = data | (15u << 16); // RegI cannot describe 15 registers
        REJECT(size);
        f.data = data & 0x007fffffu; // no room for any saved registers
        REJECT(size);
    } else {
        REJECT(data + 3);
        REJECT(data + 5);
        f.data = 0xfffffffc;
        REJECT(size);
        f.data = data;
        U8 version = image[data + 2];
        image[data + 2] |= 4;
        REJECT(size);
        image[data + 2] = version;
        U8 first = image[data + 4];
        image[data + 4] = 0xff; // reserved unwind opcode
        REJECT(size);
        image[data + 4] = first;
    }
#undef REJECT
}

int main(void) {
    FILE *file = fopen("image.bin", "rb");
    if (!file) return 2;
    size = (U32)fread(image, 1, sizeof image, file);
    if (!size || !feof(file) || fclose(file)) return 2;
    size_t count = sizeof samples / sizeof samples[0];
    for (size_t i = 0; i < count; ++i) exercise(&samples[i]);
    int invalid = 0;
    for (size_t i = 0; i < count; ++i) {
        const Sample *s = &samples[i];
        if ((!strcmp(s->name, "packed") && s->offset == 12) ||
            (!strcmp(s->name, "large") && s->offset == 24)) {
            malformed(s);
            ++invalid;
        }
    }
    if (errors || invalid != 2) return 1;
    printf("PASS %zu ARM64 PCs, packed and full unwind, split epilogues and malformed records\n", count);
    return 0;
}
