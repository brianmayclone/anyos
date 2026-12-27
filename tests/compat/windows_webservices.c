// SPDX-License-Identifier: MIT
// XML reader, writer and descriptions of webservices.dll. Exit code 0 means
// success, any other number names the failed check.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uint64_t Q;
#define IMPORT __declspec(dllimport)
IMPORT void ExitProcess(U);
typedef struct { U n; const char *p; void *dictionary; U id; } X;
typedef struct { U n; W *p; } S;
typedef struct { U n; unsigned char *p; } B;
typedef struct { U id; void *value; U size; } P;
typedef struct { U mapping; const X *local, *ns; U type; const void *d; U offset, options; const void *def; U count; const X *ilocal, *ins; const void *range; } F;
typedef struct D { U size, align; const F *const *fields; U count; const X *tl, *tn; const struct D *parent; const struct D *const *sub; U subs, options; } D;
typedef struct { Q ticks; U format; } T;
IMPORT int WsCreateError(const P *, U, void **);
IMPORT void WsFreeError(void *);
IMPORT int WsResetError(void *);
IMPORT int WsGetErrorProperty(void *, U, void *, U);
IMPORT int WsGetErrorString(void *, U, S *);
IMPORT int WsCreateHeap(size_t, size_t, const P *, U, void **, void *);
IMPORT void WsFreeHeap(void *);
IMPORT int WsResetHeap(void *, void *);
IMPORT int WsAlloc(void *, size_t, void **, void *);
IMPORT int WsCreateReader(const P *, U, void **, void *);
IMPORT void WsFreeReader(void *);
IMPORT int WsSetInput(void *, const void *, const void *, const P *, U, void *);
IMPORT int WsSetInputToBuffer(void *, void *, const P *, U, void *);
IMPORT int WsFillReader(void *, U, const void *, void *);
IMPORT int WsReadNode(void *, void *);
IMPORT int WsSkipNode(void *, void *);
IMPORT int WsGetReaderNode(void *, const U **, void *);
IMPORT int WsReadToStartElement(void *, const X *, const X *, int *, void *);
IMPORT int WsReadStartElement(void *, void *);
IMPORT int WsReadEndElement(void *, void *);
IMPORT int WsFindAttribute(void *, const X *, const X *, int, U *, void *);
IMPORT int WsReadStartAttribute(void *, U, void *);
IMPORT int WsReadEndAttribute(void *, void *);
IMPORT int WsReadChars(void *, W *, U, U *, void *);
IMPORT int WsReadBytes(void *, void *, U, U *, void *);
IMPORT int WsReadType(void *, U, U, const void *, U, void *, void *, U, void *);
IMPORT int WsReadXmlBuffer(void *, void *, void **, void *);
IMPORT int WsCreateWriter(const P *, U, void **, void *);
IMPORT void WsFreeWriter(void *);
IMPORT int WsSetOutput(void *, const void *, const void *, const P *, U, void *);
IMPORT int WsWriteStartElement(void *, const X *, const X *, const X *, void *);
IMPORT int WsWriteEndElement(void *, void *);
IMPORT int WsWriteStartAttribute(void *, const X *, const X *, const X *, int, void *);
IMPORT int WsWriteEndAttribute(void *, void *);
IMPORT int WsWriteChars(void *, const W *, U, void *);
IMPORT int WsWriteBytes(void *, const void *, U, void *);
IMPORT int WsWriteType(void *, U, U, const void *, U, const void *, U, void *);
IMPORT int WsWriteXmlBuffer(void *, void *, void *);
IMPORT int WsGetWriterProperty(void *, U, void *, U, void *);
IMPORT int WsDateTimeToFileTime(const T *, U *, void *);
IMPORT int WsFileTimeToDateTime(const U *, T *, void *);
IMPORT int WsXmlStringEquals(const X *, const X *, void *);

#define N(s) {sizeof(s) - 1, s, 0, 0}
#define CHECK(n, c) do { if (!(c)) ExitProcess(n); } while (0)
enum { FORMAT = (int)0x803d0000, OPERATION = (int)0x803d0003, QUOTA = (int)0x803d0008, ARG = (int)0x80070057 };
int _fltused;
static void *error, *heap, *reader, *writer;
static const struct { U type, charset; } text = {1, 0};

