// SPDX-License-Identifier: MIT
// Test the public, early and late bound MSXML ABI without importing any
// internal parser types. Each nonzero exit code identifies a failed check.
#include <stdint.h>
#include <stddef.h>

typedef uint32_t U;
typedef uint16_t W;
typedef int16_t Bool;
typedef struct Dom Dom;
struct Dom {
    const void *const *vt;
};
typedef struct {
    W type, reserved[3];
    union {
        uint64_t bits;
        W *s;
        Bool b;
        Dom *object;
        struct { void *record, *info; } record;
    };
} Value;
_Static_assert(sizeof(Value) == (sizeof(void *) == 8 ? 24 : 16), "VARIANT size");
typedef struct {
    Value *args;
    int *named;
    U count, names;
} Params;

#define IMPORT __declspec(dllimport)
IMPORT U __stdcall CLSIDFromProgID(const W *, void *);
IMPORT U __stdcall CoInitializeEx(void *, U);
IMPORT void __stdcall CoUninitialize(void);
IMPORT U __stdcall OleInitialize(void *);
IMPORT void __stdcall OleUninitialize(void);
IMPORT U __stdcall CoEnableCallCancellation(void *);
IMPORT U __stdcall CoDisableCallCancellation(void *);
IMPORT U __stdcall CoCancelCall(U, U);
IMPORT U __stdcall CoGetClassObject(const void *, U, void *, const void *, void **);
IMPORT U __stdcall CoCreateInstance(const void *, void *, U, const void *, void **);
IMPORT W *__stdcall SysAllocString(const W *);
IMPORT W *__stdcall SysAllocStringLen(const W *, U);
IMPORT void __stdcall SysFreeString(W *);
IMPORT U __stdcall SysStringLen(const W *);
IMPORT U __stdcall SysStringByteLen(const W *);
#ifdef _WIN64
int _fltused = 0;
IMPORT U __stdcall VarR8FromR4(float, double *);
#endif
IMPORT void __stdcall VariantInit(Value *);
IMPORT U __stdcall VariantClear(Value *);
IMPORT U __stdcall VariantCopy(Value *, const Value *);
IMPORT U __stdcall VariantChangeType(Value *, const Value *, W, W);
IMPORT U __stdcall VariantChangeTypeEx(Value *, const Value *, U, W, W);
IMPORT U __stdcall GetTempPathW(U, W *);
IMPORT U __stdcall GetTempFileNameW(const W *, const W *, U, W *);
IMPORT uintptr_t __stdcall CreateFileW(const W *, U, U, const U *, U, U, uintptr_t);
IMPORT int __stdcall WriteFile(uintptr_t, const void *, U, U *, void *);
IMPORT int __stdcall CloseHandle(uintptr_t);
IMPORT uintptr_t __stdcall CreateThread(void *, uintptr_t, U (__stdcall *)(void *), void *, U, U *);
IMPORT U __stdcall WaitForSingleObject(uintptr_t, U);
IMPORT int __stdcall GetExitCodeThread(uintptr_t, U *);
IMPORT int __stdcall DeleteFileW(const W *);
IMPORT U __stdcall GetErrorInfo(U, void **);
IMPORT __declspec(noreturn) void __stdcall ExitProcess(U);
IMPORT U __stdcall CreateStreamOnHGlobal(void *, int, Dom **);

#define SLOT(o, i, ...) ((U(__stdcall *)(Dom *, ##__VA_ARGS__))((o)->vt[(i)]))
static U release(Dom *o) { return SLOT(o, 2)(o); }
static U child(Dom *o, U slot, Dom **out) { return SLOT(o, slot, Dom **)(o, out); }
static int equal(const W *s, const W *expected) {
    U n = 0;
    while (expected[n] && s && expected[n] == s[n])
        ++n;
    return s && !expected[n] && n == SysStringLen(s) && !s[n];
}
static int string_is(Dom *o, U slot, const W *expected) {
    W *s = NULL;
    U hr = SLOT(o, slot, W **)(o, &s);
    int ok = !hr && equal(s, expected);
    SysFreeString(s);
    return ok;
}
static U lookup(Dom *o, U slot, const W *name, Dom **out) {
    W *key = SysAllocString(name);
    U hr = SLOT(o, slot, const W *, Dom **)(o, key, out);
    SysFreeString(key);
    return hr;
}
static int parse_is(Dom *o, const W *doc, int success) {
    W *s = SysAllocString(doc);
    Bool ok = 123;
    U hr = SLOT(o, 65, W *, Bool *)(o, s, &ok);
    SysFreeString(s);
    return hr == (U)!success && ok == (success ? -1 : 0);
}
// Absent name parts are S_FALSE with a null string.
static int no_string(Dom *o, U slot) {
    W *s = (W *)1;
    return SLOT(o, slot, W **)(o, &s) == 1 && !s;
}
static int names_test(Dom *d) {
    Dom *root = NULL, *item = NULL, *plain = NULL, *attr = NULL, *text = NULL;
    Bool parsed = 0;
    int ok = parse_is(d, L"<r xmlns='urn:a' xmlns:p='urn:b'><p:i p:k='1' k='2'>t</p:i><n xmlns=''/></r>", 1) &&
        string_is(d, 25, L"document") && no_string(d, 39) && no_string(d, 40) && no_string(d, 41) &&
        !child(d, 45, &root) && string_is(root, 25, L"element") && string_is(root, 39, L"urn:a") &&
        no_string(root, 40) && string_is(root, 41, L"r") &&
        !SLOT(root, 38, Bool *)(root, &parsed) && parsed == -1 && SLOT(root, 39, W **)(root, NULL) == 0x80004003 &&
        !child(root, 13, &item) && string_is(item, 39, L"urn:b") && string_is(item, 40, L"p") &&
        string_is(item, 41, L"i") && !child(root, 14, &plain) && no_string(plain, 39) &&
        !child(item, 13, &text) && string_is(text, 25, L"text") && no_string(text, 39) && no_string(text, 41) &&
        !lookup(item, 47, L"p:k", &attr) && string_is(attr, 25, L"attribute") &&
        string_is(attr, 39, L"urn:b") && string_is(attr, 41, L"k") && !release(attr);
    attr = NULL;
    ok = ok && !lookup(item, 47, L"k", &attr) && no_string(attr, 39) && string_is(attr, 41, L"k");
    if (attr) release(attr);
    if (text) release(text);
    if (plain) release(plain);
    if (item) release(item);
    if (root) release(root);
    return ok;
}
static int finds(Dom *d, const W *path, const W *expected) {
    Dom *match = NULL;
    int ok = expected ? !lookup(d, 37, path, &match) && string_is(match, 26, expected)
                      : lookup(d, 37, path, &match) == 1 && !match;
    if (match) release(match);
    return ok;
}
// ms:string-compare is documented for MSXML 4 and later.
static int compare_test(Dom *d, W *key) {
    Value bindings = {.type = 8, .s = SysAllocString(L"xmlns:ms='urn:schemas-microsoft-com:xslt' xmlns:p='urn:app'")};
    if (SLOT(d, 80, W *, Value)(d, key, bindings) || VariantClear(&bindings) ||
        !parse_is(d, L"<Root xmlns='urn:app'><E Long='Root'>1</E><E Long='Root\\VFS'>2</E><E>3</E></Root>", 1))
        return 501;
    if (!finds(d, L"/p:Root/p:E[ms:string-compare(@Long, \"ROOT\\vfs\", \"\", \"i\") = 0]", L"2") ||
        !finds(d, L"//p:E[ms:string-compare(@Long, 'root')=0]", NULL) ||
        !finds(d, L"//p:E[ms:string-compare(@Long,'root','en-US','i')!=0]", L"2") ||
        !finds(d, L"//p:E[ms:string-compare(@Long,'A')=-1]", L"3") ||
        !finds(d, L"//p:E[ms:string-compare(@Long,'')=0]", L"3"))
        return 502;
    if (!finds(d, L"//p:E[(ms:string-compare(@Long, 'root', '', 'i') = 1) or "
                  L"(ms:string-compare('ROOT\\', substring(@Long, 1, 5), '', 'i') = 0)]", L"2") ||
        !finds(d, L"//p:E[ms:string-compare(substring(@Long,6),'VFS')=0]", L"2") ||
        !finds(d, L"//p:E[ms:string-compare(substring(@Long,0,3),'Ro')=0]", L"1"))
        return 503;
    // A union lists every node once, in document order, relative or absolute.
    Dom *match = NULL, *third = NULL;
    U total = 0;
    if (!finds(d, L"//p:None|/p:Root/p:E[@Long='Root\\VFS'] | //p:E[@Long='Root\\VFS']", L"2") ||
        !finds(d, L"p:Root/p:E[not(@Long)]|p:Root/p:E", L"1") || !finds(d, L"//p:A|//p:B", NULL) ||
        !finds(d, L" /p:Root/p:E[@Long='Root'] ", L"1") ||
        lookup(d, 36, L"//p:E|/p:Root/p:E[not(@Long)]|//p:E/@Long", &match) ||
        SLOT(match, 8, U *)(match, &total) || total != 5 || SLOT(match, 7, U, Dom **)(match, 4, &third) ||
        !string_is(third, 26, L"3") || release(third)) return 505;
    release(match);
    match = NULL;
    if (lookup(d, 37, L"//p:E|", &match) != 0x80070057 || match || lookup(d, 37, L"|//p:E", &match) != 0x80070057 || match)
        return 506;
    // One step per branch. Only branches 17 and 32 select the three E nodes.
    W branches[33 * 6];
    for (U i = 0; i < 33; ++i) {
        W *step = branches + 6 * i;
        if (i) step[-1] = '|';
        step[0] = '/'; step[1] = '/'; step[2] = 'p'; step[3] = ':';
        step[4] = i == 16 || i == 31 ? 'E' : 'A';
        step[5] = 0;
        if (i == 16 && !finds(d, branches, L"1")) return 507;
        if (i == 31) {
            if (lookup(d, 36, branches, &match) || !match ||
                SLOT(match, 8, U *)(match, &total) || total != 3) return 508;
            release(match);
            match = NULL;
        }
    }
    if (lookup(d, 36, branches, &match) != 0x80070057 || match) return 509;
    if (lookup(d, 37, L"//p:E[ms:string-compare(@Long)=0]", &match) != 0x80070057 || match ||
        lookup(d, 37, L"//p:E[string-compare(@Long,'a')=0]", &match) != 0x80070057 || match ||
        lookup(d, 37, L"//p:E[ms:string-compare(@Long,'a')]", &match) != 0x80070057 || match)
        return 504;
    return 0;
}
static int load_is(Dom *o, const W *path, int success) {
    Value source = {.type = 8, .s = SysAllocString(path)};
    Bool ok = 123;
    U hr = SLOT(o, 58, Value, Bool *)(o, source, &ok);
    VariantClear(&source);
    return hr == (U)!success && ok == (success ? -1 : 0);
}
// Bytes in a SAFEARRAY, directly and by reference, and an IStream.
static int memory_test(Dom *o) {
    static const char xml[] = "<?xml version=\"1.0\" encoding=\"utf-8\"?><m>v\xc3\xa4</m>";
    struct { W dims, flags; U width, locks; const void *data; U count; int lower; } array =
        {1, 0, 1, 0, xml, sizeof xml - 1, 0};
    Value bytes = {.type = 0x2011}, reference = {.type = 0x400c}, stream = {.type = 13};
    bytes.record.record = &array;
    reference.record.record = &bytes;
    Bool ok = 0;
    if (SLOT(o, 58, Value, Bool *)(o, bytes, &ok) || ok != -1 || !string_is(o, 26, L"v\u00e4")) return 0;
    if (SLOT(o, 58, Value, Bool *)(o, reference, &ok) || ok != -1) return 0;
    array.dims = 2;
    if (SLOT(o, 58, Value, Bool *)(o, bytes, &ok) != 0x80070057 || ok) return 0;
    array.dims = 1, array.count = 0;
    if (!SLOT(o, 58, Value, Bool *)(o, bytes, &ok) || ok) return 0;
    U n;
    if (CreateStreamOnHGlobal(NULL, 1, &stream.object) ||
        SLOT(stream.object, 4, const void *, U, U *)(stream.object, xml, sizeof xml - 1, &n) ||
        SLOT(stream.object, 5, int64_t, U, void *)(stream.object, 0, 0, NULL)) return 0;
    int good = !SLOT(o, 58, Value, Bool *)(o, stream, &ok) && ok == -1 && string_is(o, 26, L"v\u00e4");
    return good && !SLOT(stream.object, 2)(stream.object);
}
static int file_test(Dom *o, const void *data, U n, const W *expected) {
    W dir[260], path[260];
    if (!GetTempPathW(260, dir) || !GetTempFileNameW(dir, L"XML", 0, path))
        return 0;
    U done;
    uintptr_t f = CreateFileW(path, 0x40000000, 0, NULL, 3, 0, 0);
    int ok = f != UINTPTR_MAX && WriteFile(f, data, n, &done, NULL) && done == n;
    if (f != UINTPTR_MAX)
        CloseHandle(f);
    if (ok)
        ok = load_is(o, path, expected != NULL) && (!expected || string_is(o, 26, expected));
    return DeleteFileW(path) && ok && load_is(o, path, 0);
}
// A wide document stresses both the file and node budgets without deep nesting.
static int manifest_size_test(Dom *doc) {
    static const char item[] = "<Item id='abcdefghijklmnopqrstuvwxyz0123456789"
                               "abcdefghijklmnopqrstuvwxyz0123456789'/>";
    const U count = 28000, stride = sizeof(item) - 1;
    const U bytes = count * stride + 23;
    W *storage = SysAllocStringLen(NULL, (bytes + 1) / 2);
    if (!storage)
        return 0;
    char *buf = (char *)storage;
    buf[0] = '<'; buf[1] = 'r';
    for (U i = 2; i < 18; ++i)
        buf[i] = ' ';
    buf[18] = '>';
    for (U i = 0; i < count; ++i)
        for (U j = 0; j < stride; ++j)
            buf[19 + i * stride + j] = item[j];
    for (U j = 0; j < 4; ++j)
        buf[bytes - 4 + j] = "</r>"[j];
    // A four-byte UTF-8 character straddles the first conversion boundary.
    const U boundary = 262144;
    buf[boundary - 2] = (char)0xf0;
    buf[boundary - 1] = (char)0x9f;
    buf[boundary] = (char)0x99;
    buf[boundary + 1] = (char)0x82;
    int ok = file_test(doc, buf, bytes, L"");
    // A valid but excessively wide document must still hit the node limit.
    buf[2] = '>';
    for (U i = 0; i < 262144; ++i)
        for (U j = 0; j < 4; ++j)
            buf[3 + 4*i + j] = "<x/>"[j];
    for (U j = 0; j < 4; ++j)
        buf[3 + 4*262144 + j] = "</r>"[j];
    ok = ok && file_test(doc, buf, 7 + 4*262144, NULL);
    SysFreeString(storage);
    return ok;
}
static U automation(Dom *o, const W *name, int expected, W flags, Value *arg, Value *result) {
    const U iid[4] = {0};
    int id, put = -3;
    int property = flags == 4 || flags == 8;
    Params args = {arg, property ? &put : NULL, arg != NULL, property};
    U hr = SLOT(o, 5, const U *, const W **, U, U, int *)(o, iid, &name, 1, 0, &id);
    if (hr || id != expected)
        return hr ? hr : UINT32_MAX;
    return SLOT(o, 6, int, const U *, U, W, Params *, Value *, void *, U *)(
        o, id, iid, 0, flags, &args, result, NULL, NULL);
}

