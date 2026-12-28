// SPDX-License-Identifier: MIT
// Binary descriptors must preserve NUL, CRLF and DOS EOF in both WXE ABIs.
#include <stdint.h>
#define CRT __declspec(dllimport)
#define API CRT __stdcall
API __declspec(noreturn) void ExitProcess(uint32_t);
API int DeleteFileW(const uint16_t *);
CRT int _wsopen_s(int *, const uint16_t *, int, int, int);
CRT int _wsopen_dispatch(const uint16_t *, int, int, int, int *, int);
CRT int _read(int, void *, unsigned);
CRT int _write(int, const void *, unsigned);
CRT int64_t _lseeki64(int, int64_t, int);
CRT int _close(int);
CRT int _open(const char *, int, ...);
CRT int _wopen(const uint16_t *, int, ...);
CRT long _lseek(int, long, int);
CRT intptr_t _get_osfhandle(int);
#ifdef _M_X64
CRT int _pipe(int *, unsigned, int);
CRT int _fstat64(int, void *);
CRT void *fopen(const char *, const char *);
CRT size_t fread(void *, size_t, size_t, void *);
CRT int fclose(void *);
CRT char *strrchr(const char *, int);
CRT char *strstr(const char *, const char *);
CRT uint16_t *wcschr(const uint16_t *, uint16_t);
CRT uint16_t *wcsrchr(const uint16_t *, uint16_t);
CRT int _fstat64i32(int, void *);
API uintptr_t LoadLibraryA(const char *);
API void *GetProcAddress(uintptr_t, const char *);
API unsigned GetCurrentProcessId(void);
#endif

void mainCRTStartup(void) {
#ifdef _M_X64
    uintptr_t crt = LoadLibraryA("ucrtbase.dll");
    uintptr_t console = LoadLibraryA("api-ms-win-crt-conio-l1-1-0.dll");
    uintptr_t process = LoadLibraryA("api-ms-win-crt-process-l1-1-0.dll");
    if (!crt || console != crt || process != crt ||
        LoadLibraryA("api-ms-win-crt-conio-l9-9-9.dll") ||
        GetProcAddress(console, "MissingCrtExport")) ExitProcess(10);
    unsigned (*pid)(void) = GetProcAddress(process, "_getpid");
    if (!pid || pid() != GetCurrentProcessId()) ExitProcess(11);
#endif
    const uint16_t *file = L"C:\\wxe-lowio.bin";
    char out[9] = {0};
    int fd = 9;
    if (_wsopen_s(&fd, file, 0x8303, 0x40, 0x180) != 22 || fd != -1) ExitProcess(1);
    if (_wsopen_s(&fd, file, 0x8502, 0x40, 0x180) || fd < 3) ExitProcess(2);
    if (_write(fd, "A\0\r\n\032Z", 6) != 6 || _lseeki64(fd, 0, 0) != 0 ||
        _read(fd, out, sizeof out) != 6 || _read(fd, out, 1) != 0 ||
        out[0] != 'A' || out[1] || out[2] != '\r' || out[3] != '\n' ||
        out[4] != 26 || out[5] != 'Z') ExitProcess(3);
    if (_lseeki64(fd, -1, 2) != 5 || _close(fd)) ExitProcess(4);
    if (_wsopen_dispatch(file, 0x8101, 0x40, 0x181, &fd, 1) != 22 || fd != -1)
        ExitProcess(15);
    if (_wsopen_dispatch(file, 0x8000, 0x40, 0, &fd, 0) || fd < 3 ||
        _get_osfhandle(fd) != fd || _read(fd, out, 1) != 1 || out[0] != 'A' || _close(fd))
        ExitProcess(16);
#ifdef _M_IX86
    if (_read(fd, out, 1) != -1 || _close(-1) != -1 || _get_osfhandle(-1) != -1)
        ExitProcess(5);
#endif
#ifdef _M_X64
    const char *path = "C:\\wxe-lowio.bin";
    if (strrchr(path, 'w') != path + 9 || strstr(path, "low") != path + 7 ||
        wcschr(file, 'w') != file + 3 || wcsrchr(file, 'w') != file + 9) ExitProcess(13);
    void *stream = fopen(path, "rb");
    out[5] = 0;
    if (!stream || fread(out, 1, sizeof out, stream) != 6 ||
        out[5] != 'Z' || fclose(stream)) ExitProcess(14);
#endif
    fd = _open("C:\\wxe-lowio.bin", 0x8000);
#ifdef _M_X64
    uint32_t status[13] = { [12] = 0x12345678 };
    if (_fstat64i32(fd, status) || status[5] != 6 || (status[1] >> 28) != 8 ||
        status[12] != 0x12345678 || _fstat64i32(-1, status) != -1 ||
        _fstat64i32(fd, 0) != -1) ExitProcess(12);
#endif
    if (fd < 3 || _get_osfhandle(fd) != fd || _lseek(fd, -1, 2) != 5 ||
        _read(fd, out, 2) != 1 || out[0] != 'Z' || _close(fd)) ExitProcess(6);
    if (_wopen(file, 0x8501, 0x180) != -1) ExitProcess(7);
    fd = _wopen(file, 0x8201);
    if (fd < 3 || _close(fd)) ExitProcess(8);
#ifdef _M_X64
    // A pipe has a status, too, but no size.
    int ends[2];
    uint32_t state[15] = { [14] = 0x12345678 };
    if (_pipe(ends, 4096, 0x8000)) ExitProcess(20);
    if (_fstat64(ends[0], state) || (state[1] >> 28) != 1 || state[6] || state[14] != 0x12345678) ExitProcess(21);
    if (_fstat64(ends[1], state) || (state[1] >> 28) != 1) ExitProcess(22);
    if (_close(ends[0]) || _close(ends[1])) ExitProcess(23);
    if (_fstat64(-1, state) != -1) ExitProcess(24);
#endif
    ExitProcess(DeleteFileW(file) ? 0 : 9);
}
