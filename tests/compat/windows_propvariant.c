// SPDX-License-Identifier: MIT
// PropVariantCopy and PropVariantClear for every kind of value a document
// keeps, above all lists: Office saves the titles of slides as one.
typedef unsigned U;
typedef unsigned short W;
typedef unsigned long long Q;
#ifdef _WIN64
typedef Q P;
#else
typedef U P;
#endif
#define API __declspec(dllimport)
API void __stdcall ExitProcess(U);
API U __stdcall PropVariantClear(void *);
API U __stdcall PropVariantCopy(void *, const void *);
API U __stdcall FreePropVariantArray(U, void *);
API void *__stdcall CoTaskMemAlloc(P);
API W *__stdcall SysAllocString(const W *);
API U __stdcall SysStringLen(const W *);
API void __stdcall CoTaskMemFree(void *);
API U __stdcall PropVariantToInt32(const void *, int *);
API U __stdcall PropVariantToUInt32(const void *, U *);
API U __stdcall PropVariantToInt64(const void *, long long *);
API U __stdcall PropVariantToUInt64(const void *, Q *);
API U __stdcall PropVariantGetElementCount(const void *);
API U __stdcall PropVariantGetStringElem(const void *, U, W **);

typedef struct { W type, pad[3]; union { Q bits; void *data; struct { U count; void *items; } list; }; } V;
#define CHECK(code, ok) do { if (!(ok)) ExitProcess(code); } while (0)
enum { VEC = 0x1000 };
#define BAD 0x80030057u

static U refs = 1;
static U __stdcall no_query(void *o, void *i, void **p) { (void)o, (void)i; *p = 0; return 0x80004002u; }
static U __stdcall add(void *o) { (void)o; return ++refs; }
static U __stdcall drop(void *o) { (void)o; return --refs; }
static const void *const methods[] = {no_query, add, drop};
static const void *const *object = methods;

static int same(const void *a, const void *b, U n) {
    const char *x = a, *y = b;
    while (n--) if (*x++ != *y++) return 0;
    return 1;
}
static int empty(const V *v) { static const V none; return same(v, &none, sizeof none); }

// Numbers of any width and in texts, and the texts of a list.
static void convert(void) {
    int i;
    U u;
    long long l;
    Q q;
    W *text = 0;
    V a = {.type = 16, .bits = 0xfe};
    CHECK(40, !PropVariantToInt32(&a, &i) && i == -2 && !PropVariantToInt64(&a, &l) && l == -2);
    u = 5;
    CHECK(41, PropVariantToUInt32(&a, &u) >> 31 && !u && PropVariantToUInt64(&a, &q) >> 31);
    a = (V){.type = 19, .bits = 0xffffffffu};
    CHECK(42, PropVariantToInt32(&a, &i) >> 31 && !PropVariantToUInt32(&a, &u) && u == ~0u && !PropVariantToInt64(&a, &l) && l == 0xffffffffll);
    a = (V){.type = 21, .bits = ~0ull};
    CHECK(43, PropVariantToInt64(&a, &l) >> 31 && !PropVariantToUInt64(&a, &q) && q == ~0ull);
    a = (V){.type = 31, .data = L" -9223372036854775808 "};
    CHECK(44, !PropVariantToInt64(&a, &l) && l == (long long)(1ull << 63));
    a = (V){.type = 30, .data = "0x10"};
    CHECK(45, !PropVariantToUInt32(&a, &u) && u == 16);
    a.data = "12 Folien";
    CHECK(46, PropVariantToUInt32(&a, &u) >> 31);
    a = (V){0};
    CHECK(47, !PropVariantToInt32(&a, &i) && !i && !PropVariantGetElementCount(&a));
    a.type = 9;
    CHECK(48, PropVariantToInt32(&a, &i) >> 31 && PropVariantGetElementCount(&a) == 1);
    static const W *const names[] = {L"Anna", L"Bj\u00f6rn"};
    a = (V){.type = VEC | 31, .list = {2, (void *)names}};
    CHECK(49, PropVariantGetElementCount(&a) == 2 && !PropVariantGetStringElem(&a, 1, &text) && text != names[1] && same(text, names[1], 12));
    CoTaskMemFree(text);
    CHECK(50, PropVariantGetStringElem(&a, 2, &text) >> 31 && !text);
    a = (V){.type = 31, .data = L"Titel"};
    CHECK(51, !PropVariantGetStringElem(&a, 0, &text) && same(text, L"Titel", 12));
    CoTaskMemFree(text);
}

