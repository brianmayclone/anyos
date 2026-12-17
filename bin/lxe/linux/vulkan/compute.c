// SPDX-License-Identifier: MIT
// Lower a single, straight-line GLCompute entry point to anyOS grid v1.
// Only buffer[GlobalInvocationId.x] is addressable. This is intentionally
// stricter than SPIR-V validation, and no user bytecode reaches a GPU as ISA.
#define _GNU_SOURCE
#include "compute.h"
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

enum { LXE_GPU = 0x41594750, GRID = 16, MAX_IDS = 4096 };
enum Kind {
    NONE, UNRELATED, UINT, SINT, VEC3, ARRAY, STRUCT, PTR, CONST, VAR,
    INPUT, INPUT_X, VECTOR, STORAGE, ELEMENT, VALUE, PUSH_STRUCT, PUSH, PUSH_WORD, SPEC
};
enum {
    GLOBAL_ID = 1, STRIDE = 2, BLOCK = 4, BUFFER = 8, OFFSET = 16,
    SET = 32, BINDING = 64, SPEC_ID = 128
};
struct id {
    enum Kind kind;
    uint32_t type, storage, literal, flags;
    int reg;
};

static int emit(struct anyos_vk_program *p, uint32_t op, uint32_t literal) {
    // Grid registers are immutable. Reuse an identical arithmetic result
    // before consuming one of the 14 instruction slots. Two literal slots
    // with equal defaults may have different push or specialization IDs.
    if (op) {
        for (unsigned i = 3; i < p->count; i += 2)
            if (p->words[i] == op) return 2 + (i - 3) / 2;
    }
    if (p->count + 2 > sizeof(p->words) / sizeof(p->words[0])) return -1;
    int reg = 2 + (p->count - 3) / 2;
    p->words[p->count++] = op;
    p->words[p->count++] = literal;
    return reg;
}

static int scalar(struct anyos_vk_module *m, struct id *v) {
    if (v->kind == VALUE) return v->reg;
    if (v->kind != CONST && v->kind != SPEC) return -1;
    if (v->reg >= 0) return v->reg;
    v->reg = emit(&m->program, 0, v->literal);
    if (v->reg >= 0 && v->kind == SPEC) {
        m->specs[m->spec_count].id = v->type;
        m->specs[m->spec_count++].word = m->program.count - 1;
    }
    return v->reg;
}

static int push_register(struct anyos_vk_module *m, unsigned slot) {
    struct anyos_vk_push *push = &m->push;
    for (unsigned i = 0; i < push->count; ++i)
        if (push->refs[i].slot == slot) return push->refs[i].word / 2;
    int reg = emit(&m->program, 0, 0);
    if (reg < 0) return -1;
    push->mask |= 1u << slot;
    push->refs[push->count].slot = slot;
    push->refs[push->count++].word = m->program.count - 1;
    return reg;
}

static int arithmetic(unsigned op) {
    switch (op) {
    case 128: return 1; // IAdd
    case 130: return 2; // ISub
    case 132: return 3; // IMul
    case 198: return 4; // BitwiseXor
    case 199: return 5; // BitwiseAnd
    case 197: return 6; // BitwiseOr
    case 196: return 7; // ShiftLeftLogical
    case 194: return 8; // ShiftRightLogical
    default: return 0;
    }
}

static int lower(struct anyos_vk_module *m, struct id *ids, unsigned bound,
                 const uint32_t *s, size_t remaining) {
    enum { GLOBAL, FUNCTION, BODY, RETURNED, END } phase = GLOBAL;
    uint32_t entry = 0, storage = 0, capability = 0, model = 0, stored = 0;
    // Only the push block may have multiple members or nonzero offsets.
    uint32_t push_type = 0, push_variable = 0, members = 0;
    uint8_t slots[ANYOS_VK_PUSH_WORDS] = {0};
    *m = (struct anyos_vk_module){ .program = { .words = {0x31444741}, .count = 3 } };
    struct anyos_vk_program *p = &m->program;
#define REQUIRE(cond) do { if (!(cond)) return 0; } while (0)
#define VALID(i) ((i) && (i) < bound)
#define DEFINE(i, k) do { REQUIRE(VALID(i) && ids[i].kind == NONE); \
                          ids[i].kind = (k); ids[i].reg = -1; } while (0)
