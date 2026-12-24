// SPDX-License-Identifier: MIT
#include "typelib_format.h"

uint32_t tlb_u32(const uint8_t *p) {
    return p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24;
}
uint16_t tlb_u16(const uint8_t *p) { return (uint16_t)(p[0] | p[1] << 8); }

static const uint8_t *inside(TlbSpan s, uint32_t at, uint32_t bytes) {
    return at <= s.bytes && bytes <= s.bytes - at ? s.data + at : NULL;
}

int tlb_open(TlbFile *f, const uint8_t *data, uint32_t bytes) {
    *f = (TlbFile){.file = {data, bytes}};
    if (!data || bytes < 84 || bytes > TLB_MAX_BYTES || tlb_u32(data) != 0x5446534d ||
        tlb_u32(data + 4) != 0x10002) return 0;
    uint32_t format = tlb_u32(data + 20);
    f->system = format & 15;
    f->count = tlb_u32(data + 32);
    // HELPDLL adds a string reference in front of the type offsets.
    f->index = 84 + (format & 0x100 ? 4 : 0);
    if ((f->system != 1 && f->system != 3) || f->count > TLB_MAX_TYPES) return 0;
    uint32_t directory = f->index + 4 * f->count, end = directory + 16 * TLB_SEGMENTS;
    if (end > bytes) return 0;
    for (uint32_t i = 0; i < TLB_SEGMENTS; ++i) {
        uint32_t start = tlb_u32(data + directory + 16 * i), size = tlb_u32(data + directory + 16 * i + 4);
        if (!size || size == TLB_NONE) continue;
        const uint8_t *p = start >= end ? inside(f->file, start, size) : NULL;
        if (!p) return 0;
        f->part[i] = (TlbSpan){p, size};
    }
    if (f->part[TLB_TYPES].bytes / TLB_TYPE_BYTES < f->count) return 0;
    f->guid = tlb_u32(data + 8);
    f->locale = tlb_u32(data + 16);
    f->major = tlb_u16(data + 24);
    f->minor = tlb_u16(data + 26);
    f->flags = tlb_u32(data + 28);
    f->help = tlb_u32(data + 36);
    f->help_context = tlb_u32(data + 44);
    f->name = tlb_u32(data + 56);
    f->help_file = tlb_u32(data + 60);
    f->custom = tlb_u32(data + 64);
    return 1;
}

const uint8_t *tlb_guid(const TlbFile *f, uint32_t at) {
    return at % 24 ? NULL : inside(f->part[TLB_GUIDS], at, 16);
}

int tlb_name(const TlbFile *f, uint32_t at, TlbSpan *out) {
    const uint8_t *p = inside(f->part[TLB_NAMES], at, 12);
    if (!p) return 0;
    uint32_t n = p[8];
    if (!inside(f->part[TLB_NAMES], at + 12, n)) return 0;
    *out = (TlbSpan){p + 12, n};
    return 1;
}

int tlb_string(const TlbFile *f, uint32_t at, TlbSpan *out) {
    const uint8_t *p = inside(f->part[TLB_STRINGS], at, 2);
    if (!p) return 0;
    uint32_t n = tlb_u16(p);
    if (!inside(f->part[TLB_STRINGS], at + 2, n)) return 0;
    *out = (TlbSpan){p + 2, n};
    return 1;
}

uint32_t tlb_local(const TlbFile *f, uint32_t reference) {
    // The records may be stored in another order than their numbers.
    if (reference % TLB_TYPE_BYTES || reference / TLB_TYPE_BYTES >= f->count) return TLB_NONE;
    uint32_t guess = reference / TLB_TYPE_BYTES;
    if (tlb_u32(f->file.data + f->index + 4 * guess) == reference) return guess;
    for (uint32_t i = 0; i < f->count; ++i)
        if (tlb_u32(f->file.data + f->index + 4 * i) == reference) return i;
    return TLB_NONE;
}

