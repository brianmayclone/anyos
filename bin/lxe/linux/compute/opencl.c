// SPDX-License-Identifier: MIT
// Restricted OpenCL IL frontend. Physical addressing in the input is
// symbolic only. Pointers never turn into native addresses or Grid values.
#include "opencl.h"
#include "grid_emit.h"
#include <stdlib.h>
#include <string.h>

enum kind {
    NONE, OTHER, VOID_TYPE, U8, U16, U32, U64, VEC3, INPUT_PTR, BUFFER_PTR, SIGNATURE,
    CONST32, MASK32, INPUT, VECTOR, INDEX64, OFFSET64, PARAM, ELEMENT, VALUE
};
struct id {
    enum kind kind;
    uint32_t literal;
    int reg;
    unsigned type;
};

static int reg(struct anyos_vk_program *p, struct id *v) {
    if (v->kind == VALUE) return v->reg;
    if (v->kind != CONST32) return -1;
    if (v->reg < 0) v->reg = emit(p, 0, v->literal);
    return v->reg;
}

static int lower(struct anyos_vk_program *out, const uint32_t *s, size_t left,
                 struct id *ids, unsigned limit, const char *name, unsigned local) {
    enum { GLOBAL, ARG, LABEL, BODY, STORED, RETURNED, END } phase = GLOBAL;
    uint64_t caps = 0;
    uint32_t address = 0, entry = 0, input = 0, builtin = 0, helper = 0;
    unsigned scalar = 0, stride = 0;
    struct anyos_vk_program p = {0};
#define NEED(expr) do { if (!(expr)) return 0; } while (0)
#define VALID(i) ((i) && (i) < limit)
#define IS(i, k) (VALID(i) && ids[i].kind == (k))
#define DEF(i, k) do { NEED(IS(i, NONE)); ids[i].kind = (k); ids[i].reg = -1; } while (0)
    while (left) {
        unsigned n = s[0] >> 16, op = s[0] & 65535;
        NEED(n && n <= left);
        uint32_t a = n > 1 ? s[1] : 0, b = n > 2 ? s[2] : 0;
        uint32_t c = n > 3 ? s[3] : 0, d = n > 4 ? s[4] : 0;
        switch (op) {
        case 3: case 5: case 6: case 330: // Source and debug information
            NEED(phase == GLOBAL);
            break;
        case 11: // ExtInstImport. No ExtInst is accepted.
            NEED(phase == GLOBAL && n >= 3);
            DEF(a, OTHER);
            break;
        case 17: // Addresses, Linkage, Kernel, Int64, Int16, Int8
            NEED(phase == GLOBAL && n == 2 && (a == 4 || a == 5 || a == 6 || a == 11 || a == 22 || a == 39));
            caps |= UINT64_C(1) << a;
            break;
        case 14: // Physical32 or Physical64, OpenCL
            NEED(phase == GLOBAL && n == 3 && !address && (a == 1 || a == 2) && b == 2);
            address = a;
            break;
        case 15: { // One Kernel entry and one input interface
            NEED(phase == GLOBAL && n >= 5 && a == 6 && !entry && VALID(b));
            const char *str = (const char *)(s + 3);
            const char *end = memchr(str, 0, (n - 4) * 4);
            NEED(end && (size_t)(end - str) / 4 == n - 5 && !strcmp(str, name));
            entry = b;
            input = s[n - 1];
            NEED(VALID(input));
            break;
        }
        case 16: // ContractionOff or required work-group size
            NEED(phase == GLOBAL && entry && a == entry &&
                 ((n == 3 && b == 31) || (n == 6 && b == 17 && c == local && d == 1 && s[5] == 1)));
            break;
        case 71:
            NEED(phase == GLOBAL && VALID(a));
            if (n == 4 && b == 11 && c == 28 && a == input && !builtin) builtin = a;
            else if (n == 3 && b == 22 && a == input) {} // Constant
            else if (n == 4 && b == 44 && (c == 1 || c == 2 || c == 4)) {} // Alignment
            else if (n >= 5 && b == 41 && s[n-1] == 1 && a == input) {} // Imported builtin
            else if (n >= 5 && b == 41 && !s[n-1] && !helper) helper = a;
            else return 0;
            break;
        case 19:
            NEED(phase == GLOBAL && n == 2);
            DEF(a, VOID_TYPE);
            break;
        case 21:
            NEED(phase == GLOBAL && n == 4 && !c &&
                 ((b == 8 && (caps & (UINT64_C(1) << 39))) || (b == 16 && (caps & (1u << 22))) ||
                  b == 32 || (b == 64 && address == 2 && (caps & (1u << 11)))));
            DEF(a, b == 8 ? U8 : b == 16 ? U16 : b == 32 ? U32 : U64);
            break;
        case 23:
            NEED(phase == GLOBAL && n == 4 && c == 3 && IS(b, address == 2 ? U64 : U32));
            DEF(a, VEC3);
            break;
        case 32:
            NEED(phase == GLOBAL && n == 4 && (b == 5 || (b == 1 && IS(c, VEC3))));
            if (b == 5) {
                NEED(!scalar && (IS(c, U8) || IS(c, U16) || IS(c, U32)));
                scalar = c;
                stride = IS(c, U8) ? 1 : IS(c, U16) ? 2 : 4;
            }
            DEF(a, b == 5 ? BUFFER_PTR : INPUT_PTR);
            break;
        case 33:
            NEED(phase == GLOBAL && n == 4 && IS(b, VOID_TYPE) && IS(c, BUFFER_PTR));
            DEF(a, SIGNATURE);
            break;
        case 43:
            NEED(phase == GLOBAL && ((n == 4 && (IS(a, U32) || IS(a, U8) || IS(a, U16))) ||
                 (n == 5 && IS(a, U64) && c == UINT32_MAX && !d)));
            DEF(b, n == 4 ? CONST32 : MASK32);
            ids[b].literal = c;
            ids[b].type = a;
            break;
        case 59:
            NEED(phase == GLOBAL && n == 4 && IS(a, INPUT_PTR) && b == builtin && c == 1);
            DEF(b, INPUT);
            break;
        case 54: // Clang can export an additional inline copy after the kernel.
            NEED(n == 5 && IS(a, VOID_TYPE) && IS(d, SIGNATURE) && address &&
                 (caps & (1u << 4)) && (caps & (1u << 6)) && IS(input, INPUT));
            NEED((phase == GLOBAL && entry == b && !c) || (phase == END && helper == b && c == 1));
            if (phase == END) {
                for (unsigned i = 1; i < limit; ++i) {
                    if (ids[i].kind == CONST32) ids[i].reg = -1;
                    if (ids[i].kind >= VECTOR) ids[i].kind = OTHER;
                }
            }
            DEF(b, OTHER);
            p = (struct anyos_vk_program){.words = {0x31444741, local}, .count = 3};
            phase = ARG;
            break;
        case 55:
            NEED(phase == ARG && n == 3 && IS(a, BUFFER_PTR));
            DEF(b, PARAM);
            phase = LABEL;
            break;
        case 248:
            NEED(phase == LABEL && n == 2);
            DEF(a, OTHER);
            phase = BODY;
            break;
        case 61:
            NEED(phase == BODY && (n == 4 || (n == 6 && d == 2 && (s[5] == 1 || s[5] == stride))));
            if (IS(c, INPUT) && IS(a, VEC3)) DEF(b, VECTOR);
            else {
                NEED(IS(c, ELEMENT) && a == scalar);
                DEF(b, VALUE);
                ids[b].type = a;
                ids[b].reg = 1;
            }
            break;
        case 81:
            NEED(phase == BODY && n == 5 && !d && IS(c, VECTOR) && IS(a, address == 2 ? U64 : U32));
            DEF(b, address == 2 ? INDEX64 : VALUE);
            ids[b].type = a;
            ids[b].reg = 0;
            break;
        case 113:
            NEED(phase == BODY && n == 4 && (a == scalar || IS(a, U32)));
            NEED(IS(c, INDEX64) || (stride < 4 && a == scalar && IS(c, VALUE) &&
                 IS(ids[c].type, U32) && ids[c].reg == 0));
            DEF(b, VALUE);
            ids[b].type = a;
            ids[b].reg = 0;
            break;
        case 70: // InBoundsPtrAccessChain, exactly p[get_global_id(0)]
            NEED(phase == BODY && n == 5 && IS(a, BUFFER_PTR) && IS(c, PARAM));
            NEED(address == 2 ? (IS(d, INDEX64) || IS(d, OFFSET64)) : (IS(d, VALUE) && IS(ids[d].type, U32) && !ids[d].reg));
            DEF(b, ELEMENT);
            break;
        case 62: {
            NEED(phase == BODY && (n == 3 || (n == 5 && c == 2 && d == stride)) && IS(a, ELEMENT));
            NEED(VALID(b) && ids[b].type == scalar);
            int result = reg(&p, &ids[b]);
            NEED(result >= 0);
            p.words[2] = result;
            phase = STORED;
            break;
        }
        case 253:
            NEED(n == 1 && phase == STORED);
            phase = RETURNED;
            break;
        case 56:
            NEED(n == 1 && phase == RETURNED);
            if (!out->count) *out = p;
            else NEED(p.count == out->count && !memcmp(p.words, out->words, p.count * sizeof(uint32_t)));
            phase = END;
            break;
        default: {
            int code = arithmetic(op);
            NEED(phase == BODY && n == 5 && code && VALID(c) && VALID(d));
            // Clang masks a 64-bit ID after converting it to uint. Grid
            // dispatches are bounded to 16 MiB, so the high half is zero.
            if (op == 199 && IS(a, U64) && IS(c, INDEX64) && IS(d, MASK32)) {
                DEF(b, OFFSET64);
                break;
            }
            // The low bits of +, -, *, XOR, AND and OR are independent
            // of high bits. Defer truncation until the final store. Shifts
            // could expose the high bits and require explicit masking.
            NEED((IS(a, U32) || (a == scalar && code <= 6)) &&
                 ids[c].type == a && ids[d].type == a);
            int x = reg(&p, &ids[c]);
            int y = reg(&p, &ids[d]);
            NEED(x >= 0 && y >= 0);
            DEF(b, VALUE);
            ids[b].type = a;
            ids[b].reg = emit(&p, code | (x << 8) | (y << 16), 0);
            NEED(ids[b].reg >= 0);
        }
        }
        s += n;
        left -= n;
    }
    return phase == END ? stride : 0;
#undef DEF
#undef IS
#undef VALID
#undef NEED
}

unsigned anyos_cl_compile_buffer(struct anyos_vk_program *out, const uint32_t *words,
                     size_t bytes, const char *entry, unsigned local) {
    if (!out) return 0;
    *out = (struct anyos_vk_program){0};
    if (!words || !entry || !*entry || !local || local > 256 || bytes < 20 || bytes > 65536 ||
        bytes % 4 || words[0] != 0x07230203 || words[1] < 0x10000 || words[1] > 0x10600 ||
        !words[3] || words[3] > 4096 || words[4]) return 0;
    struct id *ids = calloc(words[3], sizeof(*ids));
    if (!ids) return 0;
    struct anyos_vk_program program = {0};
    int ok = lower(&program, words + 5, bytes / 4 - 5, ids, words[3], entry, local);
    free(ids);
    if (ok) *out = program;
    return ok;
}

int anyos_cl_compile(struct anyos_vk_program *out, const uint32_t *words,
                     size_t bytes, const char *entry, unsigned local) {
    if (anyos_cl_compile_buffer(out, words, bytes, entry, local) == 4) return 1;
    if (out) *out = (struct anyos_vk_program){0};
    return 0;
}