static U len(const char *s) { U n = 0; while (s[n]) ++n; return n; }
static int input_n(const void *p, U n) {
    const struct { U type; const void *p; U n; } in = {1, p, n};
    int hr = WsSetInput(reader, &text, &in, 0, 0, error);
    return hr ? hr : WsFillReader(reader, n, 0, error);
}
static int input(const char *s) { return input_n(s, len(s)); }
static int output(void) {
    const U out = 1;
    const struct { U type, charset; } utf8 = {1, 1};
    return WsSetOutput(writer, &utf8, &out, 0, 0, error);
}
static int written(const char *want) {
    B b;
    if (WsGetWriterProperty(writer, 9, &b, sizeof b, error) || b.n != len(want)) return 0;
    for (U j = 0; j < b.n; ++j) if (b.p[j] != (unsigned char)want[j]) return 0;
    return 1;
}
static int wide(const W *p, U n, const char *s) {
    if (n != len(s)) return 0;
    for (U j = 0; j < n; ++j) if (p[j] != (unsigned char)s[j]) return 0;
    return 1;
}
static U type(void) {
    const U *node = 0;
    return WsGetReaderNode(reader, &node, error) ? 0 : *node;
}
// Every node of a broken document until the reader reports it.
static int broken(const char *s) {
    int hr = input(s);
    for (U j = 0; !hr && j < 50; ++j) hr = type() == 8 ? 1 : WsReadNode(reader, error);
    return hr == FORMAT;
}

static const X none = N(""), ns = N("urn:a"), other = N("urn:b");
static const X n_id = N("id"), n_name = N("name"), n_size = N("size"), n_items = N("items"), n_item = N("item"), n_when = N("when"),
               n_data = N("data"), n_kind = N("kind"), n_big = N("big"), n_small = N("small"), n_root = N("root"),
               n_float = N("ratio"), n_guid = N("guid");
typedef struct { int id; W *name; int *size; S *items; U count; T when; B data; int kind; void *rest; double ratio; unsigned char guid[16]; } Root;
static const struct { int value; const X *name; } kinds[] = {{7, &n_small}, {9, &n_big}};
static const struct { const void *v; U n, max; U *indices; } kind_list = {kinds, 2, 5, 0};
static const F fields[] = {
    {1, &n_id, &none, 3, 0, offsetof(Root, id), 0, 0, 0, 0, 0, 0},
    {2, &n_name, &ns, 17, 0, offsetof(Root, name), 1, 0, 0, 0, 0, 0},
    {2, &n_size, &ns, 3, 0, offsetof(Root, size), 3, 0, 0, 0, 0, 0},
    {3, &n_items, &ns, 16, 0, offsetof(Root, items), 0, 0, offsetof(Root, count), &n_item, &ns, 0},
    {2, &n_when, &ns, 12, 0, offsetof(Root, when), 0, 0, 0, 0, 0, 0},
    {2, &n_data, &ns, 18, 0, offsetof(Root, data), 0, 0, 0, 0, 0, 0},
    {2, &n_kind, &ns, 31, &kind_list, offsetof(Root, kind), 0, 0, 0, 0, 0, 0},
    {2, &n_float, &ns, 10, 0, offsetof(Root, ratio), 0, 0, 0, 0, 0, 0},
    {2, &n_guid, &ns, 14, 0, offsetof(Root, guid), 0, 0, 0, 0, 0, 0},
    {9, 0, 0, 21, 0, offsetof(Root, rest), 2, 0, 0, 0, 0, 0},
};
static const F *const list[] = {fields, fields + 1, fields + 2, fields + 3, fields + 4, fields + 5, fields + 6, fields + 7, fields + 8, fields + 9};
static const D root = {sizeof(Root), 8, list, 10, 0, 0, 0, 0, 0, 0};
static const D loose = {sizeof(Root), 8, list, 10, 0, 0, 0, 0, 0, 6};
#define BODY "<name>a &lt; <![CDATA[<b>]]><!-- no --> \xc3\xa4</name><size>-12</size><items><item>x</item><item/></items>" \
    "<when>2004-02-29T12:30:15.5+01:00</when><data>AQID BA==</data><kind>big</kind><ratio>0.1</ratio>" \
    "<guid>00112233-4455-6677-8899-aabbccddeeff</guid>"