static int retained_error_test(Dom *doc) {
    W dir[260], path[260];
    static const char xml[] = "<r>\r\n  </wrong>\r\n";
    if (!GetTempPathW(260, dir) || !GetTempFileNameW(dir, L"XML", 0, path))
        return 92;
    uintptr_t f = CreateFileW(path, 0x40000000, 0, NULL, 3, 0, 0);
    U done;
    if (f == UINTPTR_MAX || !WriteFile(f, xml, sizeof(xml) - 1, &done, NULL) ||
        done != sizeof(xml) - 1 || !CloseHandle(f))
        return 93;
    Dom *error, *clean;
    if (!load_is(doc, path, 0) || child(doc, 60, &error) || !DeleteFileW(path) ||
        !parse_is(doc, L"<new/>", 1) || child(doc, 60, &clean))
        return 94;
    Value v;
    if (!string_is(clean, 8, L"") || !string_is(clean, 10, L"") ||
        !string_is(error, 10, L"  </wrong>") ||
        automation(error, L"srcText", 181, 2, NULL, &v) || v.type != 8 ||
        !equal(v.s, L"  </wrong>") || VariantClear(&v))
        return 95;
    if (automation(error, L"url", 179, 2, NULL, &v) || v.type != 8 ||
        SysStringLen(v.s) < 12 || !string_is(error, 8, v.s))
        return 96;
    for (U j = 0; j < 8; ++j)
        if (v.s[j] != L"file:///"[j])
            return 97;
    U end = SysStringLen(v.s), n = 0;
    while (path[n])
        ++n;
    while (n && path[n - 1] != '\\' && path[n - 1] != '/')
        if (!end || v.s[--end] != path[--n])
            return 98;
    VariantClear(&v);
    release(clean);
    release(error);
    return 0;
}

static int depth_test(Dom *o, U depth, int success) {
    W *s = SysAllocStringLen(NULL, depth * 7);
    if (!s)
        return 0;
    for (U i = 0; i < depth; ++i) {
        for (U j = 0; j < 3; ++j)
            s[i * 3 + j] = L"<a>"[j];
        for (U j = 0; j < 4; ++j)
            s[depth * 3 + i * 4 + j] = L"</a>"[j];
    }
    int ok = parse_is(o, s, success);
    SysFreeString(s);
    return ok;
}

static U clone(Dom *source, Bool deep, Dom **out) {
    return SLOT(source, 24, Bool, Dom **)(source, deep, out);
}

static int clone_test(Dom *doc) {
    Dom *source, *deep, *shallow, *other, *temp, *doc_copy, *attr;
    if (!parse_is(doc, L"<Root><Before/><Entry key='A&gt;B>C'><A>one</A><B>two</B>"
                       L"</Entry><After/></Root>", 1) ||
        lookup(doc, 37, L"/Root/Entry", &source) || clone(source, -1, NULL) != 0x80004003 ||
        clone(source, -1, &deep) || deep == source || clone(source, 0, &shallow) ||
        clone(doc, -1, &doc_copy) || doc_copy == doc || clone(doc, 0, &other))
        return 42;
    release(source);
    if (child(other, 45, &temp) != 1 || temp || !parse_is(doc, L"<New/>", 1) ||
        !string_is(doc_copy, 26, L"onetwo") || !parse_is(doc_copy, L"<Other/>", 1) ||
        !string_is(doc, 34, L"<New/>"))
        return 43;
    release(doc_copy);
    release(other);
    if (child(deep, 11, &temp) != 1 || temp || child(deep, 15, &temp) != 1 || temp ||
        child(deep, 16, &temp) != 1 || temp || child(deep, 23, &temp) || temp != doc)
        return 44;
    release(temp);
    if (!string_is(deep, 26, L"onetwo") || child(deep, 13, &other) ||
        !string_is(other, 34, L"<A>one</A>") || child(other, 16, &temp) ||
        !string_is(temp, 26, L"two"))
        return 45;
    release(deep);
    release(temp);
    if (clone(other, 0, &temp) || !string_is(temp, 34, L"<A/>"))
        return 46;
    release(temp);
    if (child(other, 13, &temp) || clone(temp, 0, &attr) || !string_is(attr, 26, L"one"))
        return 47;
    release(attr);
    release(temp);
    release(other);
    if (!string_is(shallow, 26, L"") || !string_is(shallow, 34, L"<Entry key='A&gt;B>C'/>") ||
        child(shallow, 13, &temp) != 1 || temp || lookup(shallow, 37, L"@key", &attr) ||
        clone(attr, -1, &other) || !string_is(other, 26, L"A>B>C"))
        return 48;
    release(other);
    release(attr);
    Value arg = {.type = 11, .b = -1}, result;
    if (automation(shallow, L"cloneNode", 19, 1, &arg, &result) ||
        result.type != 9 || !result.object || result.object == shallow)
        return 49;
    release(shallow);
    if (!string_is(result.object, 34, L"<Entry key='A&gt;B>C'/>") || VariantClear(&result))
        return 50;
    return 0;
}

static U append(Dom *parent, Dom *node, Dom **out) {
    return SLOT(parent, 21, Dom *, Dom **)(parent, node, out);
}

static int append_test(Dom *doc) {
    Dom *root, *dest, *src, *list, *tmp, *blank, *copy;
    U count;
    if (!parse_is(doc, L"<r><a n='&amp;'><x/></a><b id='2'/><c/></r>", 1) ||
        child(doc, 45, &root) || child(root, 13, &src) ||
        lookup(doc, 37, L"/r/b", &dest) || child(dest, 12, &list))
        return 60;
    if (append(dest, root, &tmp) != 0x80070057 || tmp ||
        append(dest, NULL, NULL) != 0x80070057 || append(dest, src, &tmp) || tmp != src ||
        !string_is(doc, 34, L"<r><b id='2'><a n='&amp;'><x/></a></b><c/></r>"))
        return 61;
    release(tmp);
    if (child(list, 9, &tmp) || !string_is(tmp, 7, L"a") || append(dest, src, NULL))
        return 62;
    release(tmp);
    if (clone(src, -1, &copy))
        return 63;
    Value arg = {.type = 9, .object = copy}, result;
    if (automation(dest, L"appendChild", 16, 1, &arg, &result) ||
        result.type != 9 || result.object != copy || VariantClear(&result) ||
        SLOT(list, 8, U *)(list, &count) || count != 2 || child(list, 9, &tmp) ||
        !string_is(tmp, 7, L"a") ||
        !string_is(dest, 34, L"<b id='2'><a n='&amp;'><x/></a><a n='&amp;'><x/></a></b>"))
        return 64;
    release(tmp);
    if (clone(doc, 0, &blank) || append(blank, copy, NULL) ||
        append(blank, src, &tmp) != 0x80070057 || tmp ||
        !string_is(blank, 34, L"<a n='&amp;'><x/></a>") ||
        !string_is(doc, 34, L"<r><b id='2'><a n='&amp;'><x/></a></b><c/></r>") ||
        child(copy, 11, &tmp) || tmp != blank)
        return 65;
    release(tmp);
    release(blank);
    release(copy);
    release(root);
    release(list);
    release(dest);
    release(src);
    return 0;
}

// Attributes and texts, through the early bound interfaces of setup programs.
static int edit_test(Dom *doc) {
    Dom *root, *b, *map, *attr, *tmp, *text, *made;
    U count;
    if (!parse_is(doc, L"<r k='1'><a/><b id='2' z=\"3\">old<i/></b><c/></r>", 1) || child(doc, 45, &root) ||
        lookup(doc, 37, L"/r/b", &b) || child(b, 17, &map))
        return 200;
    Value value = {.type = 8, .s = SysAllocString(L"a<\"&")};
    // createAttribute, put_nodeValue, setNamedItem: a new and an existing name
    if (lookup(doc, 53, L"new", &attr) || SLOT(attr, 9, Value)(attr, value) ||
        !string_is(attr, 34, L"new=\"a&lt;&quot;&amp;\"") ||
        SLOT(map, 8, Dom *, Dom **)(map, attr, &tmp) || tmp != attr || release(tmp) != 1 ||
        SLOT(map, 11, U *)(map, &count) || count != 3 ||
        !string_is(b, 34, L"<b id='2' z=\"3\" new=\"a&lt;&quot;&amp;\">old<i/></b>"))
        return 201;
    release(attr);
    SysFreeString(value.s);
    value.s = SysAllocString(L"7");
    if (lookup(doc, 53, L"id", &attr) || SLOT(attr, 9, Value)(attr, value) ||
        SLOT(map, 8, Dom *, Dom **)(map, attr, &tmp) || tmp != attr ||
        SLOT(map, 11, U *)(map, &count) || count != 3 ||
        !string_is(b, 34, L"<b id=\"7\" z=\"3\" new=\"a&lt;&quot;&amp;\">old<i/></b>"))
        return 202;
    release(tmp);
    // An attribute in the document changes where it is.
    SysFreeString(value.s);
    value.s = SysAllocString(L"88");
    if (SLOT(attr, 45, Value)(attr, value) || SLOT(root, 45, const W *, Value)(root, L"m", value) ||
        SLOT(b, 46, const W *)(b, L"new") || SLOT(b, 46, const W *)(b, L"none") != 1 ||
        !string_is(doc, 34, L"<r k='1' m=\"88\"><a/><b id=\"88\" z=\"3\">old<i/></b><c/></r>"))
        return 203;
    // A removed attribute stays usable, those behind it move up.
    if (SLOT(map, 9, const W *, Dom **)(map, L"id", &tmp) || tmp != attr || !string_is(attr, 34, L"id=\"88\"") ||
        lookup(b, 47, L"z", &text) || !string_is(text, 34, L"z=\"3\"") ||
        !string_is(b, 34, L"<b z=\"3\">old<i/></b>"))
        return 204;
    release(tmp);
    release(attr);
    release(text);
    // Texts and new elements
    if (child(b, 13, &text) || SLOT(text, 9, Value)(text, value) || !string_is(b, 34, L"<b z=\"3\">88<i/></b>") ||
        SLOT(b, 27, const W *)(b, L"x & y") || !string_is(b, 34, L"<b z=\"3\">x &amp; y</b>") ||
        !string_is(b, 26, L"x & y") || SLOT(b, 27, const W *)(b, L"") || !string_is(b, 26, L""))
        return 205;
    release(text);
    if (lookup(doc, 47, L"e", &made) || lookup(doc, 49, L"1<2", &text) || append(made, text, NULL) ||
        append(b, made, NULL) || SLOT(made, 45, const W *, Value)(made, L"q", value) ||
        !string_is(doc, 34, L"<r k='1' m=\"88\"><a/><b z=\"3\"><e q=\"88\">1&lt;2</e></b><c/></r>"))
        return 206;
    release(text);
    release(made);
    if (lookup(doc, 47, L"1x", &made) != 0x80070057 || made || lookup(doc, 50, L"a--b", &made) != 0x80070057 ||
        lookup(doc, 50, L" ok ", &made) || !string_is(made, 34, L"<!-- ok -->"))
        return 207;
    release(made);
    SysFreeString(value.s);
    release(map);
    release(b);
    release(root);
    return 0;
}

