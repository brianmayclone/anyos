// SPDX-License-Identifier: MIT
// Windows.Web.Http, Windows.Storage.Streams and CryptographicBuffer against
// winhttp_server.py on the host. The exit code is the number of the first
// check that failed. With "tls" the program only talks to a TLS server whose
// certificate nobody vouches for: the request must be refused.
#include <stddef.h>
#include <stdint.h>
#include "../../libs/libwxecore/win32/winrt/object.h"
#include "../../libs/libwxecore/win32/winrt/web_ids.h"
#define IMPORT __declspec(dllimport)
IMPORT void ExitProcess(u32);
IMPORT void Sleep(u32);
IMPORT u32 GetTickCount(void);
IMPORT u16 *GetCommandLineW(void);
IMPORT u32 RoInitialize(u32);
IMPORT u32 RoGetActivationFactory(void *, const RtId *, void **);
IMPORT u32 RoActivateInstance(void *, void **);
IMPORT u32 WindowsCreateString(const u16 *, u32, void **);
IMPORT u32 WindowsDeleteString(void *);
IMPORT const u16 *WindowsGetStringRawBuffer(void *, u32 *);
void *memcpy(void *d, const void *s, size_t n) { for (size_t i = 0; i < n; ++i) ((volatile char *)d)[i] = ((const char *)s)[i]; return d; }
void *memset(void *d, int c, size_t n) { for (size_t i = 0; i < n; ++i) ((volatile char *)d)[i] = (char)c; return d; }
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
#define CALL(object, slot, ...) ((u32 (*)(void *, ...))(*(void ***)(object))[slot])(object, ##__VA_ARGS__)
static const RtId uri_id = {0x44a9796f, 0x723e, 0x4fdf, {0xa2, 0x18, 0x03, 0x3e, 0x75, 0xb0, 0xc0, 0x84}};
static const RtId active_id = {0x35, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};

static void *text(const u16 *s) {
    u32 n = 0;
    void *h = NULL;
    while (s[n]) ++n;
    WindowsCreateString(s, n, &h);
    return h;
}
static int same(void *string, const u16 *want) {
    u32 n, i = 0;
    const u16 *s = WindowsGetStringRawBuffer(string, &n);
    while (want[i] && i < n && s[i] == want[i]) ++i;
    return i == n && !want[i];
}
static int starts(void *string, const u16 *want) {
    u32 n, i = 0;
    const u16 *s = WindowsGetStringRawBuffer(string, &n);
    while (want[i] && i < n && s[i] == want[i]) ++i;
    return !want[i];
}
static void *factory(const u16 *name, const RtId *id) {
    void *out = NULL;
    RoGetActivationFactory(text(name), id, &out);
    return out;
}
static void *uri(const u16 *address) {
    void *out = NULL;
    CALL(factory(L"Windows.Foundation.Uri", &uri_id), 6, text(address), &out);
    return out;
}
static void *ask(void *object, const RtId *id) {
    void *out = NULL;
    return CALL(object, 0, id, &out) ? NULL : out;
}
static u32 wait(void *op, void *result, u32 slot) {
    void *info = ask(op, &id_IAsyncInfo);
    u32 state = 0;
    for (u32 i = 0; i < 20000 && !CALL(info, 7, &state) && !state; ++i) Sleep(1);
    CALL(info, 2);
    return CALL(op, slot, result);
}
static void *method(u32 slot) {
    void *out = NULL;
    CALL(factory(L"Windows.Web.Http.HttpMethod", &id_IHttpMethodStatics), slot, &out);
    return out;
}
enum { DELETE = 6, GET, HEAD, OPTIONS, PATCH, POST, PUT };
static void *request(u32 verb, const u16 *address) {
    void *out = NULL;
    CALL(factory(L"Windows.Web.Http.HttpRequestMessage", &id_IHttpRequestMessageFactory), 6, method(verb), uri(address), &out);
    return out;
}
static void *content(const u16 *body, const u16 *type) {
    void *out = NULL;
    CALL(factory(L"Windows.Web.Http.HttpStringContent", &id_IHttpStringContentFactory), 8, text(body), 0, text(type), &out);
    return out;
}
static void *body_text(void *response) {
    void *body = NULL, *op = NULL, *out = NULL;
    CALL(response, 6, &body);
    CALL(body, 10, &op);
    return wait(op, &out, 10) ? NULL : out;
}
static u32 status(void *response) {
    u32 v = 0;
    CALL(response, 16, &v);
    return v;
}
// A completion handler as programs write it
typedef struct { void **methods; u32 refs, calls, state; } Handler;
static u32 handler_query(Handler *h, const RtId *id, void **out) { (void)id; *out = h; ++h->refs; return 0; }
static u32 handler_add(Handler *h) { return ++h->refs; }
static u32 handler_release(Handler *h) { return --h->refs; }
static u32 handler_invoke(Handler *h, void *op, u32 state) { (void)op; h->state = state; ++h->calls; return 0; }
static void *handler_methods[] = {(void *)handler_query, (void *)handler_add, (void *)handler_release, (void *)handler_invoke};

