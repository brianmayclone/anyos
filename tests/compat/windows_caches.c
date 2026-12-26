// SPDX-License-Identifier: MIT
// Both functions for processor information describe the same caches, and they
// fit the processor: each logical one has exactly one of each kind.
// Exit code 0 if all is right, 77 if the processor does not tell its caches.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetLastError(void);
API int GetLogicalProcessorInformation(void *, U *);
API int GetLogicalProcessorInformationEx(U, void *, U *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

typedef struct {
    uint8_t level, ways;
    uint16_t line;
    U size, kind;
} Cache;
typedef struct {
    uintptr_t mask;
    U relation;
    union { Cache cache; uint64_t data[2]; } u;
} Row;
typedef struct {
    U relation, bytes;
    Cache cache;
    uint8_t reserved[18];
    uint16_t groups;
    uintptr_t mask;
    uint16_t group, more[3];
} RowEx;
static uint64_t plain[2048], extended[4096], all[4096];

static int same(const Cache *a, const Cache *b) {
    return a->level == b->level && a->ways == b->ways && a->line == b->line && a->size == b->size && a->kind == b->kind;
}

void mainCRTStartup(void) {
    U bytes = 0, bytes_ex = 0, bytes_all = 0;
    CHECK(!GetLogicalProcessorInformation(0, &bytes) && GetLastError() == 122 && bytes % sizeof(Row) == 0 && bytes <= sizeof plain);
    U less = bytes - 1;
    CHECK(!GetLogicalProcessorInformation(plain, &less) && GetLastError() == 122 && less == bytes && !plain[0]);
    CHECK(GetLogicalProcessorInformation(plain, &bytes));
    if (!GetLogicalProcessorInformationEx(2, 0, &bytes_ex) && GetLastError() == 50) ExitProcess(77);
    CHECK(GetLastError() == 122 && bytes_ex && bytes_ex % sizeof(RowEx) == 0 && bytes_ex <= sizeof extended);
    CHECK(GetLogicalProcessorInformationEx(2, extended, &bytes_ex));

    const Row *rows = (const Row *)plain;
    const RowEx *ex = (const RowEx *)extended;
    uintptr_t cores = 0, seen[5][3] = {{0}};
    U n = 0;
    for (U i = 0; i < bytes / sizeof *rows; ++i) {
        if (rows[i].relation == 0) cores |= rows[i].mask;
        if (rows[i].relation != 2) continue;
        CHECK(n < bytes_ex / sizeof *ex);
        const Cache *c = &rows[i].u.cache;
        CHECK(ex[n].relation == 2 && ex[n].bytes == sizeof *ex && ex[n].groups == 1 && !ex[n].group);
        CHECK(same(&ex[n].cache, c) && ex[n].mask == rows[i].mask && rows[i].mask);
        CHECK(c->level >= 1 && c->level <= 4 && c->kind <= 2 && c->ways);
        CHECK(c->line >= 16 && c->line <= 256 && !(c->line & (c->line - 1)) && c->size >= 4096);
        CHECK(!(seen[c->level][c->kind] & rows[i].mask));
        seen[c->level][c->kind] |= rows[i].mask;
        ++n;
    }
    CHECK(cores && n == bytes_ex / sizeof *ex);
    for (int level = 0; level < 5; ++level)
        for (int kind = 0; kind < 3; ++kind) CHECK(!seen[level][kind] || seen[level][kind] == cores);
    CHECK(seen[1][2] || seen[1][0]); // data or unified, level 1

    // The list of everything contains the same caches.
    CHECK(!GetLogicalProcessorInformationEx(0xffff, 0, &bytes_all) && bytes_all <= sizeof all);
    CHECK(GetLogicalProcessorInformationEx(0xffff, all, &bytes_all));
    U at = 0, found = 0;
    while (at < bytes_all) {
        const RowEx *row = (const RowEx *)((const char *)all + at);
        if (row->relation == 2) {
            CHECK(found < n && same(&row->cache, &ex[found].cache) && row->mask == ex[found].mask);
            ++found;
        }
        CHECK(row->bytes);
        at += row->bytes;
    }
    CHECK(at == bytes_all && found == n);
    ExitProcess(0);
}
