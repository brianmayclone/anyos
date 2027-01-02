// SPDX-License-Identifier: MIT
// PE32 MSVCRT wide formatting, UCRT numbered arguments and checked stream output.
#include <stdarg.h>
#include <stdint.h>
typedef unsigned U;
typedef uint16_t W;
typedef struct Stream Stream;
typedef void (*Handler)(const W *, const W *, const W *, U, uintptr_t);
#define I __declspec(dllimport)
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define INVALID(call) do { *_errno() = 0; CHECK((call) == -1 && *_errno() == 22); } while (0)
I __declspec(noreturn) void __stdcall ExitProcess(U);
I int __stdcall DeleteFileA(const char *);
I U __stdcall GetModuleHandleA(const char *);
I void *__stdcall GetProcAddress(U, const char *);
I int *_errno(void);
I extern const int _sys_nerr;
I extern const char *const _sys_errlist[];
I const int *__sys_nerr(void);
I const char *const *__sys_errlist(void);
I Handler _set_invalid_parameter_handler(Handler);
I int __stdio_common_vsprintf_p(uint64_t, char *, U, const char *, void *, va_list);
I int __stdio_common_vswprintf_p(uint64_t, W *, U, const W *, void *, va_list);
I int __stdio_common_vfprintf_s(uint64_t, Stream *, const char *, void *, va_list);
I int __stdio_common_vfwprintf_s(uint64_t, Stream *, const W *, void *, va_list);
I Stream *fopen(const char *, const char *);
I U fread(void *, U, U, Stream *);
I int fclose(Stream *);
// Legacy msvcrt.dll takes no buffer size and expects UTF-16 for %s.
I int swprintf(W *, const W *, ...);
I int vswprintf(W *, const W *, va_list);
typedef struct { char *next; int left; } File;
I int _filbuf(File *);
I int _flsbuf(int, File *);
int _fltused = 1;

static unsigned rejections;
static void rejected(const W *expr, const W *fn, const W *file, U line, uintptr_t reserved) {
    ++rejections;
    (void)expr; (void)fn; (void)file; (void)line; (void)reserved;
}

static char out[64];
static int numbered(const char *fmt, ...) {
    va_list args;
    va_start(args, fmt);
    int n = __stdio_common_vsprintf_p(0, out, sizeof out, fmt, 0, args);
    va_end(args);
    return n;
}
static int same(int n, const char *want) {
    if (n < 0 || (U)n >= sizeof out) return 0;
    for (int i = 0; i < n; ++i)
        if (!want[i] || out[i] != want[i]) return 0;
    return !want[n] && !out[n];
}
static int numbered_wide(W *dst, U count, const W *fmt, ...) {
    va_list args;
    va_start(args, fmt);
    int n = __stdio_common_vswprintf_p(0, dst, count, fmt, 0, args);
    va_end(args);
    return n;
}

static int legacy_va(W *dst, const W *fmt, ...) {
    va_list args;
    va_start(args, fmt);
    int n = vswprintf(dst, fmt, args);
    va_end(args);
    return n;
}

static void legacy_wide(void) {
    static const W want[] = L"A\u03a9:-42";
    enum { count = sizeof want / sizeof *want };
    W dst[count + 1];
    for (int via_list = 0; via_list < 2; ++via_list) {
        for (U i = 0; i <= count; ++i) dst[i] = 0x5a5a;
        if (via_list)
            CHECK(legacy_va(dst, L"%s:%d", L"A\u03a9", -42) == count - 1);
        else
            CHECK(swprintf(dst, L"%s:%d", L"A\u03a9", -42) == count - 1);
        for (U i = 0; i < count; ++i) CHECK(dst[i] == want[i]);
        CHECK(dst[count] == 0x5a5a);
    }
}

static void wide_positions(void) {
    // The pointer follows both two-word arguments. Width and precision
    // are separate one-word arguments beyond the pointer.
    static const W want[] = L"\u03a9:  2.50:1099511627776:-3:\u03a9";
    enum { count = sizeof want / sizeof *want };
    W dst[count + 1];
    for (U i = 0; i <= count; ++i) dst[i] = 0x5a5a;
    CHECK(numbered_wide(dst, count, L"%4$ls:%3$*5$.*6$f:%2$lld:%1$d:%4$ls",
                        -3, 1LL << 40, 2.5, L"\u03a9", 6, 2) == count - 1);
    for (U i = 0; i < count; ++i) CHECK(dst[i] == want[i]);
    CHECK(dst[count] == 0x5a5a);
    INVALID(numbered_wide(dst, count, L"%1$ls %1$hs", L"abc"));
    INVALID(numbered_wide(dst, count, L"%2$f", 0, 2.5));
}

