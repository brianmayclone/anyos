// SPDX-License-Identifier: MIT
// Hyperlinks as Office uses them: HLINK.DLL is imported by ordinal. Nothing
// is opened outside of this program. Build with build-pe-hlink.sh.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct { U a; W b, c; uint8_t d[8]; } Guid;
#define API __declspec(dllimport)
API _Noreturn void ExitProcess(U);
API U GetTempPathW(U, W *);
API U GetFileAttributesW(const W *);
API int DeleteFileW(const W *);
API void CoTaskMemFree(void *);
API U CoInitializeEx(void *, U);
API U CoCreateInstance(const Guid *, void *, U, const Guid *, void **);
API U OleSaveToStream(void *, void *);
API U OleLoadFromStream(void *, const Guid *, void **);
API U CreateStreamOnHGlobal(void *, int, void **);
API U HlinkCreateFromString(const W *, const W *, const W *, void *, U, void *, const Guid *, void **);
API U HlinkCreateFromMoniker(void *, const W *, const W *, void *, U, void *, const Guid *, void **);
API U HlinkCreateBrowseContext(void *, const Guid *, void **);
API U HlinkClone(void *, const Guid *, void *, U, void **);
API U HlinkNavigate(void *, void *, U, void *, void *, void *);
API U HlinkNavigateToStringReference(const W *, const W *, void *, U, void *, U, void *, void *, void *);
API U HlinkOnNavigate(void *, void *, U, void *, const W *, const W *, U *);
API U HlinkParseDisplayName(void *, const W *, int, U *, void **);
API U HlinkCreateShortcutFromString(U, const W *, const W *, const W *, const W *, W **, U);
API U HlinkResolveShortcutToString(const W *, W **, W **);
API U HlinkIsShortcut(const W *);
API U HlinkGetValueFromParams(const W *, const W *, W **);
API U HlinkTranslateURL(const W *, U, W **);
API U HlinkCreateExtensionServices(const W *, uintptr_t, const W *, const W *, void *, const Guid *, void **);
#define ID(n) {0x79eac900 | (n), 0xbaf9, 0x11ce, {0x8c, 0x82, 0x00, 0xaa, 0x00, 0x4b, 0xa9, 0x0b}}
static const Guid link_id = ID(0xc3), target_id = ID(0xc4), context_id = ID(0xc7), authenticate_id = ID(0xd0), negotiate_id = ID(0xd2),
    unknown_id = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, stream_id = {0x109, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
#define CHECK(code, what) do { if (!(what)) ExitProcess(code); } while (0)
#define CALL(object, index, ...) ((U (*)(void *, ##__VA_ARGS__))(*(void *const *const *)(object))[index])
static int equal(const W *a, const W *b) {
    if (!a) return 0;
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int same(const Guid *a, const Guid *b) {
    const U *x = (const void *)a, *y = (const void *)b;
    return x[0] == y[0] && x[1] == y[1] && x[2] == y[2] && x[3] == y[3];
}
static int said(W *text, const W *expected) { // and frees it
    int ok = equal(text, expected);
    CoTaskMemFree(text);
    return ok;
}

// The document that contains the links: IHlinkSite and IHlinkTarget.
typedef struct { const void *const *site, *const *target; U refs, jumps, done, result; W place[16]; void *base; } Document;
static Document doc;
static U d_query(void *o, const Guid *iid, void **out) {
    *out = same(iid, &unknown_id) ? o : same(iid, &target_id) ? (void *)&doc.target : 0;
    return *out ? ++doc.refs, 0 : 0x80004002u;
}
static U d_add(void *o) { (void)o; return ++doc.refs; }
static U d_release(void *o) { (void)o; return --doc.refs; }
static U d_service(void *o, U data, const Guid *service, const Guid *iid, void **out) {
    return data == 77 && same(service, &target_id) ? d_query(o, iid, out) : 0x80004002u;
}
static U d_moniker(void *o, U data, U assign, U which, void **out) {
    (void)o, (void)data, (void)assign;
    *out = which == 1 ? doc.base : 0;
    if (*out) CALL(*out, 1)(*out);
    return *out ? 0 : 0x80004005u;
}
static U d_ready(void *o, U data, U reserved) { (void)o, (void)data, (void)reserved; return 0; }
static U d_done(void *o, U data, U reserved, U hr, const W *text) {
    (void)o, (void)reserved, (void)text;
    if (data == 77) ++doc.done, doc.result = hr;
    return 0;
}
static U d_context(void *o, void *context) { (void)o, (void)context; return 0; }
static U d_no(void *o) { (void)o; ExitProcess(9); return 0; }
static U d_jump(void *o, U flags, const W *place) {
    (void)o, (void)flags;
    U i = 0;
    for (; place && place[i] && i < 15; ++i) doc.place[i] = place[i];
    doc.place[i] = 0;
    return ++doc.jumps, 0;
}
static const void *const site_methods[] = {d_query, d_add, d_release, d_service, d_moniker, d_ready, d_done},
    *const target_methods[] = {d_query, d_add, d_release, d_context, d_no, d_jump, d_no, d_no};

static void links(void) {
    void *link, *copy, *persist, *stream, *again;
    W *a, *b;
    U n;
    CHECK(10, !HlinkCreateFromString(L"http://example.com/a b", L"part", L"Name", NULL, 0, NULL, &link_id, &link));
    CHECK(11, !CALL(link, 8, U, W **, W **)(link, 0, &a, &b) && said(a, L"http://example.com/a b") && said(b, L"part"));
    CHECK(12, !CALL(link, 10, U, W **)(link, 0, &a) && said(a, L"Name") && !CALL(link, 13, U *)(link, &n) && !n);
    CHECK(13, !CALL(link, 11, const W *)(link, L"_blank") && !CALL(link, 12, W **)(link, &a) && said(a, L"_blank"));
    CHECK(14, CALL(link, 7, U, const W *, const W *)(link, 4, L"x", L"y") == 0x80070057u);
    CHECK(15, HlinkCreateFromString(NULL, NULL, NULL, NULL, 0, link, &unknown_id, &copy) == 0x80040110u && !copy);
    CHECK(16, !HlinkClone(link, &link_id, NULL, 0, &copy) && copy != link);
    CHECK(17, !CALL(copy, 12, W **)(copy, &a) && said(a, L"_blank") && !CALL(copy, 2)(copy));
    // The format of documents, back and forth. A damaged one changes nothing.
    CHECK(20, !CALL(link, 0, const Guid *, void **)(link, &stream_id, &persist) && !CreateStreamOnHGlobal(NULL, 1, &stream));
    uint64_t size = 0, at;
    CHECK(21, !CALL(persist, 4)(persist) && !CALL(persist, 6, void *, int)(persist, stream, 1) && CALL(persist, 4)(persist) == 1);
    CHECK(22, !CALL(persist, 7, uint64_t *)(persist, &size) && !CALL(stream, 5, uint64_t, U, uint64_t *)(stream, 0, 1, &at) && at == size);
    U head[2];
    CHECK(23, !CALL(stream, 5, uint64_t, U, uint64_t *)(stream, 0, 0, NULL) && !CALL(stream, 3, void *, U, U *)(stream, head, 8, &n) && head[0] == 2 && head[1] == 0x19f);
    CHECK(24, !HlinkCreateFromString(L"x", NULL, NULL, NULL, 0, NULL, &stream_id, &again) && CALL(again, 5, void *)(again, stream) >> 31);
    CHECK(25, !CALL(again, 0, const Guid *, void **)(again, &link_id, &copy) && !CALL(copy, 8, U, W **, W **)(copy, 0, &a, &b) && said(a, L"x") && !b);
    CHECK(26, !CALL(stream, 5, uint64_t, U, uint64_t *)(stream, 0, 0, NULL) && !CALL(again, 5, void *)(again, stream));
    CHECK(27, !CALL(copy, 8, U, W **, W **)(copy, 0, &a, &b) && said(a, L"http://example.com/a b") && said(b, L"part"));
    CHECK(28, CALL(copy, 2)(copy) == 1 && !CALL(again, 2)(again) && !CALL(stream, 2)(stream));
    // As programs store any object: with its class in front.
    CHECK(18, !CreateStreamOnHGlobal(NULL, 1, &stream) && !OleSaveToStream(persist, stream));
    CHECK(19, !CALL(stream, 5, uint64_t, U, uint64_t *)(stream, 0, 0, NULL) && !OleLoadFromStream(stream, &link_id, &copy));
    CHECK(8, !CALL(copy, 10, U, W **)(copy, 0, &a) && said(a, L"Name") && !CALL(copy, 2)(copy) && !CALL(stream, 2)(stream));
    CHECK(29, CALL(persist, 2)(persist) == 1 && !CALL(link, 2)(link));
    static const Guid places = ID(0xd1);
    CHECK(7, !CoCreateInstance(&places, NULL, 1, &context_id, &copy) && !CALL(copy, 2)(copy));
}
static void navigation(void) {
    void *link;
    W *a;
    U eaten;
    doc.site = site_methods, doc.target = target_methods, doc.refs = 1;
    CHECK(30, !HlinkCreateFromString(NULL, L"Page7", NULL, &doc.site, 77, NULL, &link_id, &link) && doc.refs == 2);
    CHECK(31, !HlinkNavigate(link, NULL, 0, NULL, NULL, NULL) && doc.jumps == 1 && equal(doc.place, L"Page7") && doc.done == 1 && !doc.result);
    CHECK(32, !CALL(link, 2)(link) && doc.refs == 1);
    // A relative address belongs to the place of the document.
    CHECK(33, !HlinkParseDisplayName(NULL, L"http://example.com/dir/doc.htm", 0, &eaten, &doc.base) && eaten == 30);
    CHECK(34, !HlinkCreateFromString(L"next.htm", NULL, NULL, &doc.site, 77, NULL, &link_id, &link));
    CHECK(35, !CALL(link, 13, U *)(link, &eaten) && eaten == 1 && !CALL(link, 8, U, W **, W **)(link, 0, &a, NULL) && said(a, L"next.htm"));
    CHECK(36, !CALL(link, 8, U, W **, W **)(link, 1, &a, NULL) && said(a, L"http://example.com/dir/next.htm") && !CALL(link, 2)(link));
    // Programs and unknown schemes do not start from a link.
    CHECK(37, HlinkNavigateToStringReference(L"C:\\Windows\\System32\\cmd.exe", NULL, &doc.site, 77, NULL, 0, NULL, NULL, NULL) == 0x80070005u);
    CHECK(38, HlinkNavigateToStringReference(L"C:\\x\\run.BAT. ", NULL, NULL, 0, NULL, 0, NULL, NULL, NULL) == 0x80070005u);
    CHECK(39, HlinkNavigateToStringReference(L"other:thing", NULL, NULL, 0, NULL, 0, NULL, NULL, NULL) == 0x800c000du);
    CHECK(40, doc.done == 2 && doc.result == 0x80070005u && doc.refs == 1);
}
typedef struct { U id; W *name; } Item;
static void history(void) {
    void *b, *list, *link, *open;
    Item items[4];
    U id[3], n, cookie, info[15] = {60, 1};
    CHECK(50, !HlinkCreateBrowseContext(NULL, &context_id, &b) && CALL(b, 12, U, U)(b, 1, (U)-3) == 1);
    CHECK(51, !CALL(b, 8, void *, const W *, const W *)(b, doc.base, NULL, L"One"));
    CHECK(52, CALL(b, 8, void *, const W *, const W *)(b, doc.base, NULL, L"One") == 0x800401f1u);
    CHECK(53, !HlinkOnNavigate(NULL, b, 0, doc.base, L"p", L"Two", id) && !HlinkOnNavigate(NULL, b, 0, doc.base, L"q", L"Three", id + 1));
    CHECK(54, id[0] != id[1] && !CALL(b, 12, U, U)(b, 2, id[1]) && CALL(b, 12, U, U)(b, 2, id[0]) == 1 && CALL(b, 12, U, U)(b, 1, (U)-2) == 1);
    CHECK(55, !HlinkOnNavigate(NULL, b, 4, doc.base, L"p", L"Two", NULL) && !CALL(b, 12, U, U)(b, 2, id[0])); // back
    CHECK(56, !CALL(b, 11, U, U, void **)(b, 0, 0, &list) && CALL(list, 3, U, Item *, U *)(list, 4, items, &n) == 1 && n == 3);
    CHECK(57, said(items[0].name, L"One") && said(items[1].name, L"Two") && said(items[2].name, L"Three") && items[1].id == id[0] && !CALL(list, 2)(list));
    CHECK(58, !HlinkOnNavigate(NULL, b, 0, doc.base, NULL, L"Four", id + 2) && CALL(b, 12, U, U)(b, 1, id[1]) == 1); // cuts "Three" off
    CHECK(59, !CALL(b, 13, U, void **)(b, (U)-1, &link) && !CALL(link, 10, U, W **)(link, 0, &items[0].name) && said(items[0].name, L"Two") && !CALL(link, 2)(link));
    CHECK(60, !CALL(b, 3, U, void *, void *, U *)(b, 0, &doc.site, doc.base, &cookie) && doc.refs == 2);
    CHECK(61, !CALL(b, 4, void *, int, void **)(b, doc.base, 0, &open) && open == &doc.site && doc.refs == 3);
    // The open document is asked first, so no browser starts.
    doc.jumps = 0;
    CHECK(62, !HlinkNavigateToStringReference(L"http://example.com/dir/doc.htm", L"Here", NULL, 0, NULL, 0, NULL, NULL, b) && doc.jumps == 1 && equal(doc.place, L"Here"));
    CHECK(63, !CALL(b, 5, U)(b, cookie) && CALL(b, 5, U)(b, cookie) == 0x80070057u && doc.refs == 2 && --doc.refs);
    CHECK(64, !CALL(b, 6, const void *)(b, info) && !(info[1] = 0) && !CALL(b, 7, void *)(b, info) && info[1] == 1);
    CHECK(65, !CALL(b, 16, U)(b, 0) && CALL(b, 12, U, U)(b, 1, id[0]) == 1 && !CALL(b, 2)(b) && !CALL(doc.base, 2)(doc.base));
}
static void texts(void) {
    W folder[260], *file, *second, *a, *b;
    void *extras, *account;
    uintptr_t window = 0;
    CHECK(70, GetTempPathW(260, folder) && !HlinkCreateShortcutFromString(0, L"http://example.com/x", L"top", folder, L"a/b:c", &file, 0));
    CHECK(71, GetFileAttributesW(file) != (U)-1 && !HlinkIsShortcut(file) && HlinkIsShortcut(L"a.txt") == 1);
    CHECK(72, !HlinkResolveShortcutToString(file, &a, &b) && said(a, L"http://example.com/x") && said(b, L"top"));
    CHECK(73, HlinkCreateShortcutFromString(0, L"http://x", NULL, folder, L"a/b:c", &a, 0) == 0x80070050u && !a);
    CHECK(74, !HlinkCreateShortcutFromString(5, L"http://x", NULL, folder, L"a/b:c", &second, 0) && !equal(second, file) && GetFileAttributesW(second) == (U)-1);
    CHECK(75, DeleteFileW(file) && HlinkResolveShortcutToString(file, &a, &b) == 0x80070002u && !a && !b);
    CoTaskMemFree(file), CoTaskMemFree(second);
    CHECK(76, !HlinkGetValueFromParams(L"<One=1><two=\"a>b\"><Three=>", L"TWO", &a) && said(a, L"a>b"));
    CHECK(77, HlinkGetValueFromParams(L"<One=1>", L"On", &a) >> 31 && !a && !HlinkGetValueFromParams(L"<One=1><Three=>", L"three", &a) && said(a, L""));
    CHECK(78, !HlinkTranslateURL(L"www.example.com", 0, &a) && said(a, L"http://www.example.com") && HlinkTranslateURL(L"http://x", 0, &a) == 1 && !a);
    CHECK(80, !HlinkCreateExtensionServices(L"X-A: 1\r\n", 5, L"anna", L"secret", NULL, &negotiate_id, &extras));
    CHECK(81, !CALL(extras, 3, const W *, const W *, U, W **)(extras, L"http://x", L"", 0, &a) && said(a, L"X-A: 1\r\n"));
    CHECK(82, !CALL(extras, 0, const Guid *, void **)(extras, &authenticate_id, &account));
    CHECK(83, !CALL(account, 3, uintptr_t *, W **, W **)(account, &window, &a, &b) && window == 5 && said(a, L"anna") && said(b, L"secret"));
    CHECK(84, CALL(account, 2)(account) == 1 && !CALL(extras, 2)(extras));
}
void mainCRTStartup(void) {
    CHECK(1, CoInitializeEx(NULL, 2) <= 1);
    links();
    navigation();
    history();
    texts();
    ExitProcess(0);
}
