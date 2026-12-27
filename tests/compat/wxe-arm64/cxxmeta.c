// SPDX-License-Identifier: MIT
// Standalone host test, no Windows SDK or guest required. From the repo root:
// clang -std=c11 -O2 -Wall -Wextra -Werror tests/compat/wxe-arm64/cxxmeta.c libs/libwxecore/arm64/cxxmeta.c -o /tmp/cxxmeta
#include "../../../libs/libwxecore/arm64/cxxmeta.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

enum { DATA = 16, INFO = 32, UW = 96, TRY = 160, CATCH = 208, IP = 272,
       TYPE = 384, CODE = 512, FUNCLET = 640, DTOR = 704 };
static U8 image[768];
static Image img;
static U32 hole;

int wxe_span(const Image *im, U64 at, U64 bytes, int exec) {
    U64 pos = at - im->base;
    if (pos >= im->size || bytes > im->size - pos) return 0;
    if (exec && (pos < CODE || (pos & 3))) return 0;
    return !hole || pos > hole || pos + bytes <= hole;
}

static void w(U32 at, U32 value) {
    for (U32 i = 0; i < 4; ++i) image[at + i] = (U8)(value >> (8 * i));
}
static void words(U32 at, const U32 *args, U32 n) {
    for (U32 i = 0; i < n; ++i) w(at + 4 * i, args[i]);
}
#define WORDS(at, ...) words(at, (const U32[]){__VA_ARGS__}, sizeof((const U32[]){__VA_ARGS__}) / 4)

static int read_info(CxxMeta *m, U32 version, U32 begin, U32 pc) {
    return cxx_open(m, &img, version, image + DATA, begin, pc);
}

static void reject(U32 version) {
    CxxMeta m;
    memset(&m, 0xab, sizeof m);
    CxxMeta before;
    memcpy(&before, &m, sizeof m);
    assert(!read_info(&m, version, CODE, CODE + 8));
    assert(!memcmp(&before, &m, sizeof m));
}

// The same signed stack displacements and image-relative address/state
// pairs as clang++ --target=aarch64-pc-windows-msvc -fexceptions.
static void fh3(void) {
    CxxMeta m;
    CxxStep step;
    CxxTry t;
    CxxCatch c;
    WORDS(INFO, 0x19930522, 3, UW, 1, TRY, 4, IP, -32, 0, 5);
    WORDS(UW, -1, 0, 0, DTOR, -1, 0);
    WORDS(TRY, 0, 1, 2, 1, CATCH);
    WORDS(CATCH, 8, TYPE, -8, FUNCLET, 0);
    WORDS(IP, CODE, -1, CODE + 4, 0, CODE + 8, 1, FUNCLET, 2);
    assert(read_info(&m, 3, CODE, CODE) && m.state == -1);
    assert(read_info(&m, 3, CODE, CODE + 8) && m.state == 1 && m.flags == 5);
    assert(!m.is_catch && m.floor == -1 && m.tries == 1 && m.states == 3);
    assert(cxx_try(&m, 0, &t) && t.high == 1 && t.catch_high == 2);
    assert(cxx_catch(&m, &t, 0, &c) && c.dest == -8 && c.type == TYPE && c.flags == 8);
    assert(cxx_step(&m, 1, &step) && step.next == 0 && step.kind == 3 && step.action == DTOR);
    assert(!cxx_try(&m, 1, &t) && !cxx_catch(&m, &t, 1, &c));
    assert(!cxx_step(&m, -1, &step) && !cxx_step(&m, 3, &step));
    assert(read_info(&m, 3, FUNCLET, FUNCLET) && m.is_catch && m.state == 2 && m.floor == 2);
    hole = IP + 31; reject(3); hole = 0;
    w(UW + 8, 1); reject(3); w(UW + 8, 0); // self-loop
    w(CATCH + 12, TYPE); reject(3); w(CATCH + 12, FUNCLET);
    w(TRY + 12, ~0u); reject(3); w(TRY + 12, 1);
    w(IP + 16, CODE); reject(3); w(IP + 16, CODE + 8);
    w(INFO + 24, 0xfffffffcu); reject(3); w(INFO + 24, IP);
    w(INFO + 4, ~0u); reject(3); w(INFO + 4, 3);
    w(INFO, 0); reject(3);
}