static const char document[] = "\xef\xbb\xbf<?xml version='1.0'?>\r\n<!-- c --><p:root id=' 42 ' xmlns:p='urn:a' xmlns='urn:a'>\n " BODY
    "<q:rest xmlns:q='urn:b' q:z='&#65;'>t<p:u/></q:rest></p:root>";

static void structures(void) {
    Root *r = 0, copy;
    int found = 0;
    CHECK(10, !input(document));
    CHECK(11, !WsReadToStartElement(reader, &n_root, &ns, &found, error) && found);
    CHECK(12, !WsReadToStartElement(reader, &n_root, &other, &found, error) && !found);
    CHECK(13, !WsReadType(reader, 1, 26, &root, 2, heap, &r, sizeof r, error) && r);
    CHECK(14, r->id == 42 && r->name[0] == 'a' && r->name[2] == '<' && r->name[4] == '<' && r->name[5] == 'b' && r->name[7] == ' ' && r->name[8] == 0xe4 && !r->name[9]);
    CHECK(15, r->size && *r->size == -12 && r->count == 2 && wide(r->items[0].p, r->items[0].n, "x") && !r->items[1].n);
    U ft[2];
    CHECK(16, !WsDateTimeToFileTime(&r->when, ft, error) && r->when.format == 1 && ((Q)ft[1] << 32 | ft[0]) == 127225278155000000ull);
    CHECK(17, r->data.n == 4 && r->data.p[0] == 1 && r->data.p[3] == 4 && r->kind == 9 && r->ratio == 0.1 && r->guid[0] == 0x33 && r->guid[15] == 0xff);
    CHECK(18, r->rest && type() == 8 && WsReadNode(reader, error) == FORMAT);

    // Write it, read it back, write it again.
    CHECK(20, !output() && !WsWriteStartElement(writer, 0, &n_root, &ns, error));
    CHECK(21, !WsWriteType(writer, 1, 26, &root, 2, &r, sizeof r, error) && !WsWriteEndElement(writer, error));
    static const char want[] = "<root id=\"42\" xmlns=\"urn:a\"><name>a &lt; &lt;b&gt; \xc3\xa4</name><size>-12</size><items><item>x</item><item></item></items>"
        "<when>2004-02-29T11:30:15.5Z</when><data>AQIDBA==</data><kind>big</kind><ratio>0.1</ratio><guid>00112233-4455-6677-8899-aabbccddeeff</guid>"
        "<q:rest q:z=\"A\" xmlns:q=\"urn:b\" xmlns:p=\"urn:a\">t<p:u/></q:rest></root>";
    CHECK(22, written(want));
    CHECK(23, !input(want) && !WsReadToStartElement(reader, 0, 0, 0, error) && !WsReadType(reader, 1, 26, &root, 1, heap, &copy, sizeof copy, error));
    CHECK(24, copy.id == 42 && *copy.size == -12 && copy.when.ticks == r->when.ticks && copy.when.format == 0);

    // The way Office reads its configuration: enter the root, then the content.
    CHECK(25, !input("<all><head/><root xmlns='urn:a' id='1'>" BODY "</root></all>"));
    CHECK(26, !WsReadToStartElement(reader, 0, 0, &found, error) && found && !WsReadStartElement(reader, error));
    CHECK(27, !WsSkipNode(reader, error) && !WsReadType(reader, 1, 26, &root, 2, heap, &r, sizeof r, error) && r->id == 1 && !r->rest);

    // Missing, unexpected and nil parts.
    CHECK(30, !input("<root xmlns='urn:a'>" BODY "</root>") && WsReadType(reader, 1, 26, &root, 2, heap, &r, sizeof r, error) == FORMAT);
    CHECK(31, !input("<root xmlns='urn:a' id='1' more='1'>" BODY "</root>") && WsReadType(reader, 1, 26, &root, 2, heap, &r, sizeof r, error) == FORMAT);
    CHECK(32, !input("<root xmlns='urn:a' id='1' more='1'>" BODY "<a/><b/><c>t</c></root>") && !WsReadType(reader, 1, 26, &loose, 2, heap, &r, sizeof r, error));
    CHECK(33, !input("<root xmlns='urn:a' id='1'>" BODY "<a/><b/></root>") && WsReadType(reader, 1, 26, &root, 2, heap, &r, sizeof r, error) == FORMAT);
    static const char empty[] = "<root xmlns:i='http://www.w3.org/2001/XMLSchema-instance' i:nil='true'/>";
    CHECK(34, !input(empty) && !WsReadType(reader, 1, 26, &root, 4, heap, &r, sizeof r, error) && !r);
    CHECK(35, !input(empty) && WsReadType(reader, 1, 26, &root, 2, heap, &r, sizeof r, error) == FORMAT);
    CHECK(36, !input("<a/>") && WsReadType(reader, 1, 26, &root, 2, heap, &r, sizeof r - 2, error) == ARG);
    int v;
    CHECK(37, !input("<a>2147483648</a>") && WsReadType(reader, 1, 3, 0, 1, heap, &v, 4, error) == FORMAT);
    CHECK(38, !input("<a>-2147483648</a>") && !WsReadType(reader, 1, 3, 0, 1, heap, &v, 4, error) && v == (int)0x80000000);
}
static void nodes(void) {
    static const unsigned char order[] = {9, 1, 2, 6, 2, 7, 4, 1, 3, 3, 8};
    CHECK(40, !input("<a>x<![CDATA[]]><!--c--><b/></a>\n"));
    for (U j = 0; j < sizeof order; ++j) {
        CHECK(41, type() == order[j]);
        if (j + 1 < sizeof order) CHECK(42, !WsReadNode(reader, error));
    }
    static const char *const bad[] = {"", "<a>", "<a></b>", "<a b='1' b='2'/>", "<a b='1'c='2'/>", "<p:a/>", "<a>&nope;</a>", "<a>&#0;</a>",
        "<!DOCTYPE a><a/>", "<a/><b/>", "<a/>x", "x<a/>", "<a b='<'/>", "<a>]]></a>", "<a>\x01</a>", "<a>\xff</a>", "<a b=1/>", "<a xmlns:p=''/>", "<a><!-- -- --></a>", "<1/>"};
    for (U j = 0; j < sizeof bad / sizeof *bad; ++j) CHECK(100 + j, broken(bad[j]));

    static const W utf16[] = L"\xfeff<a>\xd83d\xde00z</a>";
    W out[8];
    U n = 0;
    CHECK(43, !input_n(utf16, sizeof utf16 - 2) && !WsReadToStartElement(reader, 0, 0, 0, error) && !WsReadStartElement(reader, error));
    CHECK(44, !WsReadChars(reader, out, 2, &n, error) && n == 2 && out[0] == 0xd83d && out[1] == 0xde00);
    CHECK(45, !WsReadChars(reader, out, 8, &n, error) && n == 1 && out[0] == 'z' && !WsReadChars(reader, out, 8, &n, error) && !n);
    CHECK(46, !WsReadEndElement(reader, error) && type() == 8);

    unsigned char bytes[8];
    U index;
    CHECK(47, !input("<a p:k='1' k='QUJDRA==' xmlns:p='urn:b'/>") && !WsReadToStartElement(reader, 0, 0, 0, error));
    static const X k = N("k");
    CHECK(48, !WsFindAttribute(reader, &k, &none, 1, &index, error) && index == 1 && !WsReadStartAttribute(reader, index, error));
    CHECK(49, !WsReadBytes(reader, bytes, 3, &n, error) && n == 3 && bytes[2] == 'C' && !WsReadBytes(reader, bytes, 8, &n, error) && n == 1 && bytes[0] == 'D');
    CHECK(50, !WsReadEndAttribute(reader, error) && WsFindAttribute(reader, &k, &ns, 0, &index, error) == 1 && index == ~0u);
    CHECK(51, WsFindAttribute(reader, &k, &ns, 1, &index, error) == FORMAT);

    char deep[400];
    for (U j = 0; j < 40; ++j) deep[3 * j] = '<', deep[3 * j + 1] = 'a', deep[3 * j + 2] = '>';
    int hr = input_n(deep, 120);
    while (!hr) hr = WsReadNode(reader, error);
    CHECK(52, hr == QUOTA);
}
static void writing(void) {
    static const X a = N("a"), b = N("b"), p = N("p");
    CHECK(60, !output() && !WsWriteStartElement(writer, &p, &a, &ns, error) && !WsWriteStartElement(writer, 0, &b, &ns, error));
    CHECK(61, !WsWriteStartAttribute(writer, 0, &a, &other, 0, error) && !WsWriteChars(writer, L"\"<\n", 3, error) && !WsWriteEndAttribute(writer, error));
    CHECK(62, !WsWriteBytes(writer, "A", 1, error) && !WsWriteBytes(writer, "BCD", 3, error) && !WsWriteEndElement(writer, error));
    CHECK(63, !WsWriteStartElement(writer, 0, &b, &none, error) && !WsWriteEndElement(writer, error) && !WsWriteEndElement(writer, error));
    CHECK(64, written("<p:a xmlns:p=\"urn:a\"><p:b a:a=\"&quot;&lt;&#xA;\" xmlns:a=\"urn:b\">QUJDRA==</p:b><b/></p:a>"));
    CHECK(65, WsWriteEndElement(writer, error) == OPERATION);
    CHECK(66, !output() && WsWriteChars(writer, L"x", 1, error) == OPERATION);

    // A buffer keeps the prefixes that its content may name.
    void *buffer;
    const U *node;
    CHECK(70, !input("<a xmlns:p='urn:a'><b t='p:x'>p:y</b></a>") && !WsReadToStartElement(reader, 0, 0, 0, error) && !WsReadStartElement(reader, error));
    CHECK(71, !WsReadXmlBuffer(reader, heap, &buffer, error) && type() == 3);
    CHECK(72, !WsSetInputToBuffer(reader, buffer, 0, 0, error) && !WsReadToStartElement(reader, &b, &none, 0, error) && !WsGetReaderNode(reader, &node, error));
    CHECK(73, !output() && !WsWriteXmlBuffer(writer, buffer, error) && written("<b t=\"p:x\" xmlns:p=\"urn:a\">p:y</b>"));
}
static void objects(void) {
    U count = 0, small[2] = {0, 0x01d00000};
    S s;
    T t;
    void *tiny, *block;
    CHECK(80, !WsGetErrorProperty(error, 0, &count, 4) && count && !WsGetErrorString(error, 0, &s) && s.n && WsGetErrorString(error, count, &s) == ARG);
    CHECK(81, !WsResetError(error) && !WsGetErrorProperty(error, 0, &count, 4) && !count);
    CHECK(82, !WsCreateHeap(100, 0, 0, 0, &tiny, error) && !WsAlloc(tiny, 60, &block, error) && !((size_t)block & 15));
    CHECK(83, WsAlloc(tiny, 60, &block, error) == QUOTA && !WsResetHeap(tiny, error) && !WsAlloc(tiny, 60, &block, error));
    WsFreeHeap(tiny);
    CHECK(84, !WsFileTimeToDateTime(small, &t, error) && !WsDateTimeToFileTime(&t, small, error) && small[1] == 0x01d00000 && !small[0]);
    CHECK(85, !WsXmlStringEquals(&ns, &ns, error) && WsXmlStringEquals(&ns, &other, error) == 1);
}
void start(void) {
    CHECK(1, !WsCreateError(0, 0, &error) && !WsCreateHeap(1 << 20, 512, 0, 0, &heap, error));
    CHECK(2, !WsCreateReader(0, 0, &reader, error) && !WsCreateWriter(0, 0, &writer, error));
    structures();
    nodes();
    writing();
    objects();
    WsFreeWriter(writer);
    WsFreeReader(reader);
    WsFreeHeap(heap);
    WsFreeError(error);
    ExitProcess(0);
}
