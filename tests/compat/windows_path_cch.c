// SPDX-License-Identifier: MIT
// PE32+: the path functions with flags, through the contract that programs
// import them from. Office's speech library ends Word if one is missing.
// Exit code 0, or the number of the failed check.
#include <stddef.h>
#include <stdint.h>
#define API __declspec(dllimport)
typedef uint16_t W;
API void __stdcall ExitProcess(unsigned);
API void *__stdcall LocalFree(void *);
API long __stdcall PathCchCanonicalizeEx(W *, size_t, const W *, unsigned);
API long __stdcall PathAllocCanonicalize(const W *, unsigned, W **);
API long __stdcall PathCchCombine(W *, size_t, const W *, const W *);
API long __stdcall PathCchAppend(W *, size_t, const W *);
API long __stdcall PathCchAppendEx(W *, size_t, const W *, unsigned);
API long __stdcall PathCchAddBackslash(W *, size_t);
API int __stdcall PathCchIsRoot(const W *);
API long __stdcall PathCchRemoveBackslash(W *, size_t);
API long __stdcall PathCchRemoveFileSpec(W *, size_t);
enum { LONG_PATHS = 1, LONG_PROCESS = 2, KEEP_SEGMENTS = 8, EXTENDED = 16, SLASH = 32, SLASHES = 64 };
#define INVALID (long)0x80070057
#define CHECK(code, what) do { if (!(what)) ExitProcess(code); } while (0)
static W out[32768], in[32768];
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int is(const W *path, unsigned flags, const W *want) {
    return !PathCchCanonicalizeEx(out, 32768, path, flags) && same(out, want);
}
// "C:\" and then folders of nine letters.
static unsigned deep(unsigned units) {
    unsigned n = 0;
    for (const W *s = L"C:"; *s;) in[n++] = *s++;
    while (n < units) in[n] = (n - 2) % 10 ? 'a' : '\\', ++n;
    in[n] = 0;
    return n;
}
void mainCRTStartup(void) {
    W *made;
    CHECK(1, is(L"C:\\a\\.\\b\\..\\c.", LONG_PATHS, L"C:\\a\\c"));
    CHECK(2, is(L"C:\\a\\c.", LONG_PATHS | KEEP_SEGMENTS, L"C:\\a\\c."));
    CHECK(3, is(L"C:/a/b", LONG_PATHS | SLASHES, L"C:\\a\\b") && is(L"C:\\a/b", 0, L"C:\\a/b"));
    CHECK(4, is(L"C:\\a", LONG_PATHS | SLASH, L"C:\\a\\") && is(L"C:\\", SLASH, L"C:\\"));
    CHECK(5, is(L"C:\\a", EXTENDED, L"\\\\?\\C:\\a"));
    CHECK(6, is(L"\\\\server\\share\\a", EXTENDED, L"\\\\?\\UNC\\server\\share\\a"));
    CHECK(7, PathCchCanonicalizeEx(out, 260, L"C:\\", 0x80) == INVALID && !out[0]);
    CHECK(8, PathCchCanonicalizeEx(out, 260, L"C:\\", LONG_PROCESS) == INVALID);
    CHECK(9, PathCchCanonicalizeEx(out, 260, L"C:\\", LONG_PATHS | EXTENDED) == INVALID);
    CHECK(10, PathCchCanonicalizeEx(NULL, 260, L"C:\\", 0) == INVALID);
    CHECK(11, PathCchCanonicalizeEx(out, 4, L"C:\\a", 0) == (long)0x8007007a && !out[0]);
    // Longer than MAX_PATH: refused, with prefix, or as it is.
    unsigned n = deep(400);
    CHECK(12, PathCchCanonicalizeEx(out, 32768, in, 0) == (long)0x800700ce);
    CHECK(13, !PathCchCanonicalizeEx(out, 32768, in, LONG_PATHS) && out[0] == '\\' && out[2] == '?' && same(out + 4, in));
    CHECK(14, is(in, LONG_PATHS | LONG_PROCESS, in) && n == 400);
    CHECK(15, !PathAllocCanonicalize(L"C:\\a\\..\\b", LONG_PATHS, &made) && same(made, L"C:\\b") && !LocalFree(made));
    CHECK(16, PathAllocCanonicalize(NULL, 0, &made) == INVALID && !made);
    CHECK(17, !PathCchCombine(out, 260, L"C:\\a", L"b") && same(out, L"C:\\a\\b"));
    CHECK(18, !PathCchAppend(out, 260, L"\\c") && same(out, L"C:\\a\\b\\c"));
    CHECK(19, !PathCchAppendEx(out, 260, L"..\\d", LONG_PATHS) && same(out, L"C:\\a\\b\\d"));
    CHECK(20, !PathCchAddBackslash(out, 260) && same(out, L"C:\\a\\b\\d\\") && PathCchAddBackslash(out, 260) == 1);
    CHECK(21, PathCchAddBackslash((W[]){'C', ':', 0}, 3) == (long)0x8007007a);
    CHECK(22, !PathCchRemoveBackslash(out, 260) && !PathCchRemoveFileSpec(out, 260) && same(out, L"C:\\a\\b"));
    CHECK(23, PathCchIsRoot(L"C:\\") && PathCchIsRoot(L"\\") && PathCchIsRoot(L"\\\\server\\share"));
    CHECK(24, !PathCchIsRoot(L"C:") && !PathCchIsRoot(L"C:\\a") && !PathCchIsRoot(L"") && !PathCchIsRoot(NULL));
    // A relative directory is canonicalized before a child name is appended.
    CHECK(25, !PathAllocCanonicalize(L"{bundle}\\", LONG_PATHS, &made) &&
              same(made, L"{bundle}\\") && !LocalFree(made));
    CHECK(26, is(L"{bundle}", LONG_PATHS, L"{bundle}") &&
              is(L"one\\two\\..\\", 0, L"one\\") &&
              is(L"C:\\one\\\\", SLASH, L"C:\\one\\"));
    CHECK(27, is(L"folder/", 0, L"folder/") && is(L"folder/", SLASHES, L"folder\\"));
    CHECK(28, PathCchCanonicalizeEx(out, 4, L"abc\\", 0) == (long)0x8007007a && !out[0]);
    CHECK(29, !PathCchCanonicalizeEx(out, 5, L"abc\\", 0) && same(out, L"abc\\"));
    ExitProcess(0);
}
