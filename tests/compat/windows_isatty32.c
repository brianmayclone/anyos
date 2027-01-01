// SPDX-License-Identifier: MIT
// PE32 MSVCRT. The inherited standard handles may be pipes, so open NUL
// explicitly. The probe's own executable supplies a read-only disk file.
typedef unsigned U;
typedef unsigned short W;
#define I __declspec(dllimport)
I void __stdcall ExitProcess(U);
I U __stdcall GetModuleFileNameW(U, W *, U);
I U __stdcall GetFileType(U);
I int __stdcall CreatePipe(U *, U *, void *, U);
I int _open_osfhandle(int, int);
I int _read(int, void *, U);
I int _write(int, const void *, U);
I int *_errno(void);
I int _isatty(int);
I int _wopen(const W *, int, ...);
I int _get_osfhandle(int);
I int _close(int);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static void check_pipe(void) {
    U handles[2];
    CHECK(CreatePipe(&handles[0], &handles[1], 0, 0));
    int reader = _open_osfhandle(handles[0], 0x8000); // _O_BINARY
    int writer = _open_osfhandle(handles[1], 0x8001); // _O_BINARY | _O_WRONLY
    CHECK(reader > 2 && writer > 2 && reader != writer);
    CHECK(GetFileType(_get_osfhandle(reader)) == 3 && GetFileType(_get_osfhandle(writer)) == 3);
    *_errno() = 0;
    CHECK(!_isatty(reader) && !*_errno());
    CHECK(!_isatty(writer) && !*_errno());
    // Querying either end must leave the pipe usable.
    char byte = 0;
    CHECK(_write(writer, "x", 1) == 1 && !_close(writer));
    CHECK(_read(reader, &byte, 1) == 1 && byte == 'x');
    CHECK(!_close(reader));
}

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
    check_pipe();
    ExitProcess(0);
}
