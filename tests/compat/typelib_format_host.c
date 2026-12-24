// SPDX-License-Identifier: MIT
// Host check of the type library reader: walks every record of the files
// given, then repeats that with damaged copies. Build with
//   gcc -std=c11 -g -O1 -fsanitize=address,undefined -Ilibs/libwxecore/win32
//       tests/compat/typelib_format_host.c libs/libwxecore/win32/typelib_format.c
#include "typelib_format.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static unsigned long failed, types, functions, variables, arguments, values, imports, arrays;
static unsigned sum;
static void span(TlbSpan s) { for (uint32_t i = 0; i < s.bytes; ++i) sum += s.data[i]; }
static void name(const TlbFile *f, uint32_t at) {
    TlbSpan s;
    if (at == TLB_NONE) return;
    if (tlb_name(f, at, &s)) span(s); else ++failed;
}
static void value(const TlbFile *f, uint32_t code) {
    TlbValue v;
    if (code == TLB_NONE) return;
    if (!tlb_value(f, code, &v)) { ++failed; return; }
    if (v.data) span((TlbSpan){v.data, v.bytes});
    ++values;
}
static void desc(const TlbFile *f, uint32_t code, int depth) {
    TlbDesc d;
    TlbArray a;
    TlbImport im;
    if (depth > 16 || !tlb_desc(f, code, &d)) { ++failed; return; }
    if (d.immediate) return;
    if (d.vt == 26 || d.vt == 27) desc(f, d.value, depth + 1);
    else if (d.vt == 28) {
        if (!tlb_array(f, d.value, &a)) { ++failed; return; }
        ++arrays;
        span((TlbSpan){a.bounds, a.dims * 8});
        desc(f, a.element, depth + 1);
    } else if (d.vt == 29) {
        if (d.value & 3) {
            if (tlb_import(f, d.value, &im)) { ++imports; span((TlbSpan){im.file, im.file_bytes}); }
            else ++failed;
        } else if (tlb_local(f, d.value) == TLB_NONE) ++failed;
    }
}
static void walk(const uint8_t *data, uint32_t bytes) {
    TlbFile f;
    TlbSpan s;
    if (!tlb_open(&f, data, bytes)) { ++failed; return; }
    name(&f, f.name);
    if (f.help != TLB_NONE) { if (tlb_string(&f, f.help, &s)) span(s); else ++failed; }
    for (uint32_t i = 0; i < f.count; ++i) {
        TlbType t;
        if (!tlb_type(&f, i, &t)) { ++failed; continue; }
        ++types;
        name(&f, t.name);
        if (t.guid != TLB_NONE) { if (tlb_guid(&f, t.guid)) sum += *tlb_guid(&f, t.guid); else ++failed; }
        if (t.kind == 6) desc(&f, t.link, 0);
        if (t.kind == 5) {
            TlbReference r = {.next = t.link};
            for (uint32_t n = 0; n < t.bases; ++n) if (!tlb_reference(&f, r.next, &r)) { ++failed; break; }
        }
        for (uint32_t n = 0; n < (uint32_t)t.funcs + t.vars; ++n) {
            TlbMember m;
            if (!tlb_member(&f, &t, n, &m)) { ++failed; break; }
            if (m.name == TLB_NONE) ++failed; else name(&f, m.name);
            if (n < t.funcs) {
                TlbFunction fn;
                if (!tlb_function(&m, &fn)) { ++failed; continue; }
                ++functions;
                desc(&f, fn.result, 0);
                for (uint32_t k = 0; k < fn.params; ++k) {
                    TlbArgument a = tlb_argument(&fn, k);
                    ++arguments;
                    desc(&f, a.type, 0);
                    name(&f, a.name);
                    if (a.flags & 0x20) value(&f, a.value);
                }
            } else {
                TlbVariable v;
                if (!tlb_variable(&m, &v)) { ++failed; continue; }
                ++variables;
                desc(&f, v.type, 0);
                if (v.kind == 2) value(&f, v.value);
            }
        }
    }
}
int main(int argc, char **argv) {
    unsigned long wrong = 0;
    srand(1);
    for (int i = 1; i < argc; ++i) {
        FILE *in = fopen(argv[i], "rb");
        if (!in) continue;
        fseek(in, 0, SEEK_END);
        long size = ftell(in);
        rewind(in);
        uint8_t *all = malloc(size ? size : 1);
        size = (long)fread(all, 1, size, in);
        fclose(in);
        long at = 0;
        while (at + 8 < size && memcmp(all + at, "MSFT\2\0\1\0", 8)) ++at;
        if (at + 8 < size) {
            uint32_t bytes = (uint32_t)(size - at);
            failed = 0;
            uint8_t *copy = malloc(bytes);
            memcpy(copy, all + at, bytes);
            walk(copy, bytes);
            if (failed) printf("%s: %lu records rejected\n", argv[i], failed);
            wrong += failed;
            for (int round = 0; bytes < 400000 && round < 40; ++round) {
                memcpy(copy, all + at, bytes);
                for (int k = 0; k < 1 + round * 4; ++k) copy[8 + rand() % (bytes - 8)] = (uint8_t)rand();
                walk(copy, bytes);
            }
            free(copy);
            uint32_t cut = bytes / 2;
            copy = malloc(cut);
            memcpy(copy, all + at, cut);
            walk(copy, cut);
            free(copy);
        }
        free(all);
    }
    printf("types %lu functions %lu variables %lu arguments %lu values %lu imports %lu arrays %lu (%u)\n", types,
           functions, variables, arguments, values, imports, arrays, sum);
    printf(wrong ? "FAILED: %lu\n" : "ok\n", wrong);
    return wrong != 0;
}
