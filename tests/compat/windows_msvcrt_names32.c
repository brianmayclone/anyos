// SPDX-License-Identifier: MIT
// Functions that old PE32 programs import from msvcrt.dll, and lookups of
// socket functions by number. The exit code names the first failed check.
typedef unsigned U;
typedef unsigned short W;
typedef long long I64;
#define API __declspec(dllimport)
API int abs(int);
API int _snwprintf(W *, U, const W *, ...);
API char *_itoa(int, char *, int);
API char *_i64toa(I64, char *, int);
API char *_strrev(char *);
API char *_strupr(char *);
API int _memicmp(const void *, const void *, U);
API char *_fullpath(char *, const char *, U);
API char *_getcwd(char *, int);
API int _chdir(const char *);
API int _mkdir(const char *);
API int _rmdir(const char *);
API void _splitpath(const char *, char *, char *, char *, char *);
API void _makepath(char *, const char *, const char *, const char *, const char *);
typedef struct { U drive; W ino, mode; short links, uid, gid, pad; U rdev; int size, accessed, modified, created; } Stat;
API int _stat(const char *, Stat *);
API void free(void *);
API int *_errno(void);
typedef struct { char *next; int left; char *base; int flags, file, one, size; char *name; } File;
extern API File _iob[];
API File *__iob_func(void);
API int fprintf(File *, const char *, ...);
API unsigned __stdcall LoadLibraryA(const char *);
API void *__stdcall GetProcAddress(unsigned, const char *);
API int __stdcall GetFileAttributesExA(const char *, U, void *);
API __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
static int same(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
__asm__(".globl _truncate\n_truncate:\n fldl 4(%esp)\n jmp *__imp___ftol\n");
int _fltused = 1;
I64 truncate(double);

void mainCRTStartup(void) {
    static char text[300], drive[4], folder[260], name[260], extension[260];
    CHECK(1, abs(-7) == 7 && abs(9) == 9);
    CHECK(2, truncate(2.9) == 2 && truncate(-2.9) == -2 && truncate(-6e9) == -6000000000);
    CHECK(3, same(_itoa(-120, text, 10), "-120") && same(_itoa(-1, text, 16), "ffffffff"));
    CHECK(4, same(_i64toa((-9223372036854775807ll - 1), text, 10), "-9223372036854775808"));
    CHECK(5, same(_strrev(_strupr(_i64toa(0xabc1234567, text, 16))), "7654321CBA"));
    CHECK(6, !_memicmp("AbcX", "aBCy", 3) && _memicmp("AbcX", "aBCy", 4) < 0);
    W wide[8];
    CHECK(7, _snwprintf(wide, 8, L"%d-%s", 12, L"ab") == 5 && wide[4] == 'b' && !wide[5]);
    CHECK(8, _iob == __iob_func() && sizeof(File) == 32 && fprintf(_iob + 1, "%s\n", "stdout") == 7);

    _splitpath("C:\\a.b\\file.tar.gz", drive, folder, name, extension);
    CHECK(9, same(drive, "C:") && same(folder, "\\a.b\\") && same(name, "file.tar") && same(extension, ".gz"));
    _makepath(text, "C", "\\a.b", "file", "gz");
    CHECK(10, same(text, "C:\\a.b\\file.gz"));
    CHECK(11, !_mkdir("C:\\Users\\Public\\names32") && _mkdir("C:\\Users\\Public\\names32") == -1 && *_errno() == 17);
    CHECK(12, !_chdir("C:\\Users\\Public\\names32") && same(_getcwd(text, 300), "C:\\Users\\Public\\names32"));
    CHECK(13, same(_fullpath(text, "..\\x.txt", 300), "C:\\Users\\Public\\x.txt") && !_fullpath(text, "x", 4) && *_errno() == 34);
    char *own = _fullpath(0, "y", 0);
    CHECK(14, own && same(own, "C:\\Users\\Public\\names32\\y"));
    free(own);
    Stat s;
    CHECK(15, !_stat(".", &s) && (s.mode & 0xf000) == 0x4000);
    CHECK(16, !_chdir("C:\\") && !_rmdir("C:\\Users\\Public\\names32"));
    CHECK(17, _stat("C:\\Users\\Public\\names32", &s) == -1 && *_errno() == 2);
    CHECK(18, !_stat("C:\\Windows\\System32\\kernel32.dll", &s) && s.size > 1000 && (s.mode & 0xf000) == 0x8000 && s.modified);
    U data[9];
    CHECK(19, GetFileAttributesExA("C:\\Windows", 0, data) && data[0] & 16);

    // WSOCK32 numbers some functions differently from WS2_32.
    unsigned now = LoadLibraryA("ws2_32.dll"), old = LoadLibraryA("WSOCK32.dll");
#define BY(module, n) GetProcAddress(module, (const char *)(n))
    CHECK(20, BY(now, 13) && BY(now, 13) == GetProcAddress(now, "listen") && BY(old, 13) == BY(now, 13));
    CHECK(21, BY(old, 10) == BY(now, 11) && BY(old, 12) == BY(now, 10) && BY(old, 11) == BY(now, 12));
    CHECK(22, BY(old, 115) == GetProcAddress(old, "WSAStartup") && !BY(old, 99));
    ExitProcess(0);
}