// All four action kinds, a jump over a state, signed 5-byte displacement,
// multiple continuations, BBT flags and separated IP map selection.
static void fh4(void) {
    CxxMeta m;
    CxxStep step;
    CxxTry t;
    CxxCatch c;
    image[INFO] = 0x7e;
    image[INFO + 1] = 0;
    WORDS(INFO + 2, UW, TRY, 336);
    image[336] = 2; WORDS(337, CODE, IP);
    image[UW] = 8;
    image[UW+1] = 8; // -1
    image[UW+2] = 10; w(UW+3, DTOR); image[UW+7] = 32; // 0, object+16
    image[UW+8] = 60; w(UW+9, DTOR); image[UW+13] = 48; // 0, *(object+24)
    image[UW+14] = 54; w(UW+15, DTOR); // 2, funclet
    image[TRY] = 2;
    image[TRY+1] = 0; image[TRY+2] = 4; image[TRY+3] = 6;
    w(TRY+4, CATCH);
    image[CATCH] = 2; image[CATCH+1] = 0x27; image[CATCH+2] = 16;
    w(CATCH+3, TYPE); image[CATCH+7] = 15; w(CATCH+8, (U32)-8);
    w(CATCH+12, FUNCLET);
    image[CATCH+16] = 32;
    image[CATCH+17] = 1; image[CATCH+18] = 2; // 128, two-byte integer
    image[IP] = 4; image[IP+1] = 0; image[IP+2] = 0;
    image[IP+3] = 16; image[IP+4] = 6;
    assert(read_info(&m, 4, CODE, CODE + 8) && m.state == 2 && m.flags == 5);
    assert(cxx_try(&m, 0, &t) && cxx_catch(&m, &t, 0, &c));
    assert(c.dest == -8 && c.count == 2 && c.continuation[0] == CODE+16 && c.continuation[1] == CODE+128);
    assert(cxx_step(&m, 0, &step) && step.kind == 0 && step.next == -1);
    assert(cxx_step(&m, 1, &step) && step.kind == 1 && step.next == 0 && step.object == 16);
    assert(cxx_step(&m, 2, &step) && step.kind == 2 && step.next == 0 && step.object == 24);
    assert(cxx_step(&m, 3, &step) && step.kind == 3 && step.next == 2);
    image[CATCH+1] = 0x1f; w(CATCH+16, CODE + 16);
    assert(read_info(&m, 4, CODE, CODE + 8) && cxx_try(&m, 0, &t) && cxx_catch(&m, &t, 0, &c));
    assert(c.count == 1 && c.continuation[0] == CODE + 16);
    w(CATCH+16, CODE + 1); reject(4); w(CATCH+16, CODE + 16);
    image[CATCH+1] = 0x30; reject(4); image[CATCH+1] = 0x1f;
    image[UW+8] = 12; reject(4); // predecessor inside previous entry
    image[UW+8] = 4; reject(4); // zero backward displacement
    image[UW+8] = 60;
    hole = CATCH + 11; reject(4); hole = 0;
    image[IP+4] = 10; reject(4); image[IP+4] = 6;
    image[IP+3] = 15; w(IP+4, ~0u); reject(4);
    image[IP+3] = 16; image[IP+4] = 6;
    image[INFO] = 0x80; reject(4);
    image[INFO] = 0x61; w(INFO + 1, 0); image[INFO+5] = 64;
    assert(read_info(&m, 4, CODE, CODE) && m.is_catch && m.parent == 32 && !m.states);
    w(DATA, sizeof image - 2); image[sizeof image - 2] = 4;
    image[sizeof image - 1] = 15; reject(4);
}

int main(void) {
    img = (Image){(U64)image, sizeof image, 0, 0};
    w(DATA, INFO);
    reject(2);
    fh3();
    fh4();
    puts("PASS ARM64 FH3/FH4 metadata, state transitions, continuations and malformed maps");
}
