// SPDX-License-Identifier: MIT
// Host test of the compound file format of WXE: storage_host FOLDER COUNT
// writes random files there and reads them back; storage_host -r FILE...
// reads files that may be damaged.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include "storage.h"

static long live;
void *stg_alloc(size_t n) {
    ++live;
    return calloc(1, n ? n : 1);
}
void stg_free(void *p) {
    if (p) --live;
    free(p);
}
u16 wxe_uppercase(u16 c) { return c >= 'a' && c <= 'z' ? (u16)(c - 32) : c; }

typedef struct {
    StgStore base;
    FILE *file;
} HostStore;
static FILE *file_of(StgStore *s) { return ((HostStore *)s)->file; }
static u32 read_at(StgStore *s, u64 at, void *out, u32 n, u32 *done) {
    fseek(file_of(s), (long)at, SEEK_SET);
    *done = (u32)fread(out, 1, n, file_of(s));
    return 0;
}
static u32 write_at(StgStore *s, u64 at, const void *in, u32 n) {
    fseek(file_of(s), (long)at, SEEK_SET);
    return fwrite(in, 1, n, file_of(s)) == n ? 0 : STG_E_WRITE;
}
static u32 get_size(StgStore *s, u64 *n) {
    fseek(file_of(s), 0, SEEK_END);
    *n = (u64)ftell(file_of(s));
    return 0;
}
static u32 set_size(StgStore *s, u64 n) {
    fflush(file_of(s));
    return ftruncate(fileno(file_of(s)), (off_t)n) ? STG_E_FULL : 0;
}
static u32 flush(StgStore *s) { return fflush(file_of(s)) ? STG_E_WRITE : 0; }
static HostStore host_store(const char *path, const char *mode) {
    HostStore s = {{read_at, write_at, get_size, set_size, flush, 0}, fopen(path, mode)};
    if (!s.file) exit(2);
    return s;
}

static int same(StgFile *fa, StgNode *a, StgFile *fb, StgNode *b) {
    StgNode *x = a->children, *y = b->children;
    for (; x && y; x = x->next, y = y->next) {
        if (x->kind != y->kind || stg_order(x->name, y->name) || x->size != y->size || x->state != y->state ||
            memcmp(x->clsid, y->clsid, 16))
            return 0;
        if (x->kind != STG_STREAM) {
            if (!same(fa, x, fb, y)) return 0;
        } else if (stg_load(fa, x) || stg_load(fb, y) || (x->size && memcmp(x->data->bytes, y->data->bytes, x->size)))
            return 0;
    }
    return !x && !y;
}
static void fill(StgNode *parent, int depth, int large) {
    for (int n = rand() % (depth ? 9 : 40); n > 0; --n) {
        u16 name[32] = {0};
        for (int k = 0, l = 1 + rand() % 12; k < l; ++k) name[k] = (u16)"abcXYZ019\5"[rand() % 10];
        if (stg_find(parent, name)) continue;
        int storage = depth < 5 && rand() % 4 == 0;
        StgNode *c = stg_node(storage ? STG_STORAGE : STG_STREAM, name);
        stg_insert(parent, c);
        if (storage) {
            for (int k = 0; k < 16; ++k) c->clsid[k] = (u8)rand();
            c->state = (u32)rand();
            fill(c, depth + 1, large);
            continue;
        }
        u64 size = (u64)(rand() % 5 ? rand() % 9000 : rand() % large);
        if (!size) continue;
        if (stg_resize(c, size)) exit(2);
        for (u64 k = 0; k < size; ++k) c->data->bytes[k] = (u8)rand();
    }
}
static int round_trip(const char *path, int seed) {
    srand((unsigned)seed);
    HostStore s = host_store(path, "w+b");
    u32 shift = seed % 3 ? 9 : 12;
    StgFile file, none = {0};
    StgNode *root = stg_node(STG_ROOT, 0), *again = 0, *copy = stg_node(STG_ROOT, 0), *last = 0;
    fill(root, 0, seed % 20 == 19 ? 9000000 : 200000);
    int ok = !stg_file_write(&s.base, root, shift) && !stg_file_open(&file, &s.base, &again) &&
             same(&none, root, &file, again);
    // Replace the file by a smaller one with a part of the contents.
    ok = ok && !stg_load_all(&file, again);
    if (ok && again->children) {
        StgNode *first = again->children;
        stg_detach(first);
        first->gone = 1;
        stg_node_release(first);
    }
    ok = ok && !stg_copy_children(&file, again, copy) && !stg_file_write(&s.base, copy, shift);
    stg_file_close(&file);
    ok = ok && !stg_file_open(&file, &s.base, &last) && same(&none, copy, &file, last);
    stg_file_close(&file);
    stg_node_release(root);
    stg_node_release(again);
    stg_node_release(copy);
    stg_node_release(last);
    fclose(s.file);
    return ok && !live;
}
static int read_file(const char *path) {
    HostStore s = host_store(path, "rb");
    StgFile file;
    StgNode *root = 0;
    if (!stg_file_open(&file, &s.base, &root)) {
        stg_load_all(&file, root);
        stg_node_release(root);
        stg_file_close(&file);
    }
    fclose(s.file);
    return !live;
}
int main(int argc, char **argv) {
    if (argc < 3) return 2;
    if (!strcmp(argv[1], "-r")) {
        for (int i = 2; i < argc; ++i)
            if (!read_file(argv[i])) return printf("%s failed\n", argv[i]), 1;
        return 0;
    }
    for (int i = 0; i < atoi(argv[2]); ++i) {
        char path[4096];
        snprintf(path, sizeof path, "%s/%d.stg", argv[1], i);
        if (!round_trip(path, i)) return printf("round trip %d failed\n", i), 1;
    }
    return 0;
}