#define ZERO(i) (VALID(i) && ids[i].kind == CONST && ids[i].literal == 0)
    while (remaining) {
        unsigned n = s[0] >> 16, op = s[0] & 65535;
        REQUIRE(n && n <= remaining && phase != END);
        const uint32_t a = n > 1 ? s[1] : 0, b = n > 2 ? s[2] : 0;
        const uint32_t c = n > 3 ? s[3] : 0, d = n > 4 ? s[4] : 0;
        int lhs, rhs;
        switch (op) {
        case 0: case 2: case 3: case 4: case 5: case 6: case 8: case 317: case 330:
            break; // No-op or debugging records
        case 11: // ExtInstImport (no extension instructions supported)
            REQUIRE(phase == GLOBAL && n >= 3);
            DEFINE(a, UNRELATED);
            break;
        case 17: // Capability Shader
            REQUIRE(phase == GLOBAL && n == 2 && a == 1);
            capability = 1;
            break;
        case 14: // MemoryModel Logical GLSL450
            REQUIRE(phase == GLOBAL && n == 3 && !a && b == 1 && !model);
            model = 1;
            break;
        case 15: // EntryPoint GLCompute "main"
            REQUIRE(phase == GLOBAL && !entry && n >= 5 && a == 5 && VALID(b)
                    && c == 0x6e69616d && d == 0);
            entry = b;
            break;
        case 16: // ExecutionMode LocalSize
            REQUIRE(phase == GLOBAL && n == 6 && entry && a == entry && b == 17
                    && !p->words[1] && c && c <= 256 && d == 1 && s[5] == 1);
            p->words[1] = c;
            break;
        case 71: // Decorate
            REQUIRE(phase == GLOBAL && VALID(a));
            if (n == 4 && b == 11 && c == 28) ids[a].flags |= GLOBAL_ID;
            else if (n == 4 && b == 11 && c == 25) {} // WorkgroupSize constant
            else if (n == 4 && b == 6 && c == 4) ids[a].flags |= STRIDE;
            else if (n == 3 && b == 2) ids[a].flags |= BLOCK;
            else if (n == 3 && b == 3) ids[a].flags |= BUFFER;
            else if (n == 4 && b == 34 && !c) ids[a].flags |= SET;
            else if (n == 4 && b == 33 && !c) ids[a].flags |= BINDING;
            else if (n == 4 && b == 1 && !ids[a].flags) {
                ids[a].flags = SPEC_ID;
                ids[a].type = c;
            }
            else return 0;
            break;
        case 72: // MemberDecorate Offset
            REQUIRE(phase == GLOBAL && VALID(a) && ids[a].kind == NONE && n == 5 &&
                    c == 35 && b < ANYOS_VK_PUSH_WORDS && !(d & 3) && d / 4 < ANYOS_VK_PUSH_WORDS);
            if (!b && !d) {
                REQUIRE(!(ids[a].flags & OFFSET));
                ids[a].flags |= OFFSET;
            } else {
                REQUIRE((!push_type || push_type == a) && !(members & (1u << b)));
                push_type = a;
                members |= 1u << b;
                slots[b] = d / 4;
            }
            break;
        case 19: case 33: // TypeVoid, TypeFunction
            REQUIRE(phase == GLOBAL && n == (op == 19 ? 2 : 3));
            DEFINE(a, UNRELATED);
            break;
        case 21: // TypeInt
            REQUIRE(phase == GLOBAL && n == 4 && b == 32 && c <= 1);
            DEFINE(a, c ? SINT : UINT);
            break;
        case 23: // TypeVector
            REQUIRE(phase == GLOBAL && n == 4 && VALID(b) && ids[b].kind == UINT && c == 3);
            DEFINE(a, VEC3);
            break;
        case 29: // TypeRuntimeArray
            REQUIRE(phase == GLOBAL && n == 3 && VALID(b) && ids[b].kind == UINT);
            DEFINE(a, ARRAY);
            REQUIRE(ids[a].flags == STRIDE);
            break;
        case 30: { // TypeStruct
            REQUIRE(phase == GLOBAL && n >= 3 && n <= 2 + ANYOS_VK_PUSH_WORDS && VALID(a) && VALID(b));
            if (n == 3 && ids[b].kind == ARRAY) {
                REQUIRE(a != push_type);
                DEFINE(a, STRUCT);
                break;
            }
            REQUIRE((!push_type || push_type == a) && (ids[a].flags & ~OFFSET) == BLOCK);
            push_type = a;
            if (ids[a].flags & OFFSET) {
                REQUIRE(!(members & 1));
                members |= 1;
            }
            REQUIRE(members == (UINT32_MAX >> (32 - (n - 2))));
            uint32_t used = 0;
            for (unsigned i = 0; i < n - 2; ++i) {
                REQUIRE(VALID(s[2+i]) && ids[s[2+i]].kind == UINT && !(used & (1u << slots[i])));
                used |= 1u << slots[i];
            }
            DEFINE(a, PUSH_STRUCT);
            ids[a].literal = n - 2;
            break;
        }
        case 32: // TypePointer
            REQUIRE(phase == GLOBAL && n == 4 && VALID(c) && ids[c].kind != NONE);
            DEFINE(a, PTR);
            ids[a].type = c;
            ids[a].storage = b;
            break;
        case 43: // Constant
            REQUIRE(phase == GLOBAL && n == 4 && VALID(a)
                    && (ids[a].kind == UINT || ids[a].kind == SINT));
            DEFINE(b, CONST);
            ids[b].literal = c;
            break;
        case 50: // SpecConstant with a 32-bit unsigned scalar default
            REQUIRE(phase == GLOBAL && n == 4 && VALID(a) && ids[a].kind == UINT &&
                    VALID(b) && ids[b].flags == SPEC_ID);
            DEFINE(b, SPEC);
            ids[b].literal = c;
            break;
        case 44: // ConstantComposite (WorkgroupSize)
            REQUIRE(phase == GLOBAL && n == 6 && VALID(a) && ids[a].kind == VEC3);
            DEFINE(b, UNRELATED);
            break;
        case 54: // Function
            REQUIRE(phase == GLOBAL && n == 5 && b == entry && model && capability && p->words[1]);
            DEFINE(b, UNRELATED);
            phase = FUNCTION;
            break;
        case 248: // Label
            REQUIRE(phase == FUNCTION && n == 2);
            DEFINE(a, UNRELATED);
            phase = BODY;
            break;
        case 59: { // Variable
            REQUIRE(n == 4 && VALID(a) && ids[a].kind == PTR && ids[a].storage == c);
            struct id type = ids[ids[a].type];
            DEFINE(b, VAR);
            if (c == 7) REQUIRE(phase == BODY && type.kind == UINT);
            else if (c == 1) {
                REQUIRE(phase == GLOBAL && type.kind == VEC3 && ids[b].flags == GLOBAL_ID);
                ids[b].kind = INPUT;
            } else if (c == 9) { // PushConstant
                REQUIRE(phase == GLOBAL && !push_variable && type.kind == PUSH_STRUCT);
                push_variable = b;
                ids[b].kind = PUSH;
            } else {
                REQUIRE(phase == GLOBAL && !storage && type.kind == STRUCT
                        && ids[b].flags == (SET | BINDING)
                        && ((c == 2 && type.flags == (BUFFER | OFFSET))
                            || (c == 12 && type.flags == (BLOCK | OFFSET))));
                storage = b;
                ids[b].kind = STORAGE;
                ids[b].storage = c;
            }
            break;
        }
        case 65: case 66: // AccessChain, InBoundsAccessChain
            REQUIRE(phase == BODY && VALID(a) && ids[a].kind == PTR &&
                    ids[ids[a].type].kind == UINT && VALID(c));
            if (ids[c].kind == INPUT) {
                REQUIRE(n == 5 && ZERO(d) && ids[a].storage == 1);
                DEFINE(b, INPUT_X);
            } else if (ids[c].kind == PUSH) {
                REQUIRE(n == 5 && ids[a].storage == 9 && VALID(d) && ids[d].kind == CONST &&
                        ids[d].literal < ids[push_type].literal);
                DEFINE(b, PUSH_WORD);
                ids[b].literal = slots[ids[d].literal];
            } else {
                REQUIRE(n == 6 && c == storage && ZERO(d) && VALID(s[5])
                        && ids[a].storage == ids[c].storage
                        && ids[s[5]].kind == VALUE && ids[s[5]].reg == 0);
                DEFINE(b, ELEMENT);
            }
            break;
        case 61: // Load
            REQUIRE(phase == BODY && n == 4 && VALID(a) && VALID(c));
            if (ids[c].kind == INPUT) {
                REQUIRE(ids[a].kind == VEC3);
                DEFINE(b, VECTOR);
                break;
            }
            REQUIRE(ids[a].kind == UINT);
            DEFINE(b, VALUE);
            if (ids[c].kind == INPUT_X) ids[b].reg = 0;
            else if (ids[c].kind == PUSH_WORD) {
                ids[b].reg = push_register(m, ids[c].literal);
                REQUIRE(ids[b].reg >= 0);
            }
            else if (ids[c].kind == ELEMENT && !stored) ids[b].reg = 1;
            else if (ids[c].kind == VAR && ids[c].reg >= 0) ids[b].reg = ids[c].reg;
            else return 0;
            break;
        case 81: // CompositeExtract
            REQUIRE(phase == BODY && n == 5 && VALID(a) && ids[a].kind == UINT
                    && VALID(c) && ids[c].kind == VECTOR && !d);
            DEFINE(b, VALUE);
            ids[b].reg = 0;
            break;
        case 62: // Store to a function variable or the single output
            REQUIRE(phase == BODY && n == 3 && VALID(a) && VALID(b));
            lhs = scalar(m, &ids[b]);
            REQUIRE(lhs >= 0);
            if (ids[a].kind == VAR) ids[a].reg = lhs;
            else {
                REQUIRE(ids[a].kind == ELEMENT && !stored);
                stored = 1;
                p->words[2] = lhs;
            }
            break;
        case 253:
            REQUIRE(phase == BODY && n == 1 && stored);
            phase = RETURNED;
            break;
        case 56:
            REQUIRE(phase == RETURNED && n == 1);
            phase = END;
            break;
        default: {
            unsigned opcode = arithmetic(op);
            REQUIRE(phase == BODY && opcode && n == 5 && VALID(a)
                    && ids[a].kind == UINT && VALID(c) && VALID(d));
            lhs = scalar(m, &ids[c]);
            rhs = scalar(m, &ids[d]);
            REQUIRE(lhs >= 0 && rhs >= 0);
            DEFINE(b, VALUE);
            ids[b].reg = emit(p, opcode | (lhs << 8) | (rhs << 16), 0);
            REQUIRE(ids[b].reg >= 0);
        }
        }
        s += n;
        remaining -= n;
    }
    return phase == END;
