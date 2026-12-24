// SPDX-License-Identifier: MIT
// SAXXMLReader, MXXMLWriter and SAXAttributes of MSXML 6. Exit 0, or the line.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(U);
API(int) CoInitializeEx(void *, U);
API(int) CoCreateInstance(const void *, void *, U, const void *, void **);
API(int) CreateStreamOnHGlobal(H, int, void **);
API(W *) SysAllocString(const W *);
API(void) SysFreeString(W *);
API(U) SysStringLen(const W *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define CALL(object, slot, types, ...) (((int(__stdcall *) types)((*(void ***)(object))[slot]))(object, ##__VA_ARGS__))
typedef struct { W type, r[3]; union { void *p; W *s; int16_t b; int n; struct { void *a, *b; } two; }; } V;
void *memset(void *to, int value, size_t n) {
    for (size_t i = 0; i < n; ++i) ((volatile char *)to)[i] = (char)value;
    return to;
}
void *memcpy(void *to, const void *from, size_t n) {
    for (size_t i = 0; i < n; ++i) ((volatile char *)to)[i] = ((const char *)from)[i];
    return to;
}
typedef struct { U a; W b, c; unsigned char d[8]; } Id;
#define CLASS(n) {0x88d96a00 + (n), 0xf192, 0x11d4, {0xa6, 0x5f, 0, 0x40, 0x96, 0x32, 0x51, 0xe5}}
static const Id reader_class = CLASS(0x0c), list_class = CLASS(0x0e), writer_class = CLASS(0x0f);
static const Id reader_id = {0xa4f96ed0, 0xf829, 0x476e, {0x81, 0xc0, 0xcd, 0xc7, 0xbd, 0x2a, 0x08, 0x02}};
static const Id writer_id = {0x4d7ff4ba, 0x1565, 0x4ea8, {0x94, 0xe1, 0x6e, 0x72, 0x4a, 0x46, 0xf9, 0x8d}};
static const Id content_id = {0x1545cdfa, 0x9e4e, 0x4497, {0xa8, 0xa4, 0x2b, 0xf7, 0xd0, 0x11, 0x2c, 0x44}};
static const Id sax_list_id = {0xf078abe1, 0x45d2, 0x4832, {0x91, 0xea, 0x44, 0x66, 0xce, 0x2f, 0x25, 0xc9}};
static const Id mx_list_id = {0xf10d27cc, 0x3ec0, 0x415c, {0x8e, 0xd8, 0x77, 0xab, 0x1c, 0x5e, 0x72, 0x62}};

static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int part(const W *s, int n, const W *want) {
    for (int i = 0; i < n; ++i)
        if (s[i] != want[i]) return 0;
    return !want[n];
}
static W *output(void *writer) {
    V v = {0};
    CHECK(!CALL(writer, 8, (void *, V *), &v) && v.type == 8);
    return v.s;
}
static void run(void *reader, const W *text) {
    V v = {.type = 8, .s = SysAllocString(text)};
    CHECK(!CALL(reader, 19, (void *, V), v));
    SysFreeString(v.s);
}

// A handler of our own
static int elements, line, errors, stop;
static void *locator;
static int __stdcall h_query(void *me, const void *iid, void **out) { (void)iid; *out = me; return 0; }
static U __stdcall h_count(void *me) { (void)me; return 1; }
static int __stdcall h_locator(void *me, void *l) { (void)me; locator = l; return 0; }
static int __stdcall h_plain(void *me) { (void)me; return 0; }
static int __stdcall h_map(void *me, const W *p, int pn, const W *u, int un) {
    (void)me;
    CHECK(part(p, pn, L"n") && part(u, un, L"urn:x"));
    return 0;
}
static int __stdcall h_unmap(void *me, const W *p, int pn) { (void)me; CHECK(part(p, pn, L"n")); return 0; }
static int __stdcall h_start(void *me, const W *u, int un, const W *l, int ln, const W *q, int qn, void *list) {
    (void)me;
    if (++elements == stop) return (int)0x80004005;
    if (elements == 2) {
        const W *s;
        int n, i = 9;
        CHECK(part(u, un, L"urn:x") && part(l, ln, L"b") && part(q, qn, L"n:b"));
        CHECK(!CALL(list, 3, (void *, int *), &n) && n == 2);
        CHECK(!CALL(list, 8, (void *, const W *, int, const W *, int, int *), L"urn:x", 5, L"k", 1, &i) && i == 1);
        CHECK(!CALL(list, 15, (void *, const W *, int, const W **, int *), L"z", 1, &s, &n) && part(s, n, L"<1>"));
        CHECK(CALL(list, 9, (void *, const W *, int, int *), L"none", 4, &i) < 0);
        CHECK(!CALL(locator, 4, (void *, int *), &line));
    }
    return 0;
}
static int __stdcall h_end(void *me, const W *u, int un, const W *l, int ln, const W *q, int qn) {
    (void)me, (void)u, (void)un, (void)l, (void)ln, (void)q, (void)qn;
    return 0;
}
static int __stdcall h_text(void *me, const W *s, int n) { (void)me, (void)s, (void)n; return 0; }
static int __stdcall h_pi(void *me, const W *t, int tn, const W *s, int n) {
    (void)me, (void)s, (void)n;
    CHECK(!part(t, tn, L"xml"));
    return 0;
}
static int __stdcall h_error(void *me, void *where, const W *text, int code) {
    (void)me;
    CHECK(where && text && *text && code < 0);
    ++errors;
    return 0;
}
static const void *const handler[] = {h_query, h_count, h_count, h_locator, h_plain, h_plain, h_map, h_unmap,
                                      h_start, h_end, h_text, h_text, h_pi, h_text};
static const void *const error_handler[] = {h_query, h_count, h_count, h_error, h_error, h_error};

void start(void) {
    void *reader, *writer, *content, *stream, *list, *fill;
    CHECK(!CoInitializeEx(0, 2));
    CHECK(!CoCreateInstance(&reader_class, 0, 1, &reader_id, &reader));
    CHECK(!CoCreateInstance(&writer_class, 0, 1, &writer_id, &writer));
    CHECK(!CALL(writer, 0, (void *, const void *, void **), &content_id, &content));
    CHECK(!CALL(reader, 10, (void *, void *), content));
    V v = {.type = 13, .p = writer};
    CHECK(!CALL(reader, 6, (void *, const W *, V), L"http://xml.org/sax/properties/lexical-handler", v));
    CHECK(CALL(reader, 6, (void *, const W *, V), L"unknown", v) == (int)0x80070057);

    // Copied unchanged but for the declaration
    run(reader, L"<?xml version=\"1.0\"?><a x=\"1 &lt; &quot;2&quot;\"><!--c--><b>t &amp; <![CDATA[<&]]></b><e></e><?p d?></a>");
    W *text = output(writer);
    CHECK(same(text, L"<?xml version=\"1.0\" encoding=\"UTF-16\" standalone=\"no\"?>\r\n<a x=\"1 &lt; &quot;2&quot;\">"
                     L"<!--c--><b>t &amp; <![CDATA[<&]]></b><e/><?p d?>\r\n</a>"));
    SysFreeString(text);

    // Without a declaration, indented
    CHECK(!CALL(writer, 17, (void *, int16_t), -1) && !CALL(writer, 13, (void *, int16_t), -1));
    run(reader, L"<a><b><c>t</c><d/></b></a>");
    text = output(writer);
    CHECK(same(text, L"<a>\r\n\t<b>\r\n\t\t<c>t</c>\r\n\t\t<d/>\r\n\t</b>\r\n</a>"));
    SysFreeString(text);

    // Bytes go to a stream, in the encoding of the writer.
    W *name = SysAllocString(L"UTF-8");
    CHECK(!CreateStreamOnHGlobal(0, 1, &stream));
    v.p = stream;
    CHECK(!CALL(writer, 17, (void *, int16_t), 0) && !CALL(writer, 13, (void *, int16_t), 0));
    CHECK(!CALL(writer, 7, (void *, V), v) && !CALL(writer, 9, (void *, W *), name));
    run(reader, L"<a>\x00e4</a>");
    static const char want[] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\r\n<a>\xc3\xa4</a>";
    char bytes[200];
    U got = 0;
    CHECK(!CALL(stream, 5, (void *, int64_t, U, void *), 0, 0, 0));
    CHECK(CALL(stream, 3, (void *, void *, U, U *), bytes, sizeof bytes, &got) >= 0 && got == sizeof want - 1);
    for (U i = 0; i < got; ++i) CHECK(bytes[i] == want[i]);
    // and the reader takes a stream as well.
    v = (V){0};
    CHECK(!CALL(writer, 7, (void *, V), v) && !CALL(stream, 5, (void *, int64_t, U, void *), 0, 0, 0));
    v = (V){.type = 13, .p = stream};
    CHECK(!CALL(reader, 19, (void *, V), v));
    text = output(writer);
    CHECK(SysStringLen(text) == sizeof want - 2 + 1);
    SysFreeString(text);

    // Events of a document with namespaces, and one that the handler stops
    const void *const *events = handler, *const *failures = error_handler;
    CHECK(!CALL(reader, 10, (void *, void *), &events) && !CALL(reader, 14, (void *, void *), &failures));
    run(reader, L"<a xmlns:n='urn:x'>\n\n<n:b z='&lt;1&gt;' n:k='2'/></a>");
    CHECK(elements == 2 && line == 3 && !errors);
    elements = 0;
    stop = 1;
    v = (V){.type = 8, .s = SysAllocString(L"<a><b/></a>")};
    CHECK(CALL(reader, 19, (void *, V), v) == (int)0x80004005 && elements == 1 && !errors);
    stop = 0;
    v.s = SysAllocString(L"<a><b></a>");
    CHECK(CALL(reader, 19, (void *, V), v) < 0 && errors == 1);
    v.s = SysAllocString(L"<q:a/>");
    CHECK(CALL(reader, 19, (void *, V), v) < 0 && errors == 2);
    CHECK(CALL(reader, 20, (void *, const W *), L"C:\\no such file.xml") == (int)0x80070002);

    // A list of attributes that the program fills
    CHECK(!CoCreateInstance(&list_class, 0, 1, &mx_list_id, &fill));
    CHECK(!CALL(fill, 0, (void *, const void *, void **), &sax_list_id, &list));
    W *e = SysAllocString(L""), *k = SysAllocString(L"k"), *value = SysAllocString(L"v");
    CHECK(!CALL(fill, 7, (void *, W *, W *, W *, W *, W *), e, k, k, e, value));
    CHECK(!CALL(fill, 7, (void *, W *, W *, W *, W *, W *), e, value, value, e, k));
    CHECK(!CALL(fill, 10, (void *, int), 0) && CALL(fill, 10, (void *, int), 1) < 0);
    CHECK(!CALL(content, 4, (void *)));
    CHECK(!CALL(content, 8, (void *, const W *, int, const W *, int, const W *, int, void *), L"", 0, L"r", 1, L"r", 1, list));
    CHECK(!CALL(content, 9, (void *, const W *, int, const W *, int, const W *, int), L"", 0, L"r", 1, L"r", 1));
    text = output(writer);
    CHECK(same(text + SysStringLen(text) - 10, L"<r v=\"k\"/>"));
    SysFreeString(text);
    // The qualified name is enough, but it has to be there.
    CHECK(!CALL(content, 4, (void *)));
    CHECK(!CALL(content, 8, (void *, const W *, int, const W *, int, const W *, int, void *), 0, 0, 0, 0, L"p:r", 3, 0));
    CHECK(CALL(content, 8, (void *, const W *, int, const W *, int, const W *, int, void *), 0, 0, 0, 0, 0, 0, 0) == (int)0x80070057);
    CHECK(!CALL(content, 9, (void *, const W *, int, const W *, int, const W *, int), 0, 0, 0, 0, L"p:r", 3));
    text = output(writer);
    CHECK(same(text + SysStringLen(text) - 6, L"<p:r/>"));
    ExitProcess(0);
}