static int narrow(Stream *s, const char *fmt, ...) {
    va_list args;
    va_start(args, fmt);
    int n = __stdio_common_vfprintf_s(0, s, fmt, 0, args);
    va_end(args);
    return n;
}
static int wide(Stream *s, const W *fmt, ...) {
    va_list args;
    va_start(args, fmt);
    int n = __stdio_common_vfwprintf_s(0, s, fmt, 0, args);
    va_end(args);
    return n;
}

static void streams(void) {
    static const char name[] = "C:\\Users\\Public\\crt-format32.tmp";
    static const unsigned char expected[] = {'A', ':', '4', '2', '\n', 0xa9, 3, ':', 0, '7', 0, '\n', 0};
    unsigned char bytes[sizeof expected + 1];
    Stream *s = fopen(name, "wbx");
    CHECK(s);
    CHECK(narrow(s, "%s:%d\n", "A", 42) == 5);
    int marker = 123;
    INVALID(narrow(s, "fail%n", &marker));
    CHECK(marker == 123);
    INVALID(narrow(s, "fail%s", (const char *)0));
    CHECK(wide(s, L"%ls:%d\n", L"\u03a9", 7) == 4);
    INVALID(wide(s, L"fail%n", &marker));
    CHECK(marker == 123);
    INVALID(wide(s, L"fail%ls", (const W *)0));
    CHECK(!fclose(s));
    s = fopen(name, "rb");
    CHECK(s && fread(bytes, 1, sizeof bytes, s) == sizeof expected);
    CHECK(!fclose(s) && DeleteFileA(name));
    for (U i = 0; i < sizeof expected; ++i) CHECK(bytes[i] == expected[i]);
}

// Legacy getc and putc decrement the count before calling the slow path.
static int take(File *f) { return --f->left >= 0 ? (unsigned char)*f->next++ : _filbuf(f); }
static int put(int c, File *f) { return --f->left >= 0 ? (unsigned char)(*f->next++ = (char)c) : _flsbuf(c, f); }

static void legacy_buffers(void) {
    // Keep MSVCRT FILE objects separate from the UCRT streams above.
    U crt = GetModuleHandleA("msvcrt.dll");
    CHECK(crt);
    File *(*open_file)(const char *, const char *) = GetProcAddress(crt, "fopen");
    int (*close_file)(File *) = GetProcAddress(crt, "fclose");
    CHECK(open_file && close_file);
    static const char name[] = "C:\\Users\\Public\\crt-buffer32.tmp";
    static const char bytes[] = "\200A\n\000\377";
    File *f = open_file(name, "wbx");
    CHECK(f);
    for (U i = 0; i < sizeof bytes - 1; ++i) CHECK(put(bytes[i], f) == (unsigned char)bytes[i] && f->left == 0);
    CHECK(!close_file(f));
    f = open_file(name, "rb");
    CHECK(f);
    for (U i = 0; i < sizeof bytes - 1; ++i) CHECK(take(f) == (unsigned char)bytes[i] && f->left == 0);
    CHECK(take(f) == -1 && f->left == 0 && take(f) == -1 && f->left == 0);
    CHECK(!close_file(f) && DeleteFileA(name));
}

void mainCRTStartup(void) {
    // MSVCRT imports the error table as data, UCRT exposes it through functions.
    CHECK(_sys_nerr == 81 && *__sys_nerr() == _sys_nerr);
    const char *const *messages = __sys_errlist();
    CHECK(messages && _sys_errlist[2][0] == 'N' && _sys_errlist[80][0] == 'R');
    for (int i = 0; i < _sys_nerr; ++i)
        CHECK(_sys_errlist[i] && _sys_errlist[i][0] && messages[i] == _sys_errlist[i]);
    Handler old = _set_invalid_parameter_handler(rejected);
    // On x86 the argument after a double or long long skips two stack words.
    CHECK(same(numbered("%4$s:%2$lld:%1$d:%3$d:%2$lld", 7, 1LL << 40, -3, "ok"),
               "ok:1099511627776:7:-3:1099511627776"));
    CHECK(same(numbered("[%1$*3$.*2$f|%4$d]", 2.5, 2, 6, 9), "[  2.50|9]"));
    CHECK(same(numbered("%d:%lld:%s", 2, 1LL << 40, "abc"), "2:1099511627776:abc"));
    INVALID(numbered("%1$d %3$d", 1, 2, 3));
    INVALID(numbered("%1$d %d", 1, 2));
    INVALID(numbered("%d %1$d", 1, 2));
    INVALID(numbered("%1$*d", 1, 2));
    INVALID(numbered("%1$s %1$ls", "abc"));
    INVALID(numbered("%1$d %1$lld", 5LL));
    wide_positions();
    legacy_wide();
    legacy_buffers();
    rejections = 0;
    streams();
    CHECK(rejections == 4);
    CHECK(_set_invalid_parameter_handler(old) == rejected);
    ExitProcess(0);
}