// Grow past 65,536 nodes with a retained sibling, a live collection,
// a document clone, and a query snapshot. The growing parent is not last.
static int append_many(Dom *doc) {
    Dom *root, *dest, *src, *list, *tail, *prev, *copy, *query, *tmp;
    if (!parse_is(doc, L"<r><a/><b><after/></b><t><i/><i/><i/><i/><i/><i/><i/><i/>"
                       L"<v><w id='1'/><w/><w/><w/><w/><w/></v></t></r>", 1) ||
        child(doc, 45, &root) || child(root, 13, &dest) || child(root, 14, &src) ||
        child(dest, 12, &list) || child(src, 15, &tail))
        return 66;
    for (U i = 0; i < 4000; ++i) {
        if (i == 32 && (clone(doc, -1, &copy) || lookup(doc, 36, L"/r/a", &query)))
            return 67;
        if (clone(src, -1, &tmp) || append(dest, tmp, NULL))
            return 68;
        release(tmp);
    }
    U count;
    if (SLOT(list, 8, U *)(list, &count) || count != 4000 ||
        child(tail, 15, &prev) || !string_is(prev, 7, L"a") ||
        !string_is(tail, 34, L"<b><after/></b>") ||
        SLOT(list, 7, U, Dom **)(list, 3999, &tmp))
        return 69;
    release(tmp);
    release(prev);
    if (lookup(copy, 36, L"/r/a/t", &tmp) ||
        SLOT(tmp, 8, U *)(tmp, &count) || count != 32)
        return 70;
    release(tmp);
    if (child(query, 9, &tmp) || child(tmp, 12, &prev) ||
        SLOT(prev, 8, U *)(prev, &count) || count != 32)
        return 71;
    release(prev);
    release(tmp);
    release(query);
    release(copy);
    release(list);
    release(tail);
    release(src);
    release(dest);
    release(root);
    return 0;
}

static U save(Dom *doc, Value dest) {
    return SLOT(doc, 66, Value)(doc, dest);
}

static int save_test(Dom *doc) {
    W dir[260], path[260];
    if (!GetTempPathW(260, dir) || !GetTempFileNameW(dir, L"XML", 0, path))
        return 72;
    Value dest = {.type = 8, .s = SysAllocString(path)}, result;
    Dom *list;
    U count;
    // A file is also named by its address, with either kind of slashes.
    for (int form = 0; form < 3; ++form) {
        static const W *const schemes[] = {L"file:///", L"file:\\\\", L"file://"};
        W address[280];
        U n = 0;
        for (const W *c = schemes[form]; *c; ++c) address[n++] = *c;
        for (const W *c = path; *c; ++c) address[n++] = *c == '\\' && !form ? '/' : *c;
        address[n] = 0;
        Value named = {.type = 8, .s = SysAllocString(address)};
        const int kept = !save(doc, named) && load_is(doc, address, 1);
        VariantClear(&named);
        if (!kept) return 240 + form;
    }
    // Persist the multi-chunk result from append_many, then overwrite the
    // same file with shorter documents to check truncation and encoding.
    if (save(doc, dest) || !load_is(doc, path, 1) ||
        lookup(doc, 36, L"/r/a/t", &list) || SLOT(list, 8, U *)(list, &count) || count != 4000)
        return 73;
    release(list);
    const W utf16[] = L"<?xml version='1.0' encoding='UTF-16'?><r>\x00fc&amp;&#x1f642;</r>";
    if (!parse_is(doc, utf16, 1) || automation(doc, L"save", 64, 1, &dest, &result) ||
        result.type || !load_is(doc, path, 1) || !string_is(doc, 34, utf16) ||
        !string_is(doc, 26, L"\x00fc&\xd83d\xde42"))
        return 74;
    const W unicode[] = L"<?xml version='1.0' encoding='UniCode'?><r>\x00fc</r>";
    if (!parse_is(doc, unicode, 1) || save(doc, dest) || !load_is(doc, path, 1) ||
        !string_is(doc, 34, unicode))
        return 90;
    // The surrogate pair straddles the writer's first UTF-8 conversion.
    W *wide = SysAllocStringLen(NULL, 32773);
    if (!wide)
        return 75;
    for (U j = 0; j < 32773; ++j)
        wide[j] = j < 3 ? L"<r>"[j] : j < 32767 ? 'a' : L"\xd83d\xde42</r>"[j-32767];
    if (!parse_is(doc, wide, 1) || save(doc, dest) || !load_is(doc, path, 1) ||
        !string_is(doc, 34, wide))
        return 76;
    SysFreeString(wide);
    VariantClear(&dest);
    dest = (Value){.type = 8, .s = SysAllocString(L"https://invalid.example/doc.xml")};
    if (save(doc, dest) != 0x80070005 || save(doc, (Value){.type = 3}) != 0x80070057 ||
        !DeleteFileW(path))
        return 77;
    VariantClear(&dest);
    return 0;
}

static int import_test(Dom *doc) {
    Dom *src, *node, *copy, *shallow, *tmp;
    if (clone(doc, 0, &src) || !parse_is(src, L"<r><a n='1'><b/></a></r>", 1) ||
        lookup(src, 37, L"/r/a", &node))
        return 78;
    if (SLOT(doc, 83, Dom *, Bool, Dom **)(doc, src, -1, &tmp) != 0x80070057 || tmp ||
        SLOT(doc, 83, Dom *, Bool, Dom **)(doc, node, 0, &shallow) ||
        SLOT(doc, 83, Dom *, Bool, Dom **)(doc, node, -1, &copy) ||
        !string_is(shallow, 34, L"<a n='1'/>") || !string_is(copy, 34, L"<a n='1'><b/></a>") ||
        child(copy, 11, &tmp) != 1 || tmp || child(copy, 23, &tmp) || tmp != doc)
        return 79;
    release(tmp);
    if (!string_is(src, 34, L"<r><a n='1'><b/></a></r>") || append(doc, copy, NULL) ||
        !string_is(doc, 34, L"<a n='1'><b/></a>"))
        return 80;
    release(src);
    release(node);
    release(copy);
    release(shallow);
    return 0;
}

static U replace(Dom *parent, Dom *replacement, Dom *old, Dom **out) {
    return SLOT(parent, 19, Dom *, Dom *, Dom **)(parent, replacement, old, out);
}

static int replace_test(Dom *doc) {
    Dom *copy, *source, *root, *old, *alias, *kept, *incoming, *below, *siblings, *tmp;
    static const W before[] = L"<r><a/><b>first</b><c attr='keep'/></r>";
    if (!parse_is(doc, before, 1) || clone(doc, -1, &copy) || clone(doc, 0, &source) ||
        !parse_is(source, L"<s><x v='&amp;'><y/>second</x><z/></s>", 1) ||
        child(doc, 45, &root) || child(root, 12, &siblings) ||
        lookup(doc, 37, L"/r/b", &old) || lookup(root, 37, L"b", &alias) ||
        child(root, 14, &kept) || lookup(source, 37, L"/s/x", &incoming) ||
        child(incoming, 13, &below))
        return 51;
    if (replace(root, root, old, &tmp) != 0x80070057 || tmp ||
        replace(doc, incoming, old, NULL) != 0x80070057 ||
        replace(root, incoming, NULL, NULL) != 0x80070057 ||
        !string_is(doc, 34, before) || replace(root, incoming, old, &tmp) || tmp != old)
        return 52;
    release(tmp);
    if (!string_is(doc, 34, L"<r><a/><x v='&amp;'><y/>second</x><c attr='keep'/></r>") ||
        !string_is(root, 26, L"second") || !string_is(copy, 34, before) ||
        !string_is(source, 34, L"<s><z/></s>") || !string_is(alias, 34, L"<b>first</b>") ||
        child(alias, 11, &tmp) != 1 || tmp || child(below, 23, &tmp) || tmp != doc)
        return 53;
    release(tmp);
    if (child(kept, 15, &tmp) || !string_is(tmp, 7, L"x"))
        return 54;
    release(tmp);
    if (lookup(doc, 37, L"/r/x/@v", &tmp) || !string_is(tmp, 26, L"&"))
        return 55;
    release(tmp);
    if (replace(root, incoming, incoming, NULL) || replace(root, incoming, kept, NULL) ||
        !string_is(doc, 34, L"<r><a/><x v='&amp;'><y/>second</x></r>"))
        return 56;
    U count;
    if (SLOT(siblings, 8, U *)(siblings, &count) || count != 2 ||
        SLOT(siblings, 7, U, Dom **)(siblings, 1, &tmp) || !string_is(tmp, 7, L"x"))
        return 57;
    release(tmp);
    // IDispatch arguments are stored in reverse order. Reinsert the
    // previously detached child while retaining aliases to both subtrees.
    const W *name = L"replaceChild";
    const U iid[4] = {0};
    int id;
    Value args[2] = {{.type = 9, .object = incoming}, {.type = 9, .object = old}}, ret;
    Params params = {args, NULL, 2, 0};
    if (SLOT(root, 5, const U *, const W **, U, U, int *)(root, iid, &name, 1, 0, &id) || id != 14 ||
        SLOT(root, 6, int, const U *, U, W, Params *, Value *, void *, U *)(
            root, id, iid, 0, 1, &params, &ret, NULL, NULL) ||
        ret.type != 9 || ret.object != incoming || VariantClear(&ret) ||
        !string_is(doc, 34, L"<r><a/><b>first</b></r>") ||
        child(alias, 11, &tmp) || !string_is(tmp, 7, L"r"))
        return 58;
    release(tmp);
    if (replace(root, NULL, old, NULL) || !string_is(doc, 34, L"<r><a/></r>") ||
        !string_is(below, 7, L"y") || !string_is(kept, 34, L"<c attr='keep'/>"))
        return 59;
    release(source);
    release(copy);
    release(root);
    release(siblings);
    release(below);
    release(incoming);
    release(old);
    release(alias);
    release(kept);
    return 0;
}

// A leading XML comment must be identifiable without also reporting it
// as an element. Follow the same node to the next localized string.
static int comment_node(Dom *root) {
    U iid[4] = {0x2933bf88, 0x11d27b36, 0xc0000eb2, 0x603e984f};
    Dom *first, *comment, *data, *next;
    W *piece = NULL;
    U len;
    if (child(root, 13, &first) || SLOT(first, 0, U *, Dom **)(first, iid, &comment) ||
        comment != first || !string_is(comment, 43, L"message"))
        return 0;
    iid[0] = 0x2933bf84;
    if (SLOT(comment, 0, U *, Dom **)(comment, iid, &data) || data != first ||
        SLOT(data, 45, U *)(data, &len) || len != 7 ||
        SLOT(data, 46, U, U, W **)(data, 3, 99, &piece) || !equal(piece, L"sage"))
        return 0;
    SysFreeString(piece);
    if (!SLOT(data, 46, U, U, W **)(data, 8, 1, &piece) || piece)
        return 0;
    iid[0] = 0x2933bf86;
    if (SLOT(first, 0, U *, Dom **)(first, iid, &next) != 0x80004002 || next ||
        child(first, 16, &next) || !string_is(next, 7, L"Item"))
        return 0;
    release(next);
    release(data);
    release(comment);
    release(first);
    return 1;
}

