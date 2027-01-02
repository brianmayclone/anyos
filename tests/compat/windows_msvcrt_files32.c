// SPDX-License-Identifier: MIT
// What PE32 programs of MinGW, such as MPlayer, import from msvcrt.dll for
// files, times and the environment. The exit code names the first failed check.
typedef unsigned U;
typedef unsigned short W;
typedef unsigned long long U64;
#define API __declspec(dllimport)
typedef struct { U attributes; int created, accessed, modified; U size; char name[260]; } Found;
typedef struct { U attributes; int created, accessed, modified; U size; W name[260]; } FoundW;
API int _findfirst(const char *, Found *);
API int _findnext(int, Found *);
API int _wfindfirst(const W *, FoundW *);
API int _wfindnext(int, FoundW *);
API int _findclose(int);
typedef struct { U drive; W ino, mode; short links, uid, gid, pad; U rdev, unused; U64 size; int accessed, modified, created, end; } Stat;
API int _stati64(const char *, Stat *);
API int _wstati64(const W *, Stat *);
typedef struct { int seconds; W milliseconds; short zone, summer; } Moment;
API void _ftime(Moment *);
API int time(int *);
API char *ctime(const int *);
API int _putenv(const char *);
API char *getenv(const char *);
API int __lconv_init(void);
API int *_errno(void);
API U *__doserrno(void);
API int _mkdir(const char *);
extern API int __mb_cur_max;
extern API char *__pioinfo[];
API __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
static int same(const char *a, const char *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}

void mainCRTStartup(void) {
    static Found f;
    static FoundW w;
    CHECK(1, !__lconv_init() && __mb_cur_max == 1 && __pioinfo[0] && !__pioinfo[0][36]);

    int search = _findfirst("C:\\Windows\\System32\\kernel32.dll", &f);
    CHECK(2, search != -1 && same(f.name, "kernel32.dll") && f.size > 1000 && f.modified > 0 && !(f.attributes & 16));
    CHECK(3, _findnext(search, &f) == -1 && *_errno() == 2 && !_findclose(search));
    search = _wfindfirst(L"C:\\Windows\\System3?", &w);
    CHECK(4, search != -1 && w.attributes & 16 && w.name[0] == 'S' && w.name[8] == 0);
    CHECK(5, _wfindnext(search, &w) == -1 && !_findclose(search));
    CHECK(6, _findfirst("C:\\no such folder\\*", &f) == -1 && *_errno() == 2);

    Stat s;
    CHECK(7, sizeof s == 48 && !_stati64("C:\\Windows\\System32\\kernel32.dll", &s) && s.size > 1000 && s.size >> 32 == 0);
    CHECK(8, (s.mode & 0xf000) == 0x8000 && s.modified > 0);
    const U64 file_size = s.size;
    CHECK(9, !_stati64("C:\\Windows", &s) && (s.mode & 0xf000) == 0x4000 && !s.size);
    CHECK(10, _stati64("C:\\none.txt", &s) == -1 && *_errno() == 2);

    s.size = ~(U64)0;
    CHECK(17, !_wstati64(L"C:\\Windows\\System32\\kernel32.dll", &s) && s.size == file_size);
    CHECK(18, (s.mode & 0xf000) == 0x8000 && s.modified > 0);
    CHECK(19, !_wstati64(L"C:\\Windows", &s) && (s.mode & 0xf000) == 0x4000 && !s.size);
    *_errno() = 0;
    CHECK(20, _wstati64(L"C:\\none.txt", &s) == -1 && *_errno() == 2);

    Moment now;
    _ftime(&now);
    const int t = time(0), first = 86400;
    CHECK(11, t - now.seconds >= 0 && t - now.seconds < 3 && now.milliseconds < 1000);
    const char *text = ctime(&first);
    CHECK(12, text && text[24] == '\n' && !text[25] && text[20] == '1' && text[23] == '0');

    CHECK(13, !_putenv("WXE_PLAYER=one=two") && same(getenv("WXE_PLAYER"), "one=two"));
    CHECK(14, !_putenv("WXE_PLAYER=") && !getenv("WXE_PLAYER") && !_putenv("WXE_PLAYER="));
    CHECK(15, _putenv("WXE_PLAYER") == -1 && *_errno() == 22);
    CHECK(16, _mkdir("C:\\Windows") == -1 && *_errno() == 17 && *__doserrno() == 183);
    ExitProcess(0);
}
