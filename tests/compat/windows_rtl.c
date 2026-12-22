// SPDX-License-Identifier: MIT
// Counted strings, name patterns, NT paths and ordered tables of ntdll.
#include <stdint.h>
#include <stddef.h>
typedef uint16_t u16;
typedef struct { u16 length, capacity; u16 *buffer; } String;
typedef struct Links { struct Links *parent, *left, *right; signed char balance; } Links;
typedef struct Table {
    Links root; void *ordered; unsigned index, count, depth; void *restart; unsigned deletions;
    void *compare, *allocate, *release, *context;
} Table;
#define IMPORT(type) __declspec(dllimport) type __stdcall
IMPORT(void) ExitProcess(unsigned);
IMPORT(void) RtlInitUnicodeString(String *, const u16 *);
IMPORT(void) RtlCopyUnicodeString(String *, const String *);
IMPORT(void) RtlFreeUnicodeString(String *);
IMPORT(long) RtlCompareUnicodeString(const String *, const String *, uint8_t);
IMPORT(uint8_t) RtlEqualUnicodeString(const String *, const String *, uint8_t);
IMPORT(uint8_t) RtlPrefixUnicodeString(const String *, const String *, uint8_t);
IMPORT(unsigned) RtlIntegerToUnicodeString(unsigned, unsigned, String *);
IMPORT(uint8_t) RtlIsNameInExpression(const String *, const String *, uint8_t, const u16 *);
IMPORT(void *) RtlGetCurrentPeb(void);
IMPORT(uint8_t) RtlDosPathNameToNtPathName_U(const u16 *, String *, u16 **, void *);
IMPORT(void) RtlInitializeGenericTableAvl(Table *, void *, void *, void *, void *);
IMPORT(void *) RtlInsertElementGenericTableAvl(Table *, const void *, unsigned, uint8_t *);
IMPORT(void *) RtlLookupElementGenericTableAvl(Table *, const void *);
IMPORT(uint8_t) RtlDeleteElementGenericTableAvl(Table *, const void *);
IMPORT(void *) RtlEnumerateGenericTableAvl(Table *, uint8_t);
IMPORT(void *) RtlEnumerateGenericTableWithoutSplayingAvl(Table *, void **);
IMPORT(uint8_t) RtlIsGenericTableEmptyAvl(Table *);

static int same(const String *s, const u16 *want) {
    unsigned n = 0;
    while (want[n]) ++n;
    if (s->length != 2 * n) return 0;
    while (n--) if (s->buffer[n] != want[n]) return 0;
    return 1;
}
static int match(const u16 *pattern, const u16 *name) {
    String p, n;
    RtlInitUnicodeString(&p, pattern);
    RtlInitUnicodeString(&n, name);
    return RtlIsNameInExpression(&p, &n, 1, NULL);
}
static int strings(void) {
    static u16 longest[40000];
    u16 space[8];
    String a, b, c;
    a.length = a.capacity = 9;
    RtlInitUnicodeString(&a, NULL);
    if (a.length || a.capacity || a.buffer) return 1;
    RtlInitUnicodeString(&a, L"Caf\u00e9");
    if (a.length != 8 || a.capacity != 10 || !a.buffer) return 2;
    for (unsigned i = 0; i < 39999; ++i) longest[i] = 'x';
    RtlInitUnicodeString(&b, longest);
    if (b.length != 0xfffc || b.capacity != 0xfffe) return 3;
    RtlInitUnicodeString(&b, L"CAF\u00c9 au lait");
    if (RtlEqualUnicodeString(&a, &b, 1) || !RtlPrefixUnicodeString(&a, &b, 1) ||
        RtlPrefixUnicodeString(&a, &b, 0) || RtlPrefixUnicodeString(&b, &a, 1)) return 4;
    if (RtlCompareUnicodeString(&a, &b, 1) >= 0 || RtlCompareUnicodeString(&a, &b, 0) <= 0 ||
        RtlCompareUnicodeString(&a, &a, 0)) return 5;
    c.buffer = space;
    c.length = 0;
    c.capacity = 10;
    space[5] = 0x7777;
    RtlCopyUnicodeString(&c, &b);
    if (c.length != 10 || space[4] != ' ' || space[5] != 0x7777) return 6;
    RtlCopyUnicodeString(&c, &a);
    if (!same(&c, L"Caf\u00e9") || space[4]) return 7;
    RtlCopyUnicodeString(&c, NULL);
    if (c.length) return 8;
    if (RtlIntegerToUnicodeString(48879, 16, &c) || !same(&c, L"BEEF") || space[4] ||
        RtlIntegerToUnicodeString(54321, 0, &c) || !same(&c, L"54321") || space[5] != 0x7777 ||
        RtlIntegerToUnicodeString(123456, 10, &c) != 0x80000005 ||
        RtlIntegerToUnicodeString(1, 7, &c) != 0xc000000d) return 9;
    if (!match(L"*", L"a.b") || !match(L"*.DOC", L"Brief.doc") || match(L"*.DOC", L"Brief.docx") ||
        !match(L"B?IEF*", L"brief") || match(L"BRIEF?", L"brief") || !match(L"*A*B", L"xaab") ||
        match(L"*", L"") || !match(L"", L"")) return 10;
    // DOS wildcards: < up to the last period, > optional, " period or end.
    if (!match(L"<.TXT", L"a.b.txt") || match(L"<", L"a.txt") || !match(L"A>>>", L"ab") ||
        !match(L"A>>.C", L"a.c") || !match(L"README\"", L"readme") || !match(L"README\"*", L"readme.md") ||
        match(L"README\"", L"readmes")) return 11;
    void *peb;
#ifdef _M_IX86
    __asm__("movl %%fs:0x30, %0" : "=r"(peb));
#else
    __asm__("movq %%gs:0x60, %0" : "=r"(peb));
#endif
    return !peb || RtlGetCurrentPeb() != peb ? 12 : 0;
}
static int paths(void) {
    static const struct { const u16 *dos, *nt, *part; } rows[] = {
        {L"C:\\Dir\\x\\..\\File.txt", L"\\??\\C:\\Dir\\File.txt", L"File.txt"},
        {L"C:/Dir/", L"\\??\\C:\\Dir\\", NULL},
        {L"\\\\server\\share\\f", L"\\??\\UNC\\server\\share\\f", L"f"},
        {L"\\\\?\\C:\\a\\..\\b", L"\\??\\C:\\a\\..\\b", L"b"},
        {L"\\\\.\\pipe\\name", L"\\??\\pipe\\name", L"name"},
    };
    for (unsigned i = 0; i < sizeof rows / sizeof *rows; ++i) {
        String s, part;
        u16 *file = (u16 *)1;
        if (!RtlDosPathNameToNtPathName_U(rows[i].dos, &s, &file, NULL)) return 20 + i;
        if (!same(&s, rows[i].nt) || s.capacity != s.length + 2 || s.buffer[s.length / 2]) return 30 + i;
        RtlInitUnicodeString(&part, file);
        if (!file != !rows[i].part || (file && !same(&part, rows[i].part))) return 40 + i;
        RtlFreeUnicodeString(&s);
        if (s.buffer) return 50;
    }
    String s;
    return RtlDosPathNameToNtPathName_U(L"", &s, NULL, NULL) ? 51 : 0;
}