static int exercise(Dom *o) {
    static const W config[] = L"<?xml version='1.0' encoding='utf-8'?>\r\n"
        L"<Setup language='de'><!--message--><Item name='A&amp;B'>one</Item>"
        L"<Item name='second'><Label>two&#x20;<![CDATA[<3]]>&#33;</Label></Item></Setup>";
    Dom *root, *list, *entry, *attr, *map;
    if (SLOT(o, 63, Bool)(o, 0) || SLOT(o, 68, Bool)(o, 0) || SLOT(o, 70, Bool)(o, 0) ||
        SLOT(o, 70, Bool)(o, -1) != 0x80004001 || !parse_is(o, config, 1))
        return 11;
    U ready;
    if (SLOT(o, 59, U *)(o, &ready) || ready != 4 || child(o, 45, &root) ||
        !string_is(root, 43, L"Setup") || !string_is(root, 26, L"onetwo <3!"))
        return 12;
    if (!comment_node(root))
        return 413;
    if (child(root, 17, &map) || lookup(map, 7, L"language", &attr) || !string_is(attr, 26, L"de"))
        return 13;
    release(attr);
    release(map);
    U count;
    if (lookup(root, 50, L"Item", &list) || SLOT(list, 8, U *)(list, &count) || count != 2 ||
        child(list, 9, &entry) || !string_is(entry, 26, L"one"))
        return 14;
    Value val;
    VariantInit(&val);
    W *key = SysAllocString(L"name");
    if (SLOT(entry, 44, W *, Value *)(entry, key, &val) || val.type != 8 || !equal(val.s, L"A&B") ||
        VariantClear(&val) || val.type || SLOT(entry, 45, W *, Value)(entry, key, val) != 0x80020005)
        return 15;
    SysFreeString(key);
    // Early-bound lookup with a plain UTF-16 pointer. Zero padding makes
    // the old blind read of the preceding BSTR length reproducible.
    static const W plain[] = {0, 0, 'n', 'a', 'm', 'e', 0};
    if (SLOT(entry, 44, const W *, Value *)(entry, plain + 2, &val) ||
        val.type != 8 || !equal(val.s, L"A&B") || VariantClear(&val) ||
        SLOT(entry, 47, const W *, Dom **)(entry, plain + 2, &attr) ||
        !string_is(attr, 26, L"A&B"))
        return 51;
    release(attr);
    if (SLOT(entry, 44, const W *, Value *)(entry, L"nam", &val) != 1 || val.type != 1 ||
        SLOT(entry, 47, const W *, Dom **)(entry, L"namex", &attr) != 1 || attr ||
        SLOT(entry, 47, const W *, Dom **)(entry, L"NAME", &attr) != 1 || attr)
        return 52;
    release(entry);
    if (lookup(o, 37, L"/Setup/Item[@name='second']/Label", &entry) ||
        !string_is(entry, 26, L"two <3!") || lookup(entry, 37, L"missing", &attr) != 1 || attr)
        return 16;
    release(entry);
    Dom *translated;
    if (lookup(o, 36, L"//Setup/Item[translate(@name, 'ABCDEFGHIJKLMNOPQRSTUVWXYZ', "
                      L"'abcdefghijklmnopqrstuvwxyz')='a&b']", &translated) ||
        SLOT(translated, 8, U *)(translated, &count) || count != 1 ||
        child(translated, 9, &entry) || !string_is(entry, 26, L"one"))
        return 53;
    release(entry);
    release(translated);
    if (lookup(o, 37, L"//Item[ translate(@name,'AAB&','xyZ') = 'xZ' ]", &entry) ||
        !string_is(entry, 26, L"one"))
        return 54;
    Value content = {0};
    if (SLOT(entry, 8, Value *)(entry, &content) != 1 || content.type != 1 ||
        SLOT(entry, 30, Value *)(entry, &content) || content.type != 8 ||
        !equal(content.s, L"one") || VariantClear(&content))
        return 178;
    release(entry);
    if (lookup(o, 37, L"//Item[translate(@missing,'a','b')='']", &entry))
        return 55;
    release(entry);
    if (lookup(o, 37, L"//Item[translate(@name,'A')='a']", &entry) != 0x80070057 || entry ||
        lookup(o, 37, L"//Item[translate(@name,'A','a')='a']", &entry) != 1 || entry)
        return 56;
    if (lookup(o, 37, L"//Item/@name", &attr) || !string_is(attr, 7, L"name") ||
        !string_is(attr, 26, L"A&B"))
        return 17;
    Value datatype = {0};
    if (SLOT(attr, 32, Value *)(attr, NULL) != 0x80070057 ||
        SLOT(attr, 32, Value *)(attr, &datatype) != 1 || datatype.type != 1 ||
        automation(attr, L"dataType", 26, 2, NULL, &datatype) != 1 || datatype.type != 1)
        return 179;
    Value typed = {0}, late = {0};
    if (SLOT(attr, 30, Value *)(attr, NULL) != 0x80004003 ||
        SLOT(attr, 30, Value *)(attr, &typed) || typed.type != 8 ||
        automation(attr, L"nodeTypedValue", 25, 2, NULL, &late) || late.type != 8 ||
        typed.s == late.s || !equal(typed.s, L"A&B") || !equal(late.s, L"A&B"))
        return 176;
    release(attr);
    if (!parse_is(o, L"<n xmlns:t='urn:schemas-microsoft-com:datatypes' t:dt='i4' a='x'>42</n>", 1) ||
        child(o, 45, &entry) || SLOT(entry, 32, Value *)(entry, &datatype) ||
        datatype.type != 8 || !equal(datatype.s, L"i4") || VariantClear(&datatype) ||
        automation(entry, L"dataType", 26, 2, NULL, &datatype) || datatype.type != 8 ||
        !equal(datatype.s, L"i4") || VariantClear(&datatype) ||
        lookup(o, 37, L"//n/@a", &attr) || SLOT(attr, 32, Value *)(attr, &datatype) != 1 ||
        datatype.type != 1)
        return 180;
    release(attr);
    release(entry);
    if (!parse_is(o, L"<bad>\n</wrong>", 0) || child(o, 45, &entry) != 1 || entry)
        return 18;
    if (!equal(typed.s, L"A&B") || !equal(late.s, L"A&B") ||
        VariantClear(&typed) || VariantClear(&late))
        return 177;
    Dom *error;
    U code, line;
    if (child(o, 60, &error) || SLOT(error, 7, U *)(error, &code) || !code ||
        SLOT(error, 11, U *)(error, &line) || line != 2 ||
        !string_is(error, 8, L"") || !string_is(error, 10, L"</wrong>"))
        return 19;
    release(error);
    int details = retained_error_test(o);
    if (details)
        return details;
    // Retained objects still own their original data after a failed reload.
    if (!string_is(root, 7, L"Setup") || child(list, 9, &entry) || !string_is(entry, 26, L"two <3!"))
        return 20;
    release(entry);
    release(list);
    release(root);

    static const W *const bad[] = {
        L"", L"<a>", L"<a/><b/>", L"<a x='1' x='2'/>", L"<a>&unknown;</a>", L"<a>&#0;</a>",
        L"<a>&#x110000;</a>", L"<a>&#xD800;</a>", L"<a x='<'/>", L"<a><!--x--y--></a>",
        L"<!DOCTYPE a SYSTEM 'https://invalid.invalid/a'><a/>",
        L"<!DOCTYPE a [<!ENTITY x SYSTEM 'file:///local'>]><a>&x;</a>"
    };
    for (U i = 0; i < sizeof(bad) / sizeof(*bad); ++i)
        if (!parse_is(o, bad[i], 0))
            return 21;
    if (!load_is(o, L"https://invalid.invalid/data.xml", 0) || !load_is(o, L"\\\\host\\data.xml", 0) ||
        !load_is(o, L"file:///local", 0))
        return 22;
    if (!memory_test(o)) return 120;
    W *embedded = SysAllocStringLen(L"<a/>\0x", 6);
    Bool ok;
    if (!embedded || SysStringLen(embedded) != 6 || SysStringByteLen(embedded) != 12 ||
        SLOT(o, 65, W *, Bool *)(o, embedded, &ok) != 1 || ok)
        return 23;
    SysFreeString(embedded);
    static const char utf8[] = "\xef\xbb\xbf<t>caf\xc3\xa9 &#x1f642;</t>";
    static const W utf16[] = L"\ufeff<t>Gr\u00fc\u00dfe</t>";
    static const unsigned char be[] = {254,255,0,'<',0,'x',0,'>',0,'1',0,'<',0,'/',0,'x',0,'>'};
    static const W alias[] = L"\xfeff<?xml version='1.0' encoding='unicode'?><r>\x00fc</r>";
    static const char mismatch[] = "<?xml version='1.0' encoding='unicode'?><r>utf8</r>";
    unsigned char reversed[sizeof(alias) - 2];
    for (U i = 0; i < sizeof(reversed); ++i)
        reversed[i] = ((const unsigned char *)alias)[i ^ 1];
    if (!file_test(o, alias, sizeof(alias) - 2, L"\x00fc") ||
        !file_test(o, mismatch, sizeof(mismatch) - 1, NULL) ||
        !file_test(o, reversed, sizeof(reversed), NULL))
        return 91;
    if (!file_test(o, utf8, sizeof(utf8) - 1, L"caf\u00e9 \U0001f642") ||
        !file_test(o, utf16, sizeof(utf16) - 2, L"Gr\u00fc\u00dfe") ||
        !file_test(o, be, sizeof(be), L"1") || !file_test(o, "<t>\xc0\x80</t>", 9, NULL))
        return 24;
    Value arg = {.type = 11, .b = 0};
    if (automation(o, L"Async", 61, 4, &arg, NULL))
        return 25;
    arg = (Value){.type = 8, .s = SysAllocString(L"<hello>World</hello>")};
    if (automation(o, L"loadXML", 63, 1, &arg, &val) || val.type != 11 || val.b != -1)
        return 26;
    VariantClear(&arg);
    if (automation(o, L"documentElement", 40, 2, NULL, &val) || val.type != 9 || !val.object ||
        automation(val.object, L"text", 24, 2, NULL, &arg) || arg.type != 8 || !equal(arg.s, L"World"))
        return 27;
    if (VariantClear(&arg) || VariantClear(&val))
        return 28;
    if (!depth_test(o, 128, 1) || lookup(o, 36, L"//a", &list) ||
        SLOT(list, 8, U *)(list, &count) || count != 128 || !depth_test(o, 129, 0))
        return 29;
    if (SLOT(list, 7, U, Dom **)(list, 127, &entry) || !string_is(entry, 34, L"<a></a>"))
        return 30;
    release(entry);
    release(list);
    int cloned = clone_test(o);
    int replaced = cloned ? cloned : replace_test(o);
    int appended = replaced ? replaced : append_test(o);
    if (!appended)
        appended = edit_test(o);
    int built = appended ? appended : append_many(o);
    return built ? built : save_test(o);
}

typedef struct { Dom *ordinary, *doc, *root, *model; } Shared;

static U add_children(Shared *shared) {
    for (U i = 0; i < 80; ++i) {
        Dom *copy;
        if (clone(shared->model, -1, &copy) || append(shared->root, copy, NULL))
            return 83;
        release(copy);
    }
    return 0;
}

static U __stdcall xml_worker(void *arg) {
    Shared *shared = arg;
    Dom *tmp;
    if (CoInitializeEx(NULL, 0) || child(shared->ordinary, 45, &tmp) != 0x8001010e ||
        child(shared->doc, 45, &tmp) || !string_is(tmp, 7, L"root"))
        return 84;
    release(tmp);
    U hr = add_children(shared);
    CoUninitialize();
    return hr;
}

static int threaded_test(Dom *ordinary) {
    static const U doc3[4] = {0x2933bf96, 0x11d27b36, 0xc0000eb2, 0x603e984f};
    U cls[4], tid, code, count;
    Shared shared = {.ordinary = ordinary};
    if (CLSIDFromProgID(L"Msxml2.FreeThreadedDOMDocument.6.0", cls) ||
        cls[0] != 0x88d96a06 || CoCreateInstance(cls, NULL, 1, doc3, (void **)&shared.doc) ||
        !parse_is(shared.doc, L"<root><i a='1'/></root>", 1) ||
        child(shared.doc, 45, &shared.root) || child(shared.root, 13, &shared.model))
        return 85;
    Dom *list;
    if (child(shared.root, 12, &list))
        return 86;
    uintptr_t h = CreateThread(NULL, 0, xml_worker, &shared, 0, &tid);
    if (!h || add_children(&shared) || WaitForSingleObject(h, 10000) || !GetExitCodeThread(h, &code))
        return 87;
    CloseHandle(h);
    if (code)
        return code;
    if (SLOT(list, 8, U *)(list, &count) || count != 161)
        return 88;
    release(list);
    release(shared.model);
    release(shared.root);
    if (release(shared.doc))
        return 89;
    return 0;
}

static int validation_is(Dom *doc, U expected) {
    Dom *error = NULL;
    U code = 123;
    U hr = child(doc, 79, &error);
    if (!error)
        return 0;
    int match = hr == expected && !SLOT(error, 7, U *)(error, &code) && !!code == !!expected;
    release(error);
    return match;
}