#undef ZERO
#undef DEFINE
#undef VALID
#undef REQUIRE
}

int anyos_vk_compile(struct anyos_vk_module *p, const uint32_t *s, size_t bytes) {
    if (!s || bytes < 20 || bytes > 65536 || bytes % 4 || s[0] != 0x07230203 ||
        s[1] < 0x10000 || s[1] > 0x10600 || !s[3] || s[3] > MAX_IDS || s[4]) return 0;
    struct id *table = calloc(s[3], sizeof(*table));
    if (!table) return 0;
    int ok = lower(p, table, s[3], s + 5, bytes / 4 - 5);
    free(table);
    return ok;
}

int anyos_vk_available(struct anyos_vk_adapter *adapter) {
    enum { INFO = 8, INFO_PCI = 1, INFO_VIRTUAL = 4 };
    *adapter = (struct anyos_vk_adapter){0};
    if (syscall(LXE_GPU, 0L) != GRID) return 0;
    // ComputeInfo v1. Older kernels may expose just the queue capability.
    uint32_t words[8] = {0};
    if (syscall(LXE_GPU, (long)INFO, words, sizeof(words), 1L, 0L) == sizeof(words) &&
        words[0] == 1 && words[1] == sizeof(words)) {
        if (!(words[2] & GRID)) return 0;
        if (words[3] & INFO_PCI) {
            adapter->vendor = words[4] & 65535;
            adapter->device = words[4] >> 16;
        }
        adapter->is_virtual = !!(words[3] & INFO_VIRTUAL);
    }
    return 1;
}

int anyos_vk_fits(const struct anyos_vk_program *p, size_t size, uint32_t groups) {
    return groups && groups <= 65535 && size <= (16u << 20) &&
           (size_t)groups * p->words[1] * 4 <= size;
}

int anyos_vk_dispatch(const struct anyos_vk_program *p, void *data, size_t size, uint32_t groups) {
    if (!data || !anyos_vk_fits(p, size, groups)) return 0;
    return syscall(LXE_GPU, (long)GRID, p->words, (long)p->count, data,
                   ((uint64_t)groups << 32) | size) == 0;
}
