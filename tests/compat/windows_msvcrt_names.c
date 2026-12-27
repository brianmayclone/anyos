// SPDX-License-Identifier: MIT
// Functions and variables of the old msvcrt.dll that PE32+ programs built with
// MinGW import. The exit code names the line of the first failed check.
typedef unsigned U;
typedef unsigned short W;
typedef long long I64;
typedef unsigned long long U64;
#define API __declspec(dllimport)
typedef struct { char *next; int left; } File;
API int wcsncmp(const W *, const W *, U64);
API double ldexp(double, int), _hypot(double, double), difftime(I64, I64), _chgsign(double);
typedef struct { int quot, rem; } Quotient;
API Quotient div(int, int);
API int abs(int), iscntrl(int), ispunct(int), _isctype(int, int), atol(const char *);
API U _rotl(U, int);
API U64 _rotr64(U64, int);
API int _putenv(const char *);
API char *getenv(const char *);
API int _snwprintf(W *, U64, const W *, ...), swprintf(W *, const W *, ...), _scprintf(const char *, ...);
API int sprintf_s(char *, U64, const char *, ...), sscanf_s(const char *, const char *, ...);
API int _snprintf_s(char *, U64, U64, const char *, ...);
API char *_strrev(char *), *_i64toa(I64, char *, int), *_ltoa(int, char *, int), *_ctime64(const I64 *);
API int _strnicmp_l(const char *, const char *, U64, void *);
API void _splitpath(const char *, char *, char *, char *, char *);
API void _makepath(char *, const char *, const char *, const char *, const char *);
API void *_lfind(const void *, const void *, U *, U, int (*)(const void *, const void *));
API void *_lsearch(const void *, void *, U *, U, int (*)(const void *, const void *));
API I64 time(I64 *);
API int _time32(int *);
API int _timezone, _daylight;
API char *_tzname[2];
API File *fopen(const char *, const char *), *freopen(const char *, const char *, File *), *_popen(const char *, const char *);
API int fclose(File *), _pclose(File *), fputws(const W *, File *), _flsbuf(int, File *), _filbuf(File *);
API char *fgets(char *, int, File *);
API int _fileno(File *), _pipe(int *, U, int), _read(int, void *, U), _write(int, const void *, U), _close(int), system(const char *);
API int _locking(int, int, int), _chmod(const char *, int), _wremove(const W *), _unlink(const char *), fseek(File *, int, int);
typedef struct { U attributes; I64 created, accessed, modified; U size; char name[260]; } Found;
API I64 _findfirst(const char *, Found *);
API int _findnext(I64, Found *), _findclose(I64);
typedef struct { U drive; W ino, mode; short links, uid, gid, pad; U rdev; int size; I64 accessed, modified, created; } Stat;
API int _stat(const char *, Stat *), _wstat(const W *, Stat *);
API char *tmpnam(char *), *_tempnam(const char *, const char *);
API void free(void *);
API int *_errno(void);
API U64 _beginthread(void (*)(void *), U, void *);
API void _endthread(void);
API __declspec(noreturn) void ExitProcess(U);
API void Sleep(U);
API int TryEnterCriticalSection(void *);
API void LeaveCriticalSection(void *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
int _fltused = 1;
static int same(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int starts(const char *a, const char *b) {
    while (*b && *a == *b) ++a, ++b;
    return !*b;
}
static int equal(const void *a, const void *b) { return *(const int *)a - *(const int *)b; }
static volatile int ran;
static void leave(void *arg) {
    __atomic_fetch_add(&ran, *(int *)arg, __ATOMIC_RELAXED);
    _endthread();
    ran = -100;
}
static void finish(void *arg) { __atomic_fetch_add(&ran, *(int *)arg, __ATOMIC_RELAXED); }
// What the macros getc and putc of old headers do.
static int take(File *f) { return --f->left >= 0 ? (unsigned char)*f->next++ : _filbuf(f); }
static int put(int c, File *f) { return --f->left >= 0 ? (unsigned char)(*f->next++ = (char)c) : _flsbuf(c, f); }

static void numbers(void) {
    CHECK(wcsncmp(L"Inter", L"Segoe", 5) < 0 && !wcsncmp(L"abcX", L"abcY", 3) && wcsncmp(L"b", L"a", 1) > 0);
    CHECK(ldexp(0.75, 4) == 12.0 && _hypot(3, 4) == 5 && difftime(100, 40) == 60 && _chgsign(2) == -2);
    const Quotient q = div(-17, 5);
    CHECK(q.quot == -3 && q.rem == -2 && abs(-7) == 7 && atol("-42x") == -42);
    CHECK(iscntrl(7) && !iscntrl('a') && ispunct('!') && _isctype('7', 4) && !_isctype('x', 4) && !_isctype(-1, 4));
    CHECK(_rotl(0x80000001, 4) == 0x18 && _rotr64(1, 1) == 1ull << 63);
    int list[4] = {5, 9, 2}, key = 9;
    U count = 3;
    CHECK(_lfind(&key, list, &count, 4, equal) == list + 1);
    key = 7;
    CHECK(!_lfind(&key, list, &count, 4, equal) && _lsearch(&key, list, &count, 4, equal) == list + 3 && count == 4 && list[3] == 7);
    const I64 now = time(0), day = 86400;
    CHECK(now > 1700000000 && _time32(0) - now <= 1 && same(_ctime64(&day), "Fri Jan 02 00:00:00 1970\n"));
    CHECK(_daylight == 0 && _timezone == 0 && _tzname[0] && *_tzname[0] && _tzname[1]);
}
static void text(void) {
    static char out[300], drive[4], folder[260], name[260], extension[260];
    static W wide[40];
    CHECK(!_putenv("MSVCRT_NAMES=a=b") && same(getenv("MSVCRT_NAMES"), "a=b") && _putenv("nothing") == -1);
    CHECK(!_putenv("msvcrt_names=c") && same(getenv("MSVCRT_NAMES"), "c") && getenv("PATH"));
    CHECK(!_putenv("MSVCRT_NAMES=") && !getenv("MSVCRT_NAMES"));
    CHECK(_snwprintf(wide, 40, L"%d-%s", 12, L"ab") == 5 && wide[4] == 'b' && !wide[5]);
    CHECK(swprintf(wide, L"%s/%u", L"xyz", 7) == 5 && wide[4] == '7' && _scprintf("%05d|", 3) == 6);
    CHECK(sprintf_s(out, 300, "%s %d", "ab", 5) == 4 && same(out, "ab 5"));
    CHECK(_snprintf_s(out, 300, (U64)-1, "%c%c", 'o', 'k') == 2 && same(out, "ok"));
    int number = 0;
    CHECK(sscanf_s("17 word", "%d %s", &number, out, 300) == 2 && number == 17 && same(out, "word"));
    CHECK(same(_strrev(_i64toa(-120, out, 10)), "021-") && same(_ltoa(-1, out, 16), "ffffffff"));
    CHECK(!_strnicmp_l("ABCd", "abcX", 3, 0));
    _splitpath("C:\\a.b\\file.tar.gz", drive, folder, name, extension);
    CHECK(same(drive, "C:") && same(folder, "\\a.b\\") && same(name, "file.tar") && same(extension, ".gz"));
    _makepath(out, "C", "\\a.b", "file", "gz");
    CHECK(same(out, "C:\\a.b\\file.gz"));
}
static void files(void) {
    static const char path[] = "C:\\Users\\Public\\msvcrt names.txt";
    static char line[300];
    static Found found;
    Stat s;
    File *f = fopen(path, "wb");
    CHECK(f && TryEnterCriticalSection((char *)f + 48)); // MinGW locks a stream through what follows FILE
    LeaveCriticalSection((char *)f + 48);
    CHECK(!fputws(L"wide\n", f) && !fclose(f)); // binary: UTF-16
    CHECK(!_stat(path, &s) && s.size == 10 && (s.mode & 0xf000) == 0x8000 && s.modified > 1700000000);
    CHECK(!_wstat(L"C:\\Windows", &s) && (s.mode & 0xf000) == 0x4000);
    CHECK((f = fopen(path, "wb")) != 0);
    for (const char *p = "one\ntwo\377"; *p; ++p) CHECK(put(*p, f) == (unsigned char)*p);
    CHECK((f = freopen(path, "rb", f)) != 0);
    for (const char *p = "one\ntwo\377"; *p; ++p) CHECK(take(f) == (unsigned char)*p);
    CHECK(take(f) == -1 && take(f) == -1 && !fclose(f));

    const I64 search = _findfirst("C:\\Users\\Public\\msvcrt n*.*", &found);
    CHECK(search != -1 && same(found.name, "msvcrt names.txt") && found.size == 8);
    CHECK(_findnext(search, &found) == -1 && !_findclose(search));
    CHECK(_findfirst("C:\\Users\\Public\\msvcrt none*", &found) == -1 && *_errno() == 2);

    CHECK((f = fopen(path, "r+b")) != 0);
    CHECK(!_locking(_fileno(f), 2, 4) && !_locking(_fileno(f), 0, 4) && _locking(_fileno(f), 9, 4) == -1);
    CHECK(!fclose(f) && !_chmod(path, 0400) && !_stat(path, &s) && !(s.mode & 0200));
    CHECK(!_chmod(path, 0600) && !_stat(path, &s) && s.mode & 0200 && !_unlink(path) && _stat(path, &s) == -1);

    char own[14], *other = _tempnam(0, "nam");
    CHECK(tmpnam(own) == own && own[0] == '\\' && _stat(own, &s) == -1 && !same(own, tmpnam(0)));
    CHECK(other && _stat(other, &s) == -1 && (f = fopen(other, "w")) != 0 && !fclose(f) && !_unlink(other));
    free(other);

    int ends[2];
    CHECK(!_pipe(ends, 512, 0x8000) && _write(ends[1], "pipe", 4) == 4 && _read(ends[0], line, 9) == 4 && starts(line, "pipe"));
    CHECK(!_close(ends[1]) && _read(ends[0], line, 9) == 0 && !_close(ends[0]));
}
static void programs(void) {
    static char line[300];
    File *f = _popen("echo hello pipe", "r");
    CHECK(f && fgets(line, 300, f) && same(line, "hello pipe\n") && !fgets(line, 300, f));
    CHECK(!_pclose(f) && _pclose(f) == -1);
    CHECK((f = _popen("exit 7", "r")) && _pclose(f) == 7 && !_popen("x", "q"));
    CHECK(system("exit 5") == 5 && system(0));
}
static void threads(void) {
    static int one = 1, ten = 10;
    for (int i = 0; i < 20; ++i) CHECK(_beginthread(i & 1 ? finish : leave, 0, i & 1 ? &one : &ten) != (U64)-1);
    for (int i = 0; i < 200 && ran != 110; ++i) Sleep(10);
    Sleep(50);
    CHECK(ran == 110);
}
void mainCRTStartup(void) {
    numbers();
    text();
    files();
    threads();
    programs();
    ExitProcess(0);
}