static int schema_test(Dom *doc) {
    static const U collection[4] = {0x373984c8, 0x449bb845, 0xac45e791, 0xde6a0383};
    static const U collection2[4] = {0x50ea08b0, 0x4664dd1b, 0xf4c2509a, 0x9ad74b0f};
    U cls[4], n = 0;
    Dom *cache = NULL, *copy = NULL;
    if (CLSIDFromProgID(L"Msxml2.XMLSchemaCache.6.0", cls) || cls[0] != 0x88d96a07 ||
        CoCreateInstance(cls, NULL, 1, collection2, (void **)&cache) || !cache ||
        SLOT(cache, 0, const U *, Dom **)(cache, collection, &copy) || copy != cache)
        return 101;
    release(copy);
    if (CoCreateInstance(cls, NULL, 1, cls, (void **)&copy) || !copy || release(copy))
        return 102;
    W *uri = SysAllocString(L"urn:example");
    Value src = {.type = 9, .object = doc};
    Bool validate = 0;
    if (SLOT(cache, 16, Bool *)(cache, &validate) || validate != -1 ||
        SLOT(cache, 15, Bool)(cache, 0) || SLOT(cache, 16, Bool *)(cache, &validate) ||
        validate || SLOT(cache, 15, Bool)(cache, -1))
        return 103;
    if (!parse_is(doc, L"<xs:schema xmlns:xs='http://www.w3.org/2001/XMLSchema' "
                  L"targetNamespace='urn:example'><xs:element name='ok' type='xs:boolean'/>"
                  L"</xs:schema>", 1) ||
        SLOT(cache, 7, W *, Value)(cache, uri, src) || SLOT(cache, 14)(cache) ||
        SLOT(cache, 10, U *)(cache, &n) || n != 1)
        return 104;
    W *name = NULL;
    if (SLOT(cache, 11, U, W **)(cache, 0, &name) || !equal(name, L"urn:example"))
        return 105;
    SysFreeString(name);
    if (!parse_is(doc, L"<schema/>", 1) || !SLOT(cache, 7, W *, Value)(cache, uri, src) ||
        lookup(cache, 8, L"urn:example", &copy) || !copy)
        return 106;
    Dom *root = NULL;
    if (child(copy, 45, &root) || !root || !string_is(root, 7, L"xs:schema"))
        return 107;
    release(root);
    release(copy);
    Value ref = {.type = 9, .object = cache}, current = {0};
    if (SLOT(doc, 78, Value)(doc, ref) || SLOT(doc, 77, Value *)(doc, &current) ||
        current.type != 9 || current.object != cache || VariantClear(&current))
        return 108;
    if (automation(doc, L"schemas", 201, 8, &ref, NULL) ||
        automation(doc, L"schemas", 201, 2, NULL, &current) || current.type != 9 ||
        current.object != cache || VariantClear(&current) ||
        automation(cache, L"length", 6, 2, NULL, &current) || current.type != 3 ||
        current.bits != 1 || VariantClear(&current))
        return 114;
    if (!parse_is(doc, L"<ok xmlns='urn:example'>true</ok>", 1) || !validation_is(doc, 0) ||
        !parse_is(doc, L"<ok xmlns='urn:example'>invalid</ok>", 1) || !validation_is(doc, 1) ||
        !parse_is(doc, L"<ok xmlns='urn:other'>true</ok>", 1) || !validation_is(doc, 1))
        return 110;
    if (SLOT(doc, 68, Bool)(doc, -1) || !parse_is(doc, L"<ok xmlns='urn:example'>0</ok>", 1) ||
        !parse_is(doc, L"<ok xmlns='urn:example'>2</ok>", 0) || SLOT(doc, 68, Bool)(doc, 0))
        return 111;
    if (!parse_is(doc,
                  L"<xs:schema xmlns:xs='http://www.w3.org/2001/XMLSchema' xmlns:t='urn:example' "
                  L"targetNamespace='urn:example' elementFormDefault='qualified'>"
                  L"<xs:simpleType name='Key'><xs:restriction base='xs:string'>"
                  L"<xs:pattern value='[A-Z]{2}-[0-9]{3}'/></xs:restriction></xs:simpleType>"
                  L"<xs:element name='bag'><xs:complexType><xs:all>"
                  L"<xs:element name='flag' type='xs:boolean' minOccurs='0'/>"
                  L"<xs:element name='title' type='xs:string'/></xs:all>"
                  L"<xs:attribute name='key' type='t:Key' use='required'/>"
                  L"</xs:complexType></xs:element></xs:schema>", 1) ||
        SLOT(cache, 7, W *, Value)(cache, uri, src) || SLOT(cache, 10, U *)(cache, &n) || n != 1)
        return 112;
    if (!parse_is(doc, L"<bag xmlns='urn:example' key='AB-123'><title/><flag>1</flag></bag>", 1) ||
        !validation_is(doc, 0) || !parse_is(doc, L"<bag xmlns='urn:example'><title/></bag>", 1) ||
        !validation_is(doc, 1) || !parse_is(doc, L"<bag xmlns='urn:example' key='AB-123'/>", 1) ||
        !validation_is(doc, 1) ||
        !parse_is(doc, L"<bag xmlns='urn:example' key='AB-12x'><title/></bag>", 1) ||
        !validation_is(doc, 1))
        return 113;
    if (automation(doc, L"validate", 202, 1, NULL, &current) != 1 ||
        current.type != 9 || !current.object || VariantClear(&current))
        return 115;
    // A rejected replacement must leave the previous declaration intact.
    if (!parse_is(doc, L"<xs:schema xmlns:xs='http://www.w3.org/2001/XMLSchema' "
                  L"targetNamespace='urn:example'><xs:element name='bag' fixed='v'/>"
                  L"</xs:schema>", 1) || SLOT(cache, 7, W *, Value)(cache, uri, src) != 0x80004001 ||
        !parse_is(doc, L"<bag xmlns='urn:example' key='AB-123'><title/></bag>", 1) ||
        !validation_is(doc, 0))
        return 116;
    if (!parse_is(doc, L"<xs:schema xmlns:xs='http://www.w3.org/2001/XMLSchema' "
                  L"targetNamespace='urn:example'><xs:element name='bag' minOccurs='3' maxOccurs='1'/>"
                  L"</xs:schema>", 1) || SLOT(cache, 7, W *, Value)(cache, uri, src) != 0x80070057)
        return 117;
    if (!parse_is(doc,
                  L"<xs:schema xmlns:xs='http://www.w3.org/2001/XMLSchema' xmlns:t='urn:example' "
                  L"targetNamespace='urn:example' elementFormDefault='qualified'>"
                  L"<xs:group name='items'><xs:sequence><xs:choice>"
                  L"<xs:element name='ok' type='xs:boolean'/><xs:sequence>"
                  L"<xs:element name='x' type='xs:string'/><xs:element name='y' type='xs:string'/>"
                  L"</xs:sequence></xs:choice></xs:sequence></xs:group>"
                  L"<xs:element name='root'><xs:complexType><xs:sequence>"
                  L"<xs:group ref='t:items' minOccurs='1' maxOccurs='2'/>"
                  L"</xs:sequence></xs:complexType></xs:element></xs:schema>", 1) ||
        SLOT(cache, 7, W *, Value)(cache, uri, src))
        return 121;
    if (!parse_is(doc, L"<root xmlns='urn:example'><x/><y/><ok>1</ok></root>", 1) ||
        !validation_is(doc, 0) || !parse_is(doc, L"<root xmlns='urn:example'><x/></root>", 1) ||
        !validation_is(doc, 1) || !parse_is(doc, L"<root xmlns='urn:example'/>", 1) ||
        !validation_is(doc, 1) ||
        !parse_is(doc, L"<root xmlns='urn:example'><ok>0</ok><ok>0</ok><ok>0</ok></root>", 1) ||
        !validation_is(doc, 1) || !parse_is(doc, L"<root xmlns='urn:example'><ok>x</ok></root>", 1) ||
        !validation_is(doc, 1))
        return 122;
    if (!parse_is(doc,
                  L"<xs:schema xmlns:xs='http://www.w3.org/2001/XMLSchema' xmlns:t='urn:example' "
                  L"targetNamespace='urn:example'><xs:element name='amount'><xs:simpleType>"
                  L"<xs:restriction base='xs:unsignedInt'><xs:minInclusive value='8'/>"
                  L"<xs:maxInclusive value='40'/></xs:restriction></xs:simpleType></xs:element>"
                  L"<xs:element name='root'><xs:complexType><xs:sequence>"
                  L"<xs:element ref='t:amount'/><xs:element name='x' type='xs:integer'/>"
                  L"</xs:sequence></xs:complexType></xs:element></xs:schema>", 1) ||
        SLOT(cache, 7, W *, Value)(cache, uri, src))
        return 123;
    if (!parse_is(doc, L"<t:root xmlns:t='urn:example'><t:amount> +8 </t:amount><x>-5</x></t:root>", 1) ||
        !validation_is(doc, 0) || !parse_is(doc, L"<amount xmlns='urn:example'>40</amount>", 1) ||
        !validation_is(doc, 0) || !parse_is(doc, L"<amount xmlns='urn:example'>41</amount>", 1) ||
        !validation_is(doc, 1) || !parse_is(doc, L"<amount xmlns='urn:example'>7</amount>", 1) ||
        !validation_is(doc, 1) || !parse_is(doc, L"<amount xmlns='urn:example'>4294967305</amount>", 1) ||
        !validation_is(doc, 1))
        return 124;
    if (!parse_is(doc,
                  L"<xs:schema xmlns:xs='http://www.w3.org/2001/XMLSchema' xmlns:t='urn:example' "
                  L"targetNamespace='urn:example'><xs:simpleType name='code'>"
                  L"<xs:restriction base='xs:string'><xs:pattern value='[^|]{3,8}'/>"
                  L"</xs:restriction></xs:simpleType><xs:simpleType name='pin'>"
                  L"<xs:restriction base='t:code'><xs:pattern value='(A|BC)[0-9]+|Z\\*.*'/>"
                  L"</xs:restriction></xs:simpleType><xs:element name='item'><xs:complexType>"
                  L"<xs:simpleContent><xs:extension base='t:pin'>"
                  L"<xs:attribute name='ok' type='xs:boolean' use='required'/>"
                  L"</xs:extension></xs:simpleContent></xs:complexType></xs:element></xs:schema>", 1) ||
        SLOT(cache, 7, W *, Value)(cache, uri, src))
        return 125;
    if (!parse_is(doc, L"<item xmlns='urn:example' ok='true'>BC1</item>", 1) ||
        !validation_is(doc, 0) || !parse_is(doc, L"<item xmlns='urn:example' ok='0'>Z*x</item>", 1) ||
        !validation_is(doc, 0) || !parse_is(doc, L"<item xmlns='urn:example' ok='1'>A1</item>", 1) ||
        !validation_is(doc, 1) || !parse_is(doc, L"<item xmlns='urn:example' ok='1'>Z*|</item>", 1) ||
        !validation_is(doc, 1) || !parse_is(doc, L"<item xmlns='urn:example' ok='1'>BCX</item>", 1) ||
        !validation_is(doc, 1) || !parse_is(doc, L"<item xmlns='urn:example'>BC1</item>", 1) ||
        !validation_is(doc, 1))
        return 126;
    // A caller can use an empty collection key for a schema that declares
    // a target namespace. Instance matching must still use that namespace.
    W *empty = SysAllocString(L"");
    if (!empty || !parse_is(doc, L"<xs:schema xmlns:xs='http://www.w3.org/2001/XMLSchema' "
                  L"targetNamespace='urn:other'><xs:element name='ok' type='xs:boolean'/>"
                  L"</xs:schema>", 1) || SLOT(cache, 7, W *, Value)(cache, uri, src) != 0x80070057 ||
        SLOT(cache, 7, W *, Value)(cache, empty, src) || lookup(cache, 8, L"", &copy) || !copy)
        return 118;
    release(copy);
    if (!parse_is(doc, L"<ok xmlns='urn:other'>true</ok>", 1) || !validation_is(doc, 0) ||
        !parse_is(doc, L"<ok xmlns='urn:other'>invalid</ok>", 1) || !validation_is(doc, 1) ||
        !parse_is(doc, L"<ok>true</ok>", 1) || !validation_is(doc, 1) ||
        SLOT(cache, 9, W *)(cache, empty))
        return 119;
    SysFreeString(empty);
    if (SLOT(doc, 78, Value)(doc, ((Value){.type = 1})) ||
        SLOT(cache, 9, W *)(cache, uri) || lookup(cache, 8, L"urn:example", &copy) != 1 ||
        copy || SLOT(cache, 10, U *)(cache, &n) || n || release(cache))
        return 109;
    SysFreeString(uri);
    return 0;
}

static U parameter(Dom *proc, const W *name, const W *value) {
    W *key = SysAllocString(name);
    Value v = {.type = 8, .s = SysAllocString(value)};
    U hr = SLOT(proc, 18, W *, Value, W *)(proc, key, v, NULL);
    SysFreeString(key);
    VariantClear(&v);
    return hr;
}

