// SPDX-License-Identifier: MIT
// Descriptions and entry points for proxies between PE32 apartments.
#include "sta_shape.h"
extern void *malloc(size_t);
extern void free(void *);
int wxe_apartment_metadata(const void *iid, void *target, unsigned capacity);

typedef struct Known {
    struct Known *next;
    u8 iid[16];
    int described;
    StaShape shape;
} Known;
static Known *known;

enum { HEADER = 24, METHOD = 4, NOTE = 20, LARGEST = 16384 };

static u32 half(const u8 *p) { return p[0] | p[1] << 8; }

// Checks the whole description before the first entry is used.
static int valid(const u8 *b, unsigned size, const void *iid, unsigned *notes) {
    if (size < HEADER || b[0] != 'W' || b[1] != 'X' || b[2] != 'S' || b[3] != 1 ||
        __builtin_memcmp(b + 4, iid, 16)) return 0;
    u32 first = half(b + 20), slots = half(b + 22);
    if ((first != 3 && first != 7) || slots <= first || slots > STA_SLOTS) return 0;
    unsigned at = HEADER;
    *notes = 0;
    for (u32 slot = first; slot < slots; ++slot) {
        if (size - at < METHOD) return 0;
        const u8 *m = b + at;
        at += METHOD;
        if (m[0] > STA_WORDS || m[1] > 1 || m[2] > STA_NOTES || size - at < m[2] * NOTE) return 0;
        for (unsigned i = 0; i < m[2]; ++i, at += NOTE) {
            const u8 *n = b + at;
            unsigned width = n[1] == STA_IN_VARIANT ? 4 : 1;
            if (!n[1] || n[1] > STA_VARIANT_ARRAY || n[0] + width > m[0] || (n[1] == STA_OUT_REQUESTED && n[2] >= n[0]) || (n[1] == STA_VARIANT_ARRAY && n[2] > 7)) return 0;
        }
        *notes += m[2];
    }
    return at == size;
}

static Known *describe(const void *iid) {
    u8 *b = malloc(LARGEST);
    if (!b) return NULL;
    unsigned notes = 0;
    int size = wxe_apartment_metadata(iid, b, LARGEST);
    int ok = size > 0 && valid(b, (unsigned)size, iid, &notes);
    u32 first = ok ? half(b + 20) : 0, slots = ok ? half(b + 22) : 0, count = slots - first;
    Known *k = malloc(sizeof *k + count * sizeof(StaMethod) + notes * sizeof(StaNote));
    if (k) {
        __builtin_memcpy(k->iid, iid, 16);
        k->described = ok;
        k->shape.first = (u16)first;
        k->shape.slots = (u16)slots;
        StaNote *note = (StaNote *)(k->shape.methods + count);
        const u8 *p = b + HEADER;
        for (u32 i = 0; i < count; ++i) {
            StaMethod *m = &k->shape.methods[i];
            *m = (StaMethod){p[0], p[1], p[2], 0, note};
            __builtin_memcpy(note, p + METHOD, p[2] * sizeof *note);
            note += p[2];
            p += METHOD + p[2] * NOTE;
        }
    }
    free(b);
    return k;
}
_Static_assert(sizeof(StaNote) == NOTE, "note layout");

#define ENUM_VARIANT {4, 4, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46}
static const u8 enum_variant_iid[16] = ENUM_VARIANT;
static const StaNote enum_notes[] = {
    {.word = 1, .kind = STA_OUT_VARIANT},
    {.word = 0, .kind = STA_OUT_INTERFACE, .iid = ENUM_VARIANT},
};
const StaShape wxe_sta_enum_variant = {3, 7, {
    {3, 1, 1, 0, &enum_notes[0]}, // Next
    {1, 1, 0, 0, NULL},           // Skip
    {0, 1, 0, 0, NULL},           // Reset
    {1, 1, 1, 0, &enum_notes[1]}, // Clone
}};

static const Known *find(const void *iid) {
    for (const Known *k = __atomic_load_n(&known, __ATOMIC_ACQUIRE); k; k = k->next)
        if (!__builtin_memcmp(k->iid, iid, 16)) return k;
    return NULL;
}

const StaShape *wxe_sta_shape(const void *iid) {
    if (!__builtin_memcmp(iid, enum_variant_iid, 16)) return &wxe_sta_enum_variant;
    const Known *k = find(iid);
    if (!k) {
        // Two threads may describe the same interface, which does no harm.
        Known *added = describe(iid);
        if (!added) return NULL;
        added->next = __atomic_load_n(&known, __ATOMIC_ACQUIRE);
        while (!__atomic_compare_exchange_n(&known, &added->next, added, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {}
        k = added;
    }
    return k->described ? &k->shape : NULL;
}

__asm__(
    ".text\n"
    ".balign 16\n"
    "wxe_sta_first:\n"
    ".set slot, 0\n"
    ".rept 256\n"
    "  .balign 16\n"
    "  pushl $slot\n"
    "  jmp wxe_sta_common\n"
    "  .set slot, slot + 1\n"
    ".endr\n"
    "wxe_sta_common:\n"
    "  movl (%esp), %ecx\n"     // slot
    "  leal 8(%esp), %eax\n"    // "this" and the arguments
    "  pushl $0\n"              // their number, set by the callee
    "  movl %esp, %edx\n"
    "  pushl %edx\n"
    "  pushl %eax\n"
    "  pushl %ecx\n"
    "  calll _wxe_sta_enter\n"
    "  addl $12, %esp\n"
    "  popl %ecx\n"
    "  addl $4, %esp\n"
    "  popl %edx\n"             // return address
    "  leal 4(%esp,%ecx,4), %esp\n"
    "  jmpl *%edx\n"
    ".globl _wxe_sta_raw_call\n"
    "_wxe_sta_raw_call:\n"
    "  pushl %ebp\n"
    "  movl %esp, %ebp\n"
    "  pushl %esi\n"
    "  pushl %edi\n"
    "  movl 16(%ebp), %ecx\n"
    "  leal (,%ecx,4), %eax\n"
    "  subl %eax, %esp\n"
    "  movl 12(%ebp), %esi\n"
    "  movl %esp, %edi\n"
    "  cld\n"
    "  rep movsl\n"
    "  calll *8(%ebp)\n"
    "  leal -8(%ebp), %esp\n"   // whatever the callee removed
    "  popl %edi\n"
    "  popl %esi\n"
    "  popl %ebp\n"
    "  retl\n"
    ".section .rdata,\"dr\"\n"
    ".balign 4\n"
    ".globl _wxe_sta_entries\n"
    "_wxe_sta_entries:\n"
    ".set entry, 0\n"
    ".rept 256\n"
    "  .long wxe_sta_first + 16 * entry\n"
    "  .set entry, entry + 1\n"
    ".endr\n"
    ".text\n");
