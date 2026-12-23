// SPDX-License-Identifier: MIT
// Address helpers, file types and bind data of urlmon.dll. Exits with 0.
#include <stdint.h>
#define API __declspec(dllimport)
typedef uint32_t U;
typedef uint16_t W;
typedef struct { U kind; void *value, *owner; } Medium;
typedef struct Object { void *const *methods; } Object;
API U UrlMkGetSessionOption(U, void *, U, U *, U);
API U UrlMkSetSessionOption(U, const void *, U, U);
API U FindMimeFromData(void *, const W *, const void *, U, const W *, U, W **, U);
API U CopyStgMedium(const Medium *, Medium *);
API U CoInternetParseUrl(const W *, U, U, W *, U, U *, U);
API U CoInternetCompareUrl(const W *, const W *, U);
API U CoInternetQueryInfo(const W *, U, U, void *, U, U *, U);
API U CoInternetGetSession(U, Object **, U);
API U RegisterBindStatusCallback(Object *, Object *, Object **, U);
API U RevokeBindStatusCallback(Object *, Object *);
API U CreateBindCtx(U, Object **);
API void ReleaseStgMedium(Medium *);
API void CoTaskMemFree(void *);
API void *GlobalAlloc(U, uintptr_t);
API void *GlobalLock(void *);
API int GlobalUnlock(void *);
API __declspec(noreturn) void ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int type(const W *url, const char *data, U n, const W *proposed, const W *wanted) {
    W *out;
    if (FindMimeFromData(0, url, data, n, proposed, 0, &out, 0)) return 0;
    int ok = same(out, wanted);
    CoTaskMemFree(out);
    return ok;
}
void mainCRTStartup(void) {
    char agent[512];
    U n = 0, value = 9;
    enum { AGENT = 0x10000001 };
    CHECK(1, UrlMkGetSessionOption(AGENT, agent, 4, &n, 0) == 0x8007000e && n > 40);
    CHECK(2, !UrlMkGetSessionOption(AGENT, agent, sizeof agent, &n, 0) && !agent[n - 1] && agent[0] == 'M');
    CHECK(3, !UrlMkSetSessionOption(AGENT, "probe", 5, 0) &&
             !UrlMkGetSessionOption(AGENT, agent, sizeof agent, &n, 0) && n == 6 && agent[4] == 'e');
    CHECK(10, type(0, "%PDF-1.7", 8, 0, L"application/pdf") && type(0, "  <HTML>", 8, 0, L"text/html"));
    CHECK(11, type(0, "just words", 10, 0, L"text/plain") && type(0, "\1\2\3", 3, 0, L"application/octet-stream"));
    CHECK(12, type(L"http://a.b/c.CSS?x=1", 0, 0, 0, L"text/css"));
    CHECK(13, type(0, "%PDF-", 5, L"image/webp", L"image/webp"));
    Medium from = {1, GlobalAlloc(2, 8), 0}, to = {0};
    *(uint64_t *)GlobalLock(from.value) = 0x1122334455667788;
    GlobalUnlock(from.value);
    CHECK(20, !CopyStgMedium(&from, &to) && to.value != from.value);
    ReleaseStgMedium(&from);
    CHECK(21, *(uint64_t *)GlobalLock(to.value) == 0x1122334455667788);
    GlobalUnlock(to.value);
    ReleaseStgMedium(&to);
    W text[80];
    static const W url[] = L"https://example.org/a/b?c#d";
    CHECK(30, !CoInternetParseUrl(url, 4, 0, text, 80, &n, 0) && same(text, L"https://example.org") && n == 19);
    CHECK(31, !CoInternetParseUrl(url, 13, 0, text, 80, &n, 0) && same(text, L"https"));
    CHECK(32, !CoInternetParseUrl(url, 15, 0, text, 80, &n, 0) && same(text, L"example.org"));
    CHECK(33, !CoInternetParseUrl(url, 5, 0, text, 80, &n, 0) && same(text, L"https://example.org/a/b?c"));
    CHECK(34, CoInternetParseUrl(url, 4, 0, text, 5, &n, 0) != 0);
    CHECK(35, !CoInternetCompareUrl(L"http://example.org/a", L"http://example.org/a", 0) &&
              CoInternetCompareUrl(L"http://example.org/a", L"http://example.org/b", 0) == 1);
    CHECK(36, !CoInternetQueryInfo(url, 13, 0, &value, 4, &n, 0) && value == 1 &&
              !CoInternetQueryInfo(L"file:///C:/x", 8, 0, &value, 4, &n, 0) && !value);
    Object *session, *context, *old = (Object *)1;
    CHECK(40, !CoInternetGetSession(0, &session, 0) &&
              !((U(*)(void *, U, void *, U *, U))session->methods[9])(session, AGENT, agent, (n = 512, &n), 0) && n == 6);
    CHECK(41, !CreateBindCtx(0, &context) && !RegisterBindStatusCallback(context, session, &old, 0) && !old);
    CHECK(42, !RegisterBindStatusCallback(context, session, &old, 0) && old == session &&
              !RevokeBindStatusCallback(context, session));
    ExitProcess(0);
}
