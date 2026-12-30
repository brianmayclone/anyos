// SPDX-License-Identifier: MIT
// PE32 MSVCRT. The inherited standard handles may be pipes, so open NUL
// explicitly. The probe's own executable supplies a read-only disk file.
typedef unsigned U;
typedef unsigned short W;
#define I __declspec(dllimport)
I void __stdcall ExitProcess(U);
I U __stdcall GetModuleFileNameW(U, W *, U);
I U __stdcall GetFileType(U);
I int *_errno(void);
I int _isatty(int);
I int _wopen(const W *, int, ...);
I int _get_osfhandle(int);
I int _close(int);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

void mainCRTStartup(void) {
    W path[261];
    U n = GetModuleFileNameW(0, path, 261);
    CHECK(n && n < 261);
    int disk = _wopen(path, 0x8000); // _O_RDONLY | _O_BINARY
    CHECK(disk >= 0 && GetFileType(_get_osfhandle(disk)) == 1);
    *_errno() = 0;
    CHECK(!_isatty(disk) && !*_errno());
    CHECK(!_close(disk));
    *_errno() = 0;
    CHECK(!_isatty(disk) && *_errno() == 9); // EBADF after close

    int device = _wopen(L"NUL", 0x8002); // _O_RDWR | _O_BINARY
    CHECK(device >= 0 && GetFileType(_get_osfhandle(device)) == 2);
    *_errno() = 0;
    CHECK(_isatty(device) && !*_errno());
    CHECK(!_close(device));
    *_errno() = 0;
    CHECK(!_isatty(-1) && *_errno() == 9);
    ExitProcess(0);
}