void start(void) {
    V a = {0}, b;
    // Texts and blocks become the copy's own.
    a.type = 30, a.data = "Titel";
    CHECK(1, !PropVariantCopy(&b, &a) && b.type == 30 && b.data != a.data && same(b.data, "Titel", 6));
    CHECK(2, !PropVariantClear(&b) && empty(&b));
    a.type = 31, a.data = L"\u00dcbersicht";
    CHECK(3, !PropVariantCopy(&b, &a) && b.data != a.data && same(b.data, L"\u00dcbersicht", 20) && !PropVariantClear(&b));
    a.type = 65, a.list.count = 3, a.list.items = "xyz";
    CHECK(4, !PropVariantCopy(&b, &a) && b.list.count == 3 && b.list.items != a.list.items && same(b.list.items, "xyz", 3));
    CHECK(5, !PropVariantClear(&b) && empty(&b));
    // Objects are counted.
    a.type = 66, a.bits = 0, a.data = &object;
    CHECK(6, !PropVariantCopy(&b, &a) && refs == 2 && !PropVariantClear(&b) && refs == 1);
    // A picture: format and bytes.
    struct { U bytes, format; const void *data; } clip = {8, 0xffffffffu, "wmf!"}, *got = 0;
    a.type = 71, a.data = &clip;
    CHECK(7, !PropVariantCopy(&b, &a) && (got = b.data) != &clip && got->bytes == 8 && got->format == ~0u);
    CHECK(8, got->data != clip.data && same(got->data, "wmf!", 4) && !PropVariantClear(&b) && empty(&b));
    // Lists of numbers, texts and values of several types.
    static const U numbers[] = {3, 1, 4};
    a = (V){.type = VEC | 3, .list = {3, (void *)numbers}};
    CHECK(9, !PropVariantCopy(&b, &a) && b.type == (VEC | 3) && b.list.count == 3 && b.list.items != numbers && same(b.list.items, numbers, 12));
    CHECK(10, !PropVariantClear(&b) && empty(&b));
    static const char *const titles[] = {"Folie 1", "Folie 2"};
    a = (V){.type = VEC | 30, .list = {2, (void *)titles}};
    CHECK(11, !PropVariantCopy(&b, &a) && ((char **)b.list.items)[1] != titles[1] && same(((char **)b.list.items)[1], "Folie 2", 8));
    CHECK(12, !PropVariantClear(&b) && empty(&b));
    V pairs[4] = {{.type = 30, .data = "Design"}, {.type = 3, .bits = 1}, {.type = 8}, {.type = VEC | 30, .list = {2, (void *)titles}}};
    pairs[2].data = SysAllocString(L"Folientitel");
    a = (V){.type = VEC | 12, .list = {4, pairs}};
    CHECK(13, !PropVariantCopy(&b, &a));
    V *in = b.list.items;
    CHECK(14, in[0].type == 30 && same(in[0].data, "Design", 7) && in[1].type == 3 && in[1].bits == 1);
    CHECK(15, in[2].type == 8 && in[2].data != pairs[2].data && SysStringLen(in[2].data) == 11);
    CHECK(16, in[3].type == (VEC | 30) && same(((char **)in[3].list.items)[0], "Folie 1", 8));
    CHECK(17, !PropVariantClear(&b) && empty(&b));
    a = (V){.type = VEC | 31};
    CHECK(18, !PropVariantCopy(&b, &a) && b.type == (VEC | 31) && !b.list.count && !PropVariantClear(&b));
    // An array of values is released as a whole.
    V *many = CoTaskMemAlloc(2 * sizeof(V));
    CHECK(19, many && !PropVariantCopy(&many[0], &pairs[3]) && !PropVariantCopy(&many[1], &pairs[2]));
    CHECK(20, !FreePropVariantArray(2, many) && empty(&many[0]) && empty(&many[1]));
    // Unknown types stay as they are.
    a = (V){.type = 0xffff, .bits = 7};
    CHECK(21, PropVariantClear(&a) == BAD && a.type == 0xffff && a.bits == 7);
    a = (V){.type = VEC | 9, .list = {1, &object}};
    CHECK(22, PropVariantCopy(&b, &a) == BAD && PropVariantClear(&a) == BAD);
    CHECK(23, !PropVariantClear(0));
    convert();
    ExitProcess(0);
}
