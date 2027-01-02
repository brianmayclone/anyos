// SPDX-License-Identifier: MIT
// PE32 CRT path operations and the mixed-width _stat64i32 record.
#define API __declspec(dllimport) __stdcall
#define CRT __declspec(dllimport)
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
typedef unsigned U;
typedef unsigned short W;
API void ExitProcess(U);
API U GetTempPathA(U, char *);
API U GetTempPathW(U, W *);
API int MultiByteToWideChar(U, U, const char *, int, W *, int);
API U GetTempFileNameA(const char *, const char *, U, char *);
API int RemoveDirectoryW(const W *);
API int DeleteFileA(const char *);
API U GetFileAttributesA(const char *);
API int SetFileAttributesA(const char *, U);
CRT int *_errno(void);
CRT int _wmkdir(const W *);
CRT int rename(const char *, const char *);
CRT int _chmod(const char *, int);
CRT int _wchmod(const W *, int);
CRT int _open(const char *, int, ...);
CRT int _close(int);
CRT int _write(int, const void *, U);
CRT int _read(int, void *, U);
CRT int _fstat64(int, void *);
CRT int _fstat64i32(int, void *);

typedef struct {
    U device;
    W inode, mode;
    short links, uid, gid;
    U raw_device;
    int size;
    long long times[3];
} Stat;
_Static_assert(sizeof(Stat) == 48 && __builtin_offsetof(Stat, size) == 20, "PE32 stat layout");

void mainCRTStartup(void) {
    W wide[261];
    static const W suffix[] = L"crt-\u03a9-2841";
    U n = GetTempPathW(261, wide);
    CHECK(n && n < 240);
    for (U i = 0; i < sizeof suffix / sizeof *suffix; ++i) wide[n + i] = suffix[i];
    CHECK(!_wmkdir(wide));
    CHECK(_wmkdir(wide) == -1 && *_errno() == 17);
    CHECK(RemoveDirectoryW(wide));

    char dir[261], src[261], dst[261];
    n = GetTempPathA(261, dir);
    CHECK(n && n < 261);
    CHECK(GetTempFileNameA(dir, "Src", 0, src));
    CHECK(GetTempFileNameA(dir, "Dst", 0, dst));
    U tag = 0x54455354, got = 0;
    int fd = _open(src, 0x8002);
    CHECK(fd >= 0 && _write(fd, &tag, 4) == 4 && !_close(fd));
    CHECK(rename(src, dst) == -1 && *_errno() == 17);
    fd = _open(dst, 0x8000);
    CHECK(fd >= 0 && _read(fd, &got, 4) == 0 && !_close(fd));
    CHECK(DeleteFileA(dst));
    CHECK(!rename(src, dst) && GetFileAttributesA(src) == ~0u);
    CHECK(_chmod(src, 0400) == -1 && *_errno() == 2);
    CHECK(SetFileAttributesA(dst, 0x22));
    CHECK(!_chmod(dst, 0400) && GetFileAttributesA(dst) == 0x23);
    fd = _open(dst, 0x8000);
    CHECK(fd >= 0);
    long long ref[7];
    struct { Stat record; U guard; } buf;
    buf.guard = tag;
    CHECK(!_fstat64(fd, ref) && ref[3] == 4);
    CHECK(!_fstat64i32(fd, &buf.record) && buf.guard == tag);
    CHECK(buf.record.size == 4 && buf.record.mode == (0x8000 | 0444) && buf.record.links == 1);
    for (U i = 0; i < 3; ++i) CHECK(buf.record.times[i] == ref[i + 4]);
    CHECK(_fstat64i32(fd, 0) == -1 && *_errno() == 22);
    CHECK(_read(fd, &got, 4) == 4 && got == tag && !_close(fd));
    CHECK(_fstat64i32(-1, &buf.record) == -1 && *_errno() == 9);
    CHECK(!_chmod(dst, 0600) && GetFileAttributesA(dst) == 0x22);
    CHECK(MultiByteToWideChar(0, 0, dst, -1, wide, 261) > 0);
    CHECK(!_wchmod(wide, 0400) && GetFileAttributesA(dst) == 0x23);
    CHECK(!_wchmod(wide, 0600) && GetFileAttributesA(dst) == 0x22);
    CHECK(DeleteFileA(dst));
    *_errno() = 0;
    CHECK(_wchmod(wide, 0400) == -1 && *_errno() == 2);
    ExitProcess(0);
}
