// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API unsigned GetTempPathW(unsigned, W *);
API unsigned GetTempFileNameW(const W *, const W *, unsigned, W *);
API int SetFileAttributesW(const W *, unsigned);
API int DeleteFileW(const W *);
API __declspec(noreturn) void ExitProcess(unsigned);
__declspec(dllimport) int *_errno(void);
__declspec(dllimport) int _access(const char *, int);
__declspec(dllimport) int _waccess(const W *, int);

void mainCRTStartup(void) {
    W dir[261], file[261];
    unsigned n = GetTempPathW(261, dir);
    if (!n || n >= 261 || !GetTempFileNameW(dir, L"crt", 0, file))
        ExitProcess(1);
    unsigned result = 0;
    if (_waccess(file, 0) || _waccess(file, 6) || _waccess(dir, 4))
        result = 2;
    else if (_waccess(file, 1) != -1 || *_errno() != 22 ||
             _access(0, 0) != -1 || *_errno() != 22)
        result = 3;
    else if (!SetFileAttributesW(file, 1) || _waccess(file, 4) ||
             _waccess(file, 2) != -1 || *_errno() != 13)
        result = 4;
    if (!SetFileAttributesW(file, 128) || !DeleteFileW(file))
        ExitProcess(result ? result : 5);
    if (!result && (_waccess(file, 0) != -1 || *_errno() != 2))
        result = 6;
    ExitProcess(result);
}