int tlb_type(const TlbFile *f, uint32_t number, TlbType *out) {
    if (number >= f->count) return 0;
    const uint8_t *p = inside(f->part[TLB_TYPES], tlb_u32(f->file.data + f->index + 4 * number), TLB_TYPE_BYTES);
    if (!p || (p[0] & 15) > 7) return 0;
    *out = (TlbType){
        .kind = p[0] & 15, .align = tlb_u32(p) >> 11 & 31, .members = tlb_u32(p + 4),
        .funcs = tlb_u16(p + 24), .vars = tlb_u16(p + 26), .guid = tlb_u32(p + 44), .flags = tlb_u32(p + 48),
        .name = tlb_u32(p + 52), .major = tlb_u16(p + 56), .minor = tlb_u16(p + 58), .help = tlb_u32(p + 60),
        .help_context = tlb_u32(p + 68), .custom = tlb_u32(p + 72), .bases = tlb_u16(p + 76),
        .table = tlb_u16(p + 78), .size = tlb_u32(p + 80), .link = tlb_u32(p + 84), .extra = tlb_u32(p + 88)
    };
    return 1;
}

int tlb_import(const TlbFile *f, uint32_t reference, TlbImport *out) {
    const uint8_t *p = (reference & 3) == 1 ? inside(f->part[TLB_IMPORTS], reference & ~3u, 12) : NULL;
    if (!p) return 0;
    uint32_t info = tlb_u32(p), at = tlb_u32(p + 4);
    const uint8_t *q = inside(f->part[TLB_FILES], at, 14);
    if (!q) return 0;
    uint32_t length = tlb_u16(q + 12) >> 2;
    if (!inside(f->part[TLB_FILES], at + 14, length)) return 0;
    *out = (TlbImport){
        .kind = info >> 24 & 15, .by_guid = (info & 0x10000) != 0, .type = tlb_u32(p + 8),
        .library = tlb_u32(q), .locale = tlb_u32(q + 4), .major = tlb_u16(q + 8), .minor = tlb_u16(q + 10),
        .file = q + 14, .file_bytes = length
    };
    return tlb_guid(f, out->library) && (!out->by_guid || tlb_guid(f, out->type));
}

int tlb_reference(const TlbFile *f, uint32_t at, TlbReference *out) {
    const uint8_t *p = at % 16 ? NULL : inside(f->part[TLB_REFS], at, 16);
    if (!p) return 0;
    *out = (TlbReference){tlb_u32(p), tlb_u32(p + 4), tlb_u32(p + 8), tlb_u32(p + 12)};
    return 1;
}

int tlb_member(const TlbFile *f, const TlbType *t, uint32_t number, TlbMember *out) {
    uint32_t total = (uint32_t)t->funcs + t->vars;
    const uint8_t *head = number < total ? inside(f->file, t->members, 4) : NULL;
    if (!head) return 0;
    uint32_t length = tlb_u32(head);
    if (length > f->file.bytes) return 0;
    // Behind the records: identifiers, names and record offsets.
    const uint8_t *block = inside(f->file, t->members + 4, length);
    const uint8_t *tables = block ? inside(f->file, t->members + 4 + length, total * 12) : NULL;
    if (!tables) return 0;
    TlbSpan records = {block, length};
    uint32_t at = tlb_u32(tables + 4 * (2 * total + number));
    const uint8_t *p = inside(records, at, 4);
    if (!p) return 0;
    uint32_t bytes = tlb_u16(p);
    if (bytes < 20 || !inside(records, at, bytes)) return 0;
    *out = (TlbMember){p, bytes, tlb_u32(tables + 4 * number), tlb_u32(tables + 4 * (total + number))};
    if (out->name != TLB_NONE) return 1;
    // The second accessor of a property shares the name of the first one.
    for (uint32_t i = 0; i < total; ++i) {
        uint32_t name = tlb_u32(tables + 4 * (total + i));
        if (name != TLB_NONE && tlb_u32(tables + 4 * i) == out->id) {
            out->name = name;
            break;
        }
    }
    return 1;
}