#define HOST L"http://10.0.2.2:8791"
static void buffers(void) {
    void *crypto = factory(L"Windows.Security.Cryptography.CryptographicBuffer", &id_ICryptographicBufferStatics);
    void *b = NULL, *s = NULL, *reader = NULL, *part = NULL;
    u8 equal = 0, *bytes;
    u32 n = 0;
    CHECK(10, crypto && !CALL(crypto, 9, 5u, "Hallo", &b));
    CHECK(11, !CALL(crypto, 14, b, &s) && same(s, L"SGFsbG8="));
    CHECK(12, !CALL(crypto, 13, s, &part) && !CALL(crypto, 6, b, part, &equal) && equal);
    CHECK(13, !CALL(crypto, 12, b, &s) && same(s, L"48616c6c6f"));
    CHECK(14, !CALL(crypto, 10, b, &n, &bytes) && n == 5 && bytes[4] == 'o');
    CHECK(15, !CALL(crypto, 15, text(L"\u00e4\u20ac"), 0, &part) && !CALL(part, 7, &n) && n == 5);
    CHECK(16, !CALL(crypto, 16, 0, part, &s) && same(s, L"\u00e4\u20ac"));
    CHECK(17, CALL(crypto, 13, text(L"a"), &part) == RT_INVALID);
    void *statics = factory(L"Windows.Storage.Streams.DataReader", &id_IDataReaderStatics);
    u16 half = 0;
    CHECK(18, statics && !CALL(statics, 6, b, &reader) && !CALL(reader, 6, &n) && n == 5);
    CHECK(19, !CALL(reader, 21, &half) && half == ('H' << 8 | 'a')); // big endian first
    CHECK(20, !CALL(reader, 26, 3u, &s) && same(s, L"llo") && CALL(reader, 26, 1u, &s) == RT_BOUNDS);
}
static void headers(void) {
    void *r = request(GET, HOST L"/echo"), *h = NULL, *map, *pairs, *walk = NULL, *pair = NULL, *s = NULL;
    u8 flag = 0;
    u32 n;
    CHECK(30, r && !CALL(r, 8, &h));
    CHECK(31, !CALL(h, 33, text(L"X-Probe"), text(L"one")) && !CALL(h, 33, text(L"x-probe"), text(L"two")));
    CHECK(32, !CALL(h, 34, text(L"Content-Type"), text(L"a/b"), &flag) && !flag);
    CHECK(33, !CALL(h, 34, text(L"X"), text(L"a\r\nY: b"), &flag) && !flag);
    map = ask(h, &id_StringMap);
    CHECK(34, map && !CALL(map, 6, text(L"X-PROBE"), &s) && same(s, L"one, two"));
    CHECK(35, !CALL(map, 10, text(L"Accept"), text(L"*/*"), &flag) && !flag && !CALL(map, 7, &n) && n == 2);
    pairs = ask(h, &id_StringPairs);
    CHECK(36, pairs && !CALL(pairs, 6, &walk) && !CALL(walk, 7, &flag) && flag && !CALL(walk, 6, &pair));
    CHECK(37, !CALL(pair, 6, &s) && same(s, L"X-Probe") && !CALL(walk, 8, &flag) && flag && !CALL(walk, 8, &flag) && !flag);
    CHECK(38, !CALL(map, 11, text(L"accept")) && CALL(map, 6, text(L"accept"), &s) == RT_BOUNDS);
    void *media = factory(L"Windows.Web.Http.Headers.HttpMediaTypeHeaderValue", &id_IHttpMediaTypeHeaderValueStatics), *value = NULL;
    CHECK(39, media && !CALL(media, 7, text(L"text/html; charset=\"utf-8\""), &value, &flag) && flag);
    CHECK(40, !CALL(value, 8, &s) && same(s, L"text/html") && !CALL(value, 6, &s) && same(s, L"utf-8"));
    CHECK(41, !CALL(media, 7, text(L"nonsense"), &value, &flag) && !flag);
    void *properties = NULL, *back = NULL;
    CHECK(42, !CALL(r, 11, &properties) && !CALL(properties, 10, text(L"RequestArgs"), h, &flag) &&
              !CALL(properties, 6, text(L"RequestArgs"), &back) && back == h);
}
static void transfers(void) {
    void *filter = NULL, *client = NULL, *op = NULL, *response = NULL, *s = NULL, *h = NULL, *out = NULL, *body = NULL;
    u8 flag = 1;
    u32 n = 0;
    CHECK(50, !RoActivateInstance(text(L"Windows.Web.Http.Filters.HttpBaseProtocolFilter"), &filter) && filter);
    void *settings = ask(filter, &id_IHttpBaseProtocolFilter);
    CHECK(51, settings && !CALL(settings, 6, &flag) && flag && !CALL(settings, 9, 0) && !CALL(settings, 8, &flag) && !flag);
    CHECK(52, CALL(settings, 16, &out) == RT_NOT_IMPLEMENTED); // Certificate errors cannot be ignored.
    CHECK(53, !CALL(factory(L"Windows.Web.Http.HttpClient", &id_IHttpClientFactory), 6, filter, &client) && client);

    void *r = request(POST, HOST L"/echo");
    CALL(r, 8, &h);
    CALL(h, 33, text(L"X-Probe"), text(L"seen"));
    CHECK(54, !CALL(r, 7, content(L"Gr\u00fc\u00dfe", L"application/json")));
    CHECK(55, !CALL(client, 14, r, &op) && !wait(op, &response, 10) && status(response) == 200);
    CHECK(56, same(body_text(response), L"POST /echo seen Gr\u00fc\u00dfe"));
    CHECK(57, !CALL(response, 8, &h) && !CALL(ask(h, &id_StringMap), 6, text(L"Set-Cookie"), &s) && same(s, L"a=1, b=2"));
    CHECK(58, !CALL(response, 6, &body) && !CALL(body, 6, &h) && !CALL(ask(h, &id_StringMap), 8, text(L"Content-Length"), &flag) && flag);

    CHECK(60, !CALL(client, 11, uri(HOST L"/cookies/set"), &op) && !wait(op, &s, 10) && starts(s, L"sid=1"));
    CHECK(61, !CALL(settings, 7, 0) && !CALL(client, 7, uri(HOST L"/moved"), &op) && !wait(op, &response, 10) && status(response) == 302);
    void *location = NULL;
    CHECK(62, !CALL(response, 8, &h) && !CALL(ask(h, &id_StringMap), 6, text(L"Location"), &s) && same(s, L"/dir/page?x=1#part"));
    CHECK(63, !CALL(h, 13, &location) && !location); // Not a complete address
    CALL(settings, 7, 1);
    CHECK(64, CALL(client, 11, uri(HOST L"/private"), &op) == 0 && wait(op, &s, 10) == 0x80190191u);

    // A large body, read in pieces while it arrives
    void *stream = NULL, *reader = NULL;
    CHECK(70, !CALL(client, 8, uri(HOST L"/large"), 1, &op) && !wait(op, &response, 10) && !CALL(response, 6, &body));
    CHECK(71, !CALL(body, 9, &op) && !wait(op, &stream, 10));
    CHECK(72, !CALL(factory(L"Windows.Storage.Streams.DataReader", &id_IDataReaderFactory), 6, stream, &reader));
    u32 total = 0;
    static u8 piece[70000];
    for (;;) {
        CHECK(73, !CALL(reader, 29, 65536u, &op) && !wait(op, &n, 8));
        if (!n) break;
        CHECK(74, n <= 65536 && !CALL(reader, 14, n, piece));
        for (u32 i = 0; i < n; ++i) CHECK(75, piece[i] == (total + i) % 251);
        total += n;
    }
    CHECK(76, total == 300000);

    // Form data
    void *form = NULL;
    CHECK(80, !CALL(factory(L"Windows.Web.Http.HttpMultipartFormDataContent", &id_IHttpMultipartFormDataContentFactory), 6, text(L"cut"), &form));
    void *parts = ask(form, &id_IHttpMultipartFormDataContent);
    CHECK(81, parts && !CALL(parts, 7, content(L"value", L"text/plain"), text(L"field")));
    CHECK(82, CALL(parts, 7, content(L"value", L"text/plain"), text(L"a\"b")) == RT_INVALID);
    CHECK(83, !CALL(client, 12, uri(HOST L"/form"), form, &op) && !wait(op, &response, 10));
    CHECK(84, same(body_text(response), L"POST /form - --cut\r\nContent-Type: text/plain; charset=UTF-8\r\n"
                                       L"Content-Disposition: form-data; name=\"field\"\r\n\r\nvalue\r\n--cut--\r\n"));

    // Canceling ends the wait at once and tells the handler.
    Handler handler = {handler_methods, 1, 0, 0};
    CHECK(90, !CALL(client, 7, uri(HOST L"/slow"), &op) && !CALL(op, 8, &handler));
    Sleep(200);
    u32 before = GetTickCount();
    void *info = ask(op, &id_IAsyncInfo);
    CHECK(91, !CALL(info, 9) && handler.calls == 1 && handler.state == 2);
    CHECK(92, wait(op, &response, 10) == RT_ABORTED && GetTickCount() - before < 500);
    CHECK(93, !CALL(client, 7, uri(HOST L"/slow"), &op) && !(handler.calls = 0) && !CALL(op, 8, &handler));
    for (u32 i = 0; i < 5000 && !handler.calls; ++i) Sleep(1);
    CHECK(94, handler.calls == 1 && handler.state == 1 && !CALL(op, 10, &response) && status(response) == 200);
    CHECK(95, CALL(client, 7, uri(L"http://10.0.2.2:9/"), &op) == 0 && wait(op, &response, 10) >> 16 == 0x8007);
}
void start(void) {
    const u16 *line = GetCommandLineW();
    u32 n = 0;
    while (line[n]) ++n;
    CHECK(1, !RoInitialize(1));
    void *active = factory(L"Windows.Web.Http.Filters.HttpBaseProtocolFilter", &active_id), *filter = NULL;
    CHECK(2, active && !CALL(active, 6, &filter) && ask(filter, &id_IHttpFilter));
    void *client = NULL, *op = NULL, *response = NULL;
    if (n > 3 && line[n - 3] == 't' && line[n - 2] == 'l' && line[n - 1] == 's') {
        CHECK(3, !RoActivateInstance(text(L"Windows.Web.Http.HttpClient"), &client));
        CHECK(4, !CALL(client, 7, uri(L"https://10.0.2.2:8796/"), &op));
        CHECK(5, wait(op, &response, 10) == 0x80072f8fu && !response); // ERROR_WINHTTP_SECURE_FAILURE
        ExitProcess(0);
    }
    if (n > 3 && line[n - 3] == 'n' && line[n - 2] == 'e' && line[n - 1] == 't') {
        CHECK(3, !RoActivateInstance(text(L"Windows.Web.Http.HttpClient"), &client));
        CHECK(6, !CALL(client, 7, uri(L"https://example.com/"), &op));
        CHECK(7, !wait(op, &response, 10) && status(response) == 200 && body_text(response));
        ExitProcess(0);
    }
    buffers();
    headers();
    transfers();
    ExitProcess(0);
}