static uintptr_t memory[4096];
static unsigned used, live;
static int __stdcall compare(Table *t, const void *a, const void *b) {
    unsigned x = *(const unsigned *)a, y = *(const unsigned *)b;
    return t->context != memory || x == y ? 2 : x > y; // less 0, greater 1, equal 2
}
static void *__stdcall allocate(Table *t, unsigned n) {
    n = (n + sizeof *memory - 1) / sizeof *memory;
    if (t->context != memory || used + n > 4096) return NULL;
    ++live;
    used += n;
    return memory + used - n;
}
static void __stdcall release(Table *t, void *p) {
    (void)t;
    live -= p != NULL;
}
static int depth(const Links *n, const Links *parent) {
    if (!n) return 0;
    int l = depth(n->left, n), r = depth(n->right, n);
    if (n->parent != parent || l < 0 || r < 0 || r - l > 1 || l - r > 1 || n->balance != r - l) return -1;
    return 1 + (l > r ? l : r);
}
static int sound(const Table *t, unsigned count) {
    return t->count == count && live == count && depth(t->root.right, &t->root) == (int)t->depth;
}
static int tables(void) {
    static Table t;
    enum { N = 211 };
    struct { unsigned key, value; } item, *p;
    uint8_t created;
    RtlInitializeGenericTableAvl(&t, compare, allocate, release, memory);
    if (!RtlIsGenericTableEmptyAvl(&t) || RtlEnumerateGenericTableAvl(&t, 1)) return 60;
    for (unsigned i = 0; i < N; ++i) {
        item.key = i * 73 % N;
        item.value = ~item.key;
        p = RtlInsertElementGenericTableAvl(&t, &item, sizeof item, &created);
        if (!p || !created || p->key != item.key || p->value != item.value || !sound(&t, i + 1)) return 61;
    }
    item.value = 5;
    p = RtlInsertElementGenericTableAvl(&t, &item, sizeof item, &created);
    if (!p || created || p->value != ~item.key || !sound(&t, N) || t.depth > 10) return 62;
    unsigned next = 0;
    for (p = RtlEnumerateGenericTableAvl(&t, 1); p; p = RtlEnumerateGenericTableAvl(&t, 0)) {
        if (p->key != next++) return 63;
        // Removing the current element does not disturb the enumeration.
        if (p->key % 3 == 0 && !RtlDeleteElementGenericTableAvl(&t, &(unsigned){p->key})) return 64;
        if (!sound(&t, N - (next + 2) / 3)) return 65;
    }
    if (next != N) return 66;
    for (unsigned i = 0; i < N; ++i) {
        p = RtlLookupElementGenericTableAvl(&t, &i);
        if (!p != !(i % 3) || (p && p->value != ~i)) return 67;
    }
    void *at = NULL;
    for (next = 0; (p = RtlEnumerateGenericTableWithoutSplayingAvl(&t, &at)); ++next)
        if (p->key != next / 2 * 3 + 1 + next % 2) return 68;
    if (next != t.count) return 69;
    for (unsigned i = 0; i < N; ++i) {
        unsigned key = i * 101 % N;
        if (RtlDeleteElementGenericTableAvl(&t, &key) != (key % 3 != 0) || !sound(&t, live)) return 70;
    }
    return RtlIsGenericTableEmptyAvl(&t) && !live ? 0 : 71;
}
void mainCRTStartup(void) {
    int error = strings();
    if (!error) error = paths();
    if (!error) error = tables();
    ExitProcess(error);
}