static int transform_test(Dom *doc) {
    static const U template_id[4] = {0x2933bf93, 0x11d27b36, 0xc0000eb2, 0x603e984f};
    static const U processor_id[4] = {0x2933bf92, 0x11d27b36, 0xc0000eb2, 0x603e984f};
    static const U dom_id[4] = {0x2933bf81, 0x11d27b36, 0xc0000eb2, 0x603e984f};
    U cls[4];
    Dom *sheet = NULL, *style = NULL, *proc = NULL, *other = NULL;
    if (CLSIDFromProgID(L"Msxml2.XSLTemplate.6.0", cls) || cls[0] != 0x88d96a08 ||
        CoCreateInstance(cls, NULL, 1, template_id, (void **)&sheet) ||
        CLSIDFromProgID(L"Msxml2.FreeThreadedDOMDocument.6.0", cls) ||
        CoCreateInstance(cls, NULL, 1, dom_id, (void **)&style))
        return 121;
    if (!parse_is(style,
          L"<x:transform version='1.0' xmlns:x='http://www.w3.org/1999/XSL/Transform'>"
          L"<x:output method='xml' omit-xml-declaration='yes'/><x:param name='uri'/>"
          L"<x:template match='*'><x:element name='{local-name()}' namespace='{$uri}'>"
          L"<x:apply-templates select='node() | @*'/></x:element></x:template>"
          L"<x:template match='@*'><x:copy/></x:template></x:transform>", 1) ||
        SLOT(sheet, 7, Dom *)(sheet, style) || child(sheet, 9, &proc) ||
        SLOT(proc, 0, const U *, Dom **)(proc, processor_id, &other) || other != proc)
        return 122;
    release(other);
    Bool done = 0;
    Value input = {.type = 9, .object = doc}, output = {.type = 9, .object = style}, result = {0};
    const W *expected = L"<r xmlns=\"urn:test\" key=\"a&amp;b\">a&lt;b</r>";
    if (!parse_is(doc, L"<r key='a&amp;b'>a&lt;b</r>", 1) ||
        SLOT(proc, 7, Value)(proc, input) || parameter(proc, L"uri", L"urn:test") ||
        SLOT(proc, 15, Bool *)(proc, &done) || done != -1 ||
        SLOT(proc, 14, Value *)(proc, &result) || result.type != 8 || !equal(result.s, expected) ||
        VariantClear(&result))
        return 123;
    if (SLOT(proc, 13, Value)(proc, output) || SLOT(proc, 15, Bool *)(proc, &done) ||
        done != -1 || !string_is(style, 34, expected) || SLOT(proc, 16)(proc) ||
        child(proc, 9, &other) || other != sheet)
        return 124;
    release(other);
    release(proc);
    if (!parse_is(style,
          L"<x:stylesheet version='1.0' xmlns:x='http://www.w3.org/1999/XSL/Transform'>"
          L"<x:template match='/'><x:value-of select=\"document('external.xml')\"/>"
          L"</x:template></x:stylesheet>", 1) || SLOT(sheet, 7, Dom *)(sheet, style) ||
        child(sheet, 9, &proc) || SLOT(proc, 7, Value)(proc, input) ||
        SLOT(proc, 13, Value)(proc, output) || SLOT(proc, 15, Bool *)(proc, &done) != 0x80004001 ||
        done || child(style, 45, &other) || !string_is(other, 7, L"x:stylesheet"))
        return 125;
    release(other);
    release(proc);
    if (!parse_is(style,
          L"<x:stylesheet version='1.0' xmlns:x='http://www.w3.org/1999/XSL/Transform'>"
          L"<x:include href='external.xsl'/></x:stylesheet>", 1) ||
        SLOT(sheet, 7, Dom *)(sheet, style) != 0x80004001)
        return 127;
    if (!parse_is(style,
          L"<x:stylesheet version='1.0' xmlns:x='http://www.w3.org/1999/XSL/Transform'>"
          L"<x:output omit-xml-declaration='yes'/><x:template match='/'>"
          L"<x:call-template name='join'><x:with-param name='list' select=\"' a   b '\"/>"
          L"</x:call-template></x:template><x:template name='join'><x:param name='list'/>"
          L"<x:variable name='norm' select='normalize-space($list)'/>"
          L"<x:if test=\"contains($norm, ' ')\"><x:element name='pair'>"
          L"<x:value-of select=\"concat(substring-before($norm, ' '), ':', substring-after($norm, ' '))\"/>"
          L"</x:element></x:if></x:template></x:stylesheet>", 1) ||
        SLOT(sheet, 7, Dom *)(sheet, style) || child(sheet, 9, &proc) ||
        SLOT(proc, 7, Value)(proc, input) || SLOT(proc, 15, Bool *)(proc, &done) || !done ||
        SLOT(proc, 14, Value *)(proc, &result) || result.type != 8 ||
        !equal(result.s, L"<pair>a:b</pair>") || VariantClear(&result))
        return 128;
    release(proc);
    if (!parse_is(style,
          L"<x:stylesheet version='1.0' xmlns:x='http://www.w3.org/1999/XSL/Transform'"
          L" xmlns:f='urn:schemas-microsoft-com:xslt' xmlns:s='urn:source'>"
          L"<x:output omit-xml-declaration='yes'/><x:variable name='uri' select=\"'urn:extra'\"/>"
          L"<x:variable name='tree'><x:element name='p:holder' namespace='{$uri}'/></x:variable>"
          L"<x:template match='/*'><x:element name='{local-name()}' namespace='{namespace-uri()}'>"
          L"<x:copy-of select='f:node-set($tree)//namespace::*'/>"
          L"<x:apply-templates select='node() | @*'/></x:element></x:template>"
          L"<x:template match='*'><x:element name='child'/></x:template>"
          L"<x:template match='@*'><x:attribute name='other'><x:value-of select='.'/></x:attribute></x:template>"
          L"<x:template match=\"/s:r/@key[namespace-uri() = '']\">"
          L"<x:attribute name='key'>p</x:attribute></x:template></x:stylesheet>", 1) ||
        !parse_is(doc, L"<a:r xmlns:a='urn:source' key='old' a:key='keep'><e/></a:r>", 1) ||
        SLOT(sheet, 7, Dom *)(sheet, style) || child(sheet, 9, &proc) ||
        SLOT(proc, 7, Value)(proc, input) || SLOT(proc, 15, Bool *)(proc, &done) || !done ||
        SLOT(proc, 14, Value *)(proc, &result) || result.type != 8 ||
        !equal(result.s, L"<r xmlns=\"urn:source\" xmlns:p=\"urn:extra\" key=\"p\" other=\"keep\">"
                         L"<child xmlns=\"\"/></r>") || VariantClear(&result))
        return 129;
    release(proc);
    if (!parse_is(style,
          L"<x:stylesheet version='1.0' xmlns:x='http://www.w3.org/1999/XSL/Transform'"
          L" xmlns:msxsl='urn:untrusted'><x:variable name='tree'>"
          L"<x:element name='p:holder' namespace='urn:extra'/></x:variable>"
          L"<x:template match='/*'><x:element name='r'>"
          L"<x:copy-of select='msxsl:node-set($tree)//namespace::*'/></x:element>"
          L"</x:template></x:stylesheet>", 1) || SLOT(sheet, 7, Dom *)(sheet, style) ||
        child(sheet, 9, &proc) || SLOT(proc, 7, Value)(proc, input) ||
        SLOT(proc, 15, Bool *)(proc, &done) != 0x80004001 || done)
        return 130;
    release(proc);
    // Both probes use equally long strings. The first differs on the
    // initial unit at every offset, the second only on the last unit.
    static W hay[8193], needle[1025];
    for (U j = 0; j < 8192; ++j)
        hay[j] = 'a';
    for (U j = 0; j < 1024; ++j)
        needle[j] = 'a';
    needle[0] = 'b';
    if (!parse_is(style,
          L"<x:stylesheet version='1.0' xmlns:x='http://www.w3.org/1999/XSL/Transform'>"
          L"<x:output omit-xml-declaration='yes'/><x:param name='hay'/><x:param name='needle'/>"
          L"<x:template match='/'><x:if test='not(contains($hay, $needle))'>"
          L"<x:element name='absent'/></x:if></x:template></x:stylesheet>", 1) ||
        SLOT(sheet, 7, Dom *)(sheet, style) || child(sheet, 9, &proc) ||
        SLOT(proc, 7, Value)(proc, input) || parameter(proc, L"hay", hay) ||
        parameter(proc, L"needle", needle) || SLOT(proc, 15, Bool *)(proc, &done) || !done ||
        SLOT(proc, 14, Value *)(proc, &result) || result.type != 8 ||
        !equal(result.s, L"<absent/>") || VariantClear(&result))
        return 131;
    needle[0] = 'a';
    needle[1023] = 'b';
    if (parameter(proc, L"needle", needle) ||
        SLOT(proc, 15, Bool *)(proc, &done) != 0x80004001 || done)
        return 132;
    release(proc);
    if (release(style) || release(sheet))
        return 126;
    return 0;
}

static int variant_test(Dom *doc) {
    const W text[] = {'A', 0, 'B'};
    Value a = {.type = 8, .s = SysAllocStringLen(text, 3)}, b = {0};
    if (!a.s || VariantCopy(&b, &a) || b.type != 8 || a.s == b.s || SysStringLen(b.s) != 3 ||
        b.s[0] != 'A' || b.s[1] || b.s[2] != 'B' || b.s[3] || VariantClear(&a) ||
        VariantCopy(&b, &b) || SysStringLen(b.s) != 3 || VariantClear(&b))
        return 141;
    // The destination owns its reference. BYREF copies keep the original
    // indirection, and conversion dereferences without freeing the source.
    a = (Value){.type = 9, .object = doc};
    U refs = SLOT(doc, 1)(doc);
    if (VariantCopy(&b, &a) || b.object != doc || release(doc) != refs || VariantClear(&b))
        return 142;
    // In-place integer coercion must replace the payload with a real BSTR.
    a = (Value){.type = 3, .bits = 1};
    if (VariantChangeTypeEx(&a, &a, 0x407, 0, 8) || a.type != 8 || !equal(a.s, L"1") ||
        VariantChangeTypeEx(&a, &a, 0x407, 0, 11) || a.type != 11 || a.b != -1 ||
        VariantChangeTypeEx(&a, &a, 0x409, 2, 8) || a.type != 8 || !equal(a.s, L"True") ||
        VariantClear(&a))
        return 148;
    Value index = {.type = 3, .bits = 123};
    a = (Value){.type = 0x400c, .object = (Dom *)&index};
    if (VariantCopy(&b, &a) || b.type != 0x400c || b.object != a.object ||
        VariantChangeType(&b, &b, 0, 8) || b.type != 8 || !equal(b.s, L"123") ||
        index.type != 3 || index.bits != 123 || VariantClear(&b))
        return 143;
    a = (Value){.type = 8, .s = SysAllocString(L" -2147483648 ")};
    if (VariantChangeType(&a, &a, 0, 3) || a.type != 3 || (int32_t)a.bits != INT32_MIN ||
        VariantChangeType(&a, &a, 0, 8) || !equal(a.s, L"-2147483648") ||
        VariantChangeType(&a, &a, 0, 2) != 0x8002000a || !equal(a.s, L"-2147483648") ||
        VariantClear(&a))
        return 144;
    a = (Value){.type = 11, .b = -1};
    if (VariantChangeType(&a, &a, 2, 8) || !equal(a.s, L"True") ||
        VariantChangeType(&a, &a, 0, 11) || a.b != -1)
        return 145;
    a = (Value){.type = 8, .s = SysAllocString(L"xmlns:x='urn:app'")};
    W *key = SysAllocString(L"SelectionNamespaces");
    if (VariantCopy(&b, &a) || VariantClear(&a) || SLOT(doc, 80, W *, Value)(doc, key, b) ||
        VariantChangeType(&b, &b, 0, 3) != 0x80020005 || VariantClear(&b) ||
        SLOT(doc, 81, W *, Value *)(doc, key, &b) || !equal(b.s, L"xmlns:x='urn:app'") ||
        VariantClear(&b))
        return 146;
    SysFreeString(key);
    return 0;
}

static int context_test(Dom *doc) {
    Dom *root = NULL, *same = NULL, *list = NULL;
    U count;
    if (!parse_is(doc, L"<r><a/></r>", 1) || child(doc, 45, &root) ||
        lookup(doc, 37, L"/", &same) || same != doc)
        return 151;
    release(same);
    if (lookup(root, 37, L".", &same) || same != root)
        return 152;
    release(same);
    // Re-enumeration must preserve COM identity while the first
    // reference remains alive, including across nested enumerations.
    Dom *first, *copy, *other;
    if (child(root, 13, &first) || child(root, 12, &list) ||
        SLOT(list, 7, U, Dom **)(list, 0, &same) || same != first)
        return 197;
    release(same);
    release(list);
    if (lookup(doc, 37, L"/r/a", &same) || same != first ||
        child(same, 11, &other) || other != root)
        return 198;
    release(same);
    release(other);
    if (clone(doc, -1, &copy) || lookup(copy, 37, L"/r/a", &other) || other == first)
        return 199;
    release(other);
    release(copy);
    release(first);
    if (lookup(root, 36, L"/", &list) || SLOT(list, 8, U *)(list, &count) || count != 1 ||
        child(list, 9, &same) || same != doc)
        return 153;
    release(same);
    if (child(list, 9, &same) != 1 || same || SLOT(list, 10)(list) ||
        child(list, 9, &same) || same != doc)
        return 154;
    release(same);
    release(list);
    if (lookup(root, 36, L".", &list) || !parse_is(doc, L"<new/>", 1) ||
        SLOT(list, 7, U, Dom **)(list, 0, &same) || same != root)
        return 155;
    release(same);
    release(list);
    if (lookup(root, 37, L"/", &same) || same == doc ||
        !string_is(same, 34, L"<r><a/></r>"))
        return 156;
    release(same);
    release(root);
    if (lookup(doc, 37, L"//", &same) != 0x80070057 || same ||
        lookup(doc, 37, L"./", &same) != 0x80070057 || same ||
        lookup(doc, 37, L"*", &same) || !string_is(same, 7, L"new"))
        return 157;
    release(same);
    return 0;
}

IMPORT void __stdcall CoTaskMemFree(void *);

typedef struct { U a, b, c, d; } FolderId;
static int same_id(FolderId a, FolderId b) {
    return a.a == b.a && a.b == b.b && a.c == b.c && a.d == b.d;
}

typedef struct {
    U category;
    W *name, *description;
    FolderId parent;
    W *relative, *parsing, *tooltip, *localized, *icon, *security;
    U attributes, flags;
    FolderId type;
} FolderDefinition;
_Static_assert(sizeof(FolderDefinition) == (sizeof(void *) == 8 ? 112 : 76), "KNOWNFOLDER_DEFINITION");

static void free_definition(FolderDefinition *d) {
    CoTaskMemFree(d->name);
    CoTaskMemFree(d->description);
    CoTaskMemFree(d->relative);
    CoTaskMemFree(d->parsing);
    CoTaskMemFree(d->tooltip);
    CoTaskMemFree(d->localized);
    CoTaskMemFree(d->icon);
    CoTaskMemFree(d->security);
}

static int task_string_is(const W *s, const W *expected) {
    if (!s)
        return 0;
    while (*s && *s == *expected) {
        ++s;
        ++expected;
    }
    return *s == *expected;
}

// Discover folders the way deployment tools do, then use each canonical
// name to locate the same folder again. Strings outlive the COM object.
static int check_definition(Dom *m, const FolderId *id) {
    Dom *folder = NULL, *again = NULL;
    FolderDefinition d;
    FolderId type = {1, 2, 3, 4}, roundtrip = {0};
    U category = 0;
    if (SLOT(m, 6, const FolderId *, Dom **)(m, id, &folder) || !folder ||
        SLOT(folder, 4, U *)(folder, &category) ||
        SLOT(folder, 9, FolderId *)(folder, &type) ||
        SLOT(folder, 11, FolderDefinition *)(folder, &d))
        return 171;
    release(folder);
    if (!d.name || !*d.name || d.category != category || !same_id(d.type, type) ||
        SLOT(m, 7, const W *, Dom **)(m, d.name, &again) || !again ||
        SLOT(again, 3, FolderId *)(again, &roundtrip) || !same_id(*id, roundtrip))
        return 172;
    release(again);
    if (category == 2 && d.relative)
        return 173;
    if (id->a == 0xfd228cb7 && (!task_string_is(d.name, L"Fonts") ||
                               !same_id(type, (FolderId){0})))
        return 174;
    if (id->a == 0xfdd39ad0) {
        const FolderId profile = {0x5e6c858f, 0x47600e22, 0x33eafe9a, 0x7371b617};
        if (category != 4 || !same_id(d.parent, profile) ||
            !task_string_is(d.relative, L"Documents"))
            return 175;
    }
    free_definition(&d);
    return 0;
}

// GetPath returns a task-allocated LPWSTR, not an Automation BSTR.
static int folder_is(Dom *folder, FolderId expected, const W *path) {
    FolderId id = {0};
    U category = 0, caps = 0;
    W *s = NULL;
    if (SLOT(folder, 3, FolderId *)(folder, &id) || !same_id(id, expected) ||
        SLOT(folder, 4, U *)(folder, &category) || category != 2 /* KF_CATEGORY_FIXED */ ||
        SLOT(folder, 10, U *)(folder, &caps) || (caps & 1) ||
        SLOT(folder, 6, U, W **)(folder, 0x4000 /* KF_FLAG_DONT_VERIFY */, &s) || !s)
        return 0;
    U i = 0;
    while (path[i] && path[i] == s[i])
        ++i;
    int match = path[i] == s[i];
    CoTaskMemFree(s);
    return match;
}