int tlb_function(const TlbMember *m, TlbFunction *out) {
    const uint8_t *p = m->data;
    if (m->bytes < 24) return 0;
    uint32_t info = tlb_u32(p + 16), params = tlb_u16(p + 20);
    uint32_t tail = params * 12 + (info & 0x1000 ? params * 4 : 0);
    if (tail > m->bytes - 24) return 0;
    uint32_t fixed = m->bytes - tail; // optional attributes end here
#define OPTION(at, none) (fixed >= (at) + 4 ? tlb_u32(p + (at)) : (none))
    *out = (TlbFunction){
        .result = tlb_u32(p + 4), .flags = tlb_u32(p + 8), .offset = tlb_u16(p + 12) & 0xfffe,
        .kind = info & 7, .invoke = info >> 3 & 15, .convention = info >> 8 & 15, .numeric = (info & 0x80) != 0,
        .params = (uint16_t)params, .optional = tlb_u16(p + 22),
        .help_context = OPTION(24, 0), .help = OPTION(28, TLB_NONE), .entry = OPTION(32, TLB_NONE),
        .custom = info & 0x2000000 || fixed >= 52 ? OPTION(48, TLB_NONE) : TLB_NONE,
        .arguments = p + m->bytes - params * 12, .defaults = info & 0x1000 ? p + fixed : NULL
    };
    return 1;
}

TlbArgument tlb_argument(const TlbFunction *fn, uint32_t number) {
    const uint8_t *p = fn->arguments + 12 * number;
    return (TlbArgument){tlb_u32(p), tlb_u32(p + 4), tlb_u32(p + 8),
                         fn->defaults ? tlb_u32(fn->defaults + 4 * number) : TLB_NONE};
}

int tlb_variable(const TlbMember *m, TlbVariable *out) {
    const uint8_t *p = m->data;
    uint32_t fixed = m->bytes;
    if (fixed < 20) return 0;
    *out = (TlbVariable){
        .type = tlb_u32(p + 4), .flags = tlb_u32(p + 8), .kind = tlb_u16(p + 12), .value = tlb_u32(p + 16),
        .help_context = OPTION(20, 0), .help = OPTION(24, TLB_NONE), .custom = OPTION(32, TLB_NONE)
    };
#undef OPTION
    return 1;
}

int tlb_desc(const TlbFile *f, uint32_t code, TlbDesc *out) {
    if (code & 0x80000000) {
        *out = (TlbDesc){code & 0xfff, 0, 1};
        return 1;
    }
    const uint8_t *p = code % 8 ? NULL : inside(f->part[TLB_DESCS], code, 8);
    if (!p) return 0;
    *out = (TlbDesc){tlb_u16(p) & 0xfff, tlb_u32(p + 4), 0};
    return 1;
}

int tlb_array(const TlbFile *f, uint32_t at, TlbArray *out) {
    const uint8_t *p = inside(f->part[TLB_ARRAYS], at, 8);
    if (!p) return 0;
    uint32_t dims = tlb_u16(p + 4);
    // Pairs of element count and lower bound.
    const uint8_t *bounds = dims ? inside(f->part[TLB_ARRAYS], at + 8, dims * 8) : NULL;
    *out = (TlbArray){tlb_u32(p), dims, bounds};
    return bounds != NULL;
}

int tlb_value(const TlbFile *f, uint32_t code, TlbValue *out) {
    if (code == TLB_NONE) return 0;
    if (code & 0x80000000) {
        *out = (TlbValue){.vt = code >> 26 & 31, .immediate = code & 0x3ffffff};
        return 1;
    }
    const uint8_t *p = inside(f->part[TLB_VALUES], code, 2);
    if (!p) return 0;
    uint32_t vt = tlb_u16(p), bytes;
    TlbSpan s = f->part[TLB_VALUES];
    uint32_t at = code + 2;
    switch (vt) {
    case 16: case 17: bytes = 1; break;
    case 2: case 11: case 18: bytes = 2; break;
    case 3: case 4: case 10: case 19: case 22: case 23: bytes = 4; break;
    case 5: case 6: case 7: case 20: case 21: bytes = 8; break;
    case 8: { // counted characters, or no string at all
        const uint8_t *n = inside(s, at, 4);
        if (!n) return 0;
        bytes = tlb_u32(n);
        at += 4;
        if (bytes == TLB_NONE) bytes = 0;
        break;
    }
    default: return 0;
    }
    const uint8_t *data = inside(s, at, bytes);
    *out = (TlbValue){.vt = vt, .data = data, .bytes = bytes};
    return data != NULL;
}