static int taskbar_activation(void) {
    static const U taskbar[4] = {0x56fdf344, 0x11d0fd6d, 0x60008a95, 0x90a0c997};
    static const U list[4] = {0x56fdf342, 0x11d0fd6d, 0x60008a95, 0x90a0c997};
    static const U list3[4] = {0xea1afb91, 0x4b869e28, 0x9f9ee990, 0xafef5e8a};
    static const U list4[4] = {0xc43dc798, 0x4bea95d1, 0x99bb3090, 0x1a3a98e2};
    Dom *m = NULL, *base = NULL;
    if (CoCreateInstance(taskbar, NULL, 1, list4, (void **)&m) || !m ||
        SLOT(m, 21, uintptr_t, U)(m, 0, 0) != 0x80004001 || release(m))
        return 0;
    m = NULL;
    if (CoCreateInstance(taskbar, NULL, 1, list3, (void **)&m) || !m ||
        SLOT(m, 3)(m) || SLOT(m, 0, const U *, Dom **)(m, list, &base) ||
        base != m || release(base) != 1)
        return 0;
    return SLOT(m, 9, uintptr_t, uint64_t, uint64_t)(m, 0, 0, 0) == 0x80070057 &&
           SLOT(m, 10, uintptr_t, U)(m, 0, 3) == 0x80070057 &&
           SLOT(m, 10, uintptr_t, U)(m, 0, 2) == 0x80070578 &&
           SLOT(m, 12, uintptr_t)(m, 0) == 0x80004001 && !release(m);
}

static int known_folders(void) {
    static const FolderId manager = {0x4df0c730, 0x4ae3df9d, 0x6baa5391, 0x5a79e982};
    static const FolderId iid = {0x8be2d872, 0x4d4786aa, 0xcc3276b7, 0x18700ca4};
    static const FolderId fonts = {0xfd228cb7, 0x4ae3ae11, 0xf3164c86, 0xfeb80a91};
    static const FolderId programs = {0x6d809377, 0x444b6af0, 0x77a35789, 0x0e20023f};
    static const FolderId common64 = {0x6365d5a7, 0x45e50f0d, 0xa50df687, 0x7d4f6a6b};
    static const FolderId common86 = {0xde974d24, 0x4d3ed9c6, 0x45f491bf, 0x17b92051};
    static const FolderId unknown = {0};
    Dom *m = NULL, *folder = NULL;
    if (CoCreateInstance(&manager, NULL, 1, &iid, (void **)&m) || !m)
        return 161;
    FolderId id = {0}, *ids = NULL;
    U csidl = 0, count = 0;
    if (SLOT(m, 3, U, FolderId *)(m, 20 /* CSIDL_FONTS */, &id) || !same_id(id, fonts) ||
        SLOT(m, 4, const FolderId *, U *)(m, &fonts, &csidl) || csidl != 20)
        return 162;
    if (SLOT(m, 5, FolderId **, U *)(m, &ids, &count) || !ids || !count)
        return 163;
    U seen_fonts = 0, seen_programs = 0;
    for (U i = 0; i < count; ++i) {
        int error = check_definition(m, &ids[i]);
        if (error)
            return error;
        seen_fonts += same_id(ids[i], fonts);
        seen_programs += same_id(ids[i], programs);
    }
    CoTaskMemFree(ids);
    if (seen_fonts != 1 || seen_programs != 1)
        return 164;
    if (SLOT(m, 6, const FolderId *, Dom **)(m, &fonts, &folder) || !folder ||
        !folder_is(folder, fonts, L"C:\\Windows\\Fonts"))
        return 165;
    release(folder);
    folder = NULL;
    if (SLOT(m, 7, const W *, Dom **)(m, L"ProgramFilesX64", &folder) || !folder ||
        !folder_is(folder, programs, L"C:\\Program Files"))
        return 166;
    release(folder);
    folder = NULL;
    if (SLOT(m, 7, const W *, Dom **)(m, L"ProgramFilesCommonX64", &folder) || !folder ||
        !folder_is(folder, common64, L"C:\\Program Files\\Common Files"))
        return 169;
    release(folder);
    folder = NULL;
    if (SLOT(m, 7, const W *, Dom **)(m, L"ProgramFilesCommonX86", &folder) || !folder ||
        !folder_is(folder, common86, L"C:\\Program Files (x86)\\Common Files"))
        return 170;
    release(folder);
    folder = (Dom *)1;
    if (SLOT(m, 6, const FolderId *, Dom **)(m, &unknown, &folder) != 0x80070057 || folder)
        return 167;
    folder = (Dom *)1;
    if (SLOT(m, 7, const W *, Dom **)(m, L"MissingKnownFolder", &folder) != 0x80070057 || folder)
        return 168;
    release(m);
    return 0;
}

typedef struct FilterTest FilterTest;
typedef struct {
    U (__stdcall *query)(FilterTest *, const U *, void **);
    U (__stdcall *addref)(FilterTest *);
    U (__stdcall *release)(FilterTest *);
    U (__stdcall *handle)(FilterTest *, U, const U *, U *);
} FilterVT;
struct FilterTest { const FilterVT *vt; U refs, calls; };
IMPORT U __stdcall CoRegisterActivationFilter(FilterTest *);
static U __stdcall retain_filter(FilterTest *f) { return ++f->refs; }
static U __stdcall release_filter(FilterTest *f) { return --f->refs; }
static U __stdcall filter_request(FilterTest *f, U kind, const U *id, U *out) {
    ++f->calls;
    if (!kind && id[0] == 0x2933bf90 && f->calls == 3) {
        out[0] = out[1] = out[2] = out[3] = 0;
        return 0;
    }
    if (kind || id[0] != 0x1234)
        return 0x80070005;
    out[0] = 0x2933bf90;
    out[1] = 0x11d27b36;
    out[2] = 0xc0000eb2;
    out[3] = 0x603e984f;
    return 0;
}

static int run(void) {
    static const U doc[4] = {0x2933bf81, 0x11d27b36, 0xc0000eb2, 0x603e984f};
    static const U factory[4] = {1, 0, 0xc0, 0x46000000};
    U cls[4];
    void *obj = NULL;
    if (CLSIDFromProgID(L"Microsoft.XMLDOM", cls) || cls[0] != 0x2933bf90 ||
        cls[1] != doc[1] || cls[2] != doc[2] || cls[3] != doc[3])
        return 1;
    if (CoCreateInstance(cls, NULL, 1, doc, &obj) != 0x800401f0 || obj || CoInitializeEx(NULL, 2))
        return 2;
    void *info = (void *)1;
    if (GetErrorInfo(0, &info) != 1 || info)
        return 42;
    if (!taskbar_activation()) return 198;
    int folders = known_folders();
    if (folders)
        return folders;
    if (CoGetClassObject(cls, 1, NULL, factory, &obj) || !obj)
        return 3;
    release(obj);
    if (CoCreateInstance(cls, NULL, 1, factory, &obj) != 0x80004002 || obj ||
        CoCreateInstance(cls, cls, 1, doc, &obj) != 0x80040110 || obj ||
        CoCreateInstance(cls, NULL, 1, doc, &obj) || !obj)
        return 4;
    int result = exercise(obj);
    if (!result)
        result = schema_test(obj);
    if (!result)
        result = transform_test(obj);
    if (!result)
        result = variant_test(obj);
    if (!result)
        result = context_test(obj);
    if (release(obj) && !result)
        result = 5;
    if (result)
        return result;
    static const U dom30[4] = {0xf5078f32, 0x11d3c551, 0x0000b989, 0x21e21ff8};
    if (CLSIDFromProgID(L"Msxml2.DOMDocument.3.0", cls))
        return 191;
    for (U i = 0; i < 4; ++i)
        if (cls[i] != dom30[i])
            return 192;
    Dom *legacy_node = NULL;
    if (CoCreateInstance(dom30, NULL, 1, doc, &obj) || !obj ||
        !parse_is(obj, L"<Root><Name>sample</Name></Root>", 1) ||
        lookup(obj, 37, L"/Root/Name", &legacy_node) || !legacy_node ||
        !string_is(legacy_node, 26, L"sample"))
        return 193;
    release(legacy_node);
    // Legacy selection matches an unprefixed element under a default
    // namespace, but does not match an explicitly prefixed lookalike.
    Dom *legacy_doc = obj;
    W *selection = SysAllocString(L"SelectionLanguage");
    Value mode = {0};
    if (!selection || SLOT(legacy_doc, 81, W *, Value *)(obj, selection, &mode) ||
        mode.type != 8 || !equal(mode.s, L"XSLPattern") || VariantClear(&mode) ||
        !parse_is(obj, L"<Root xmlns='urn:test' xmlns:t='urn:test'>"
                       L"<t:Name>wrong</t:Name><Name>right</Name></Root>", 1) ||
        lookup(obj, 37, L"//Root/Name", &legacy_node) ||
        !string_is(legacy_node, 26, L"right"))
        return 194;
    release(legacy_node);
    mode = (Value){.type = 8, .s = SysAllocString(L"XPath")};
    if (!mode.s || SLOT(legacy_doc, 80, W *, Value)(obj, selection, mode) || VariantClear(&mode) ||
        lookup(obj, 37, L"//Root/Name", &legacy_node) != 1 || legacy_node)
        return 195;
    mode = (Value){.type = 8, .s = SysAllocString(L"XSLPattern")};
    if (!mode.s || !SLOT(legacy_doc, 80, W *, Value)(obj, selection, mode) || VariantClear(&mode))
        return 196;
    SysFreeString(selection);
    release(obj);
    // MSXML 6 can be activated by its versioned CLSID directly as a
    // node. QueryInterface must return a document with the same identity.
    static const U dom60[4] = {0x88d96a05, 0x11d4f192, 0x40005fa6, 0xe5513296};
    static const U node[4] = {0x2933bf80, 0x11d27b36, 0xc0000eb2, 0x603e984f};
    if (CLSIDFromProgID(L"MsXml2.DOMDocument.6.0", cls))
        return 31;
    for (U i = 0; i < 4; ++i)
        if (cls[i] != dom60[i])
            return 32;
    if (!CLSIDFromProgID(L"Msxml2.DOMDocument.6.01", cls) ||
        CoCreateInstance(dom60, NULL, 1, node, &obj) || !obj)
        return 33;
    Dom *root = obj;
    void *document = NULL;
    if (SLOT(root, 0, const U *, void **)(root, doc, &document) || document != obj || !release(root))
        return 34;
    static const U doc2[4] = {0x2933bf95, 0x11d27b36, 0xc0000eb2, 0x603e984f};
    Dom *d = document;
    void *extended = NULL;
    if (SLOT(d, 0, const U *, void **)(d, doc2, &extended) || extended != document || !release(extended))
        return 36;
    static const U doc3[4] = {0x2933bf96, 0x11d27b36, 0xc0000eb2, 0x603e984f};
    if (SLOT(d, 0, const U *, void **)(d, doc3, &extended) || extended != document || !release(extended) ||
        CoCreateInstance(dom60, NULL, 1, doc3, &extended) || !extended)
        return 81;
    if (!names_test(d))
        return 99;
    int threaded = threaded_test(d);
    if (threaded)
        return threaded;
    int imported = import_test(extended);
    if (release(extended) || imported)
        return imported ? imported : 82;
    W *key = SysAllocString(L"ProhibitDTD");
    Value flag = {.type = 11, .b = -1}, val = {0};
    if (!key || SLOT(d, 80, W *, Value)(d, key, flag) ||
        SLOT(d, 81, W *, Value *)(d, key, &val) || val.type != 11 || val.b != -1)
        return 37;
    flag.b = 0;
    if (SLOT(d, 80, W *, Value)(d, key, flag) != 0x80004001 ||
        SLOT(d, 81, W *, Value *)(d, key, &val) || val.type != 11 || val.b != -1)
        return 38;
    SysFreeString(key);
    key = SysAllocString(L"SelectionLanguage");
    Value lang = {.type = 8, .s = SysAllocString(L"XPath")};
    if (!key || !lang.s || SLOT(d, 80, W *, Value)(d, key, lang) ||
        SLOT(d, 81, W *, Value *)(d, key, &val) || val.type != 8 || !equal(val.s, L"XPath") ||
        VariantClear(&val) || VariantClear(&lang))
        return 39;
    SysFreeString(key);
    key = SysAllocString(L"SelectionNamespaces");
    const W *ns = L"xmlns:p='urn:app' xmlns:q = 'urn:other'";
    Value bindings = {.type = 8, .s = SysAllocString(ns)};
    if (!key || !bindings.s || SLOT(d, 80, W *, Value)(d, key, bindings) ||
        VariantClear(&bindings) ||
        !parse_is(d, L"<Package xmlns='urn:app' xmlns:a='urn:other'>"
                     L"<Item a:id='good'/><Item xmlns='urn:other'/></Package>", 1))
        return 42;
    bindings = (Value){.type = 8, .s = SysAllocString(L"xmlns:p='broken")};
    if (SLOT(d, 80, W *, Value)(d, key, bindings) != 0x80070057 ||
        VariantClear(&bindings) || SLOT(d, 81, W *, Value *)(d, key, &val) ||
        val.type != 8 || !equal(val.s, ns) || VariantClear(&val))
        return 43;
    Dom *match;
    if (lookup(d, 37, L"/p:Package/p:Item[@q:id='good']/@q:id", &match) ||
        !string_is(match, 26, L"good"))
        return 44;
    release(match);
    if (lookup(d, 37, L"//Item", &match) != 1 || lookup(d, 37, L"//q:Item", &match))
        return 45;
    release(match);
    if (lookup(d, 36, L"/p:Package/*[local-name()='Item']", &match))
        return 187;
    U local_count;
    if (SLOT(match, 8, U *)(match, &local_count) || local_count != 2)
        return 188;
    release(match);
    if (lookup(d, 37, L"/p:Package/*[local-name()!='Other' and @q:id]/@q:id", &match) ||
        !string_is(match, 26, L"good"))
        return 189;
    release(match);
    if (!parse_is(d, L"<Root xmlns='urn:app' xmlns:x='urn:other'>"
                     L"<Entry enabled='yes' x:id='first'/><Entry enabled='no'/>"
                     L"<Entry x:id='third'/><Entry enabled=''/></Root>", 1))
        return 181;
    U found;
    if (lookup(d, 36, L"/p:Root/p:Entry[@enabled='yes' or not(@enabled)]", &match) ||
        SLOT(match, 8, U *)(match, &found) || found != 2)
        return 182;
    release(match);
    if (lookup(d, 36, L"//p:Entry[@enabled='no' or not(@enabled) and @q:id='third']", &match) ||
        SLOT(match, 8, U *)(match, &found) || found != 2)
        return 183;
    release(match);
    if (lookup(d, 36, L"//p:Entry[(@enabled='yes' or @enabled='no') and not(@q:id)]", &match) ||
        SLOT(match, 8, U *)(match, &found) || found != 1)
        return 184;
    release(match);
    if (lookup(d, 36, L"//p:Entry[@enabled!='yes']", &match) ||
        SLOT(match, 8, U *)(match, &found) || found != 2)
        return 185;
    release(match);
    if (lookup(d, 36, L"//p:Entry[@enabled or ]", &match) != 0x80070057 || match ||
        lookup(d, 37, L"//p:Entry[not(@enabled]", &match) != 0x80070057 || match ||
        lookup(d, 37, L"//p:Entry[@enabled or @bad:id]", &match) != 0x80070057 || match ||
        lookup(d, 37, L"//p:Entry[(((((((((((((((((@enabled)))))))))))))))))]", &match) != 0x80070057 || match)
        return 186;
    int compared = compare_test(d, key);
    if (compared)
        return compared;
    bindings = (Value){.type = 8, .s = SysAllocString(L"")};
    if (SLOT(d, 80, W *, Value)(d, key, bindings) || VariantClear(&bindings) ||
        lookup(d, 37, L"//p:Item", &match) != 0x80070057)
        return 46;
    SysFreeString(key);
    if (!manifest_size_test(d))
        return 47;
    result = exercise(document);
    if (release(document) && !result)
        result = 35;
    if (CoDisableCallCancellation(NULL) != 0x80010140 || CoEnableCallCancellation((void *)1) != 0x80070057 ||
        CoEnableCallCancellation(NULL) || CoEnableCallCancellation(NULL) ||
        CoDisableCallCancellation(NULL) || CoCancelCall(0, 0) != 0x80004002)
        return 40;
    CoUninitialize();
    if (CoInitializeEx(NULL, 2) || CoDisableCallCancellation(NULL) != 0x80010140 ||
        CoCancelCall(0, 0) != 0x80010140)
        return 41;
    CoUninitialize();
    if (OleInitialize((void *)1) != 0x80070057 || OleInitialize(NULL) || OleInitialize(NULL) != 1)
        return 210;
    OleUninitialize();
    if (CoInitializeEx(NULL, 0) != 0x80010106)
        return 211;
    OleUninitialize();
    if (CoInitializeEx(NULL, 0) || OleInitialize(NULL) != 0x80010106)
        return 212;
    OleUninitialize();
    if (CoInitializeEx(NULL, 2) != 0x80010106)
        return 213;
    static const FilterVT vt = {NULL, retain_filter, release_filter, filter_request};
    static FilterTest first = {&vt, 1, 0}, second = {&vt, 1, 0};
    static const U alias[4] = {0x1234, 0, 0, 0};
    if (CoRegisterActivationFilter(NULL) != 0x80070057 ||
        CoRegisterActivationFilter(&first) || CoRegisterActivationFilter(&first) ||
        CoRegisterActivationFilter(&second) != 0x800401f1 || first.refs != 2 || second.refs != 1)
        return 214;
    if (CoGetClassObject(cls, 1, NULL, factory, &obj) != 0x80070005 || obj ||
        CoCreateInstance(alias, NULL, 1, doc, &obj) || !obj || first.calls != 2 || second.calls)
        return 215;
    release(obj);
    static const U original[4] = {0x2933bf90, 0x11d27b36, 0xc0000eb2, 0x603e984f};
    if (CoCreateInstance(original, NULL, 1, doc, &obj) || !obj || first.calls != 3)
        return 216;
    release(obj);
    CoUninitialize();
    return result;
}

IMPORT U __stdcall CoGetMalloc(U, Dom **);
IMPORT void *__stdcall CoTaskMemAlloc(size_t);
IMPORT void *__stdcall CoTaskMemRealloc(void *, size_t);

static int task_allocator(void) {
    Dom *m = NULL, *same = NULL;
    U iid[4] = {2, 0, 0xc0, 0x46000000};
    if (CoGetMalloc(1, NULL) != 0x80070057 || CoGetMalloc(2, &m) != 0x80070057 || m ||
        CoGetMalloc(1, &m) || !m || SLOT(m, 0, U *, Dom **)(m, iid, &same) || same != m)
        return 0;
    release(same);
    iid[0] = 9;
    if (SLOT(m, 0, U *, Dom **)(m, iid, &same) != 0x80004002 || same)
        return 0;
    void *(__stdcall *allocate)(Dom *, size_t) = m->vt[3];
    void *(__stdcall *resize)(Dom *, void *, size_t) = m->vt[4];
    void (__stdcall *dispose)(Dom *, void *) = m->vt[5];
    size_t (__stdcall *size)(Dom *, void *) = m->vt[6];
    int (__stdcall *owns)(Dom *, void *) = m->vt[7];
    U *p = allocate(m, 4);
    if (!p || size(m, p) < 4 || owns(m, p) != 1 || owns(m, NULL) != -1 || size(m, NULL) != SIZE_MAX)
        return 0;
    *p = 123;
    p = CoTaskMemRealloc(p, 100);
    if (!p || *p != 123 || size(m, p) < 100)
        return 0;
    dispose(m, p);
    p = CoTaskMemAlloc(8);
    if (!p || owns(m, p) != 1)
        return 0;
    *p = 456;
    p = resize(m, p, 200);
    if (!p || *p != 456)
        return 0;
    CoTaskMemFree(p);
    p = resize(m, NULL, 0);
    if (!p || resize(m, p, 0))
        return 0;
    release(m);
    return 1;
}

IMPORT uintptr_t __stdcall LoadLibraryA(const char *);
IMPORT void *__stdcall GetProcAddress(uintptr_t, const char *);

static int xmllite(void) {
    uintptr_t dll = LoadLibraryA("xmllite.dll");
    U (__stdcall *writer)(const void *, Dom **, void *) = GetProcAddress(dll, "CreateXmlWriter");
    U (__stdcall *output)(Dom *, void *, const W *, Dom **) = GetProcAddress(dll, "CreateXmlWriterOutputWithEncodingName");
    static const U iid[] = {0x7279fc88, 0x4095709d, 0xfe693db6, 0x30900d4b};
    Dom *s, *w, *target;
    if (!writer || !output || CreateStreamOnHGlobal(NULL, 1, &s) || writer(iid, &w, NULL) ||
        output(s, NULL, L"UTF-8", &target) || SLOT(w, 3, Dom *)(w, target))
        return 0;
    release(target);
    // A program finds its stack in order also behind the methods that do nothing.
    if (SLOT(w, 8, W *)(w, L"a") != 0x80004001 || SLOT(w, 12, W *, W *, W *, W *)(w, L"a", NULL, NULL, NULL) != 0x80004001 ||
        SLOT(w, 29, U, U)(w, 0xdc00, 0xd800) != 0x80004001 || SLOT(w, 20, Dom *, int)(w, NULL, 0) != 0x80004001)
        return 0;
    if (SLOT(w, 5, U, uintptr_t)(w, 3, 1) || SLOT(w, 26, U)(w, 0) ||
        SLOT(w, 27, W *, W *, W *)(w, NULL, L"item", NULL) ||
        SLOT(w, 7, W *, W *, W *, W *)(w, L"p", L"id", L"urn:test", L"v") != 0x80004001 ||
        SLOT(w, 7, W *, W *, W *, W *)(w, NULL, L"id", NULL, L"\"") ||
        SLOT(w, 28, W *)(w, L"<&") || SLOT(w, 14)(w) || SLOT(w, 31)(w) || release(w))
        return 0;
    char data[128];
    U n = 0;
    static const char expected[] = "<item id=\"&quot;\">&lt;&amp;</item>";
    if (SLOT(s, 5, int64_t, U, void *)(s, 0, 0, NULL) ||
        SLOT(s, 3, void *, U, U *)(s, data, sizeof data, &n) != 1 || n != sizeof expected - 1)
        return 0;
    for (U j = 0; j < n; ++j)
        if (data[j] != expected[j]) return 0;
    U (__stdcall *reader)(const void *, Dom **, void *) = GetProcAddress(dll, "CreateXmlReader");
    static const U rid[] = {0x7279fc81, 0x4095709d, 0xfe693db6, 0x30900d4b};
    Dom *r;
    U type;
    const W *value;
    if (!reader || reader(rid, &r, NULL) || SLOT(s, 5, int64_t, U, void *)(s, 0, 0, NULL) ||
        SLOT(r, 3, Dom *)(r, s) || SLOT(r, 6, U *)(r, &type) || type != 1 ||
        SLOT(r, 14, const W **, U *)(r, &value, &n) || n != 4 || value[0] != 'i' || value[4] ||
        SLOT(r, 10, W *, W *)(r, L"id", NULL) ||
        SLOT(r, 16, const W **, U *)(r, &value, &n) || n != 1 || value[0] != '"' ||
        SLOT(r, 6, U *)(r, &type) || type != 3 ||
        SLOT(r, 16, const W **, U *)(r, &value, &n) || n != 2 || value[0] != '<' || value[1] != '&' ||
        SLOT(r, 6, U *)(r, &type) || type != 15 || SLOT(r, 6, U *)(r, &type) != 1 || type ||
        !SLOT(r, 25)(r) || release(r))
        return 0;
    if (release(s)) return 0;
    // Values of one element stay readable while the reader visits its other attributes.
    static const char pair[] = "<Default Extension=\"rels\" ContentType=\"text\"/>";
    const W *first;
    if (CreateStreamOnHGlobal(NULL, 1, &s) ||
        SLOT(s, 4, const void *, U, U *)(s, pair, sizeof pair - 1, &n) || n != sizeof pair - 1 ||
        SLOT(s, 5, int64_t, U, void *)(s, 0, 0, NULL) || reader(rid, &r, NULL) ||
        SLOT(r, 3, Dom *)(r, s) || SLOT(r, 6, U *)(r, &type) || SLOT(r, 8)(r) ||
        SLOT(r, 16, const W **, U *)(r, &first, &n) || n != 4 || SLOT(r, 9)(r) ||
        SLOT(r, 14, const W **, U *)(r, &value, &n) || n != 11 || value[0] != 'C' ||
        SLOT(r, 16, const W **, U *)(r, &value, &n) || n != 4 || value[0] != 't' ||
        SLOT(r, 11)(r) || first[0] != 'r' || first[1] != 'e' || first[2] != 'l' || first[3] != 's' ||
        first[4] || release(r) || release(s))
        return 0;
    // Office recognizes a namespace by the address of its text.
    static const char spaces[] = "<a:x xmlns:a=\"urn:a\" xmlns=\"urn:b\"><y/><a:z/></a:x>";
    const W *a, *b, *c;
    if (CreateStreamOnHGlobal(NULL, 1, &s) ||
        SLOT(s, 4, const void *, U, U *)(s, spaces, sizeof spaces - 1, &n) || n != sizeof spaces - 1 ||
        SLOT(s, 5, int64_t, U, void *)(s, 0, 0, NULL) || reader(rid, &r, NULL) ||
        SLOT(r, 3, Dom *)(r, s) || SLOT(r, 6, U *)(r, &type) || SLOT(r, 8)(r) ||
        SLOT(r, 16, const W **, U *)(r, &a, &n) || n != 5 || SLOT(r, 9)(r) ||
        SLOT(r, 16, const W **, U *)(r, &b, &n) || n != 5 || SLOT(r, 11)(r) ||
        SLOT(r, 13, const W **, U *)(r, &c, &n) || c != a || a[4] != 'a' ||
        SLOT(r, 6, U *)(r, &type) || SLOT(r, 13, const W **, U *)(r, &c, &n) || c != b || b[4] != 'b' ||
        SLOT(r, 6, U *)(r, &type) || SLOT(r, 13, const W **, U *)(r, &c, &n) || c != a || n != 5 ||
        release(r) || release(s))
        return 0;
    static const char bad[] = "<item></other>";
    if (CreateStreamOnHGlobal(NULL, 1, &s) ||
        SLOT(s, 4, const void *, U, U *)(s, bad, sizeof bad - 1, &n) || n != sizeof bad - 1 ||
        SLOT(s, 5, int64_t, U, void *)(s, 0, 0, NULL) || reader(rid, &r, NULL) ||
        SLOT(r, 3, Dom *)(r, s))
        return 0;
    U error = SLOT(r, 6, U *)(r, &type);
    if (!(error & 0x80000000) || type || SLOT(r, 6, U *)(r, &type) != error || release(r))
        return 0;
    return !release(s);
}

void mainCRTStartup(void) {
#ifdef _WIN64
    double wide = 0;
    if (VarR8FromR4(-17.125f, &wide) || wide != -17.125 ||
        VarR8FromR4(0.0f, &wide) || wide != 0.0) ExitProcess(62);
#endif
    if (!xmllite()) ExitProcess(61);
    ExitProcess(task_allocator() ? run() : 60);
}
