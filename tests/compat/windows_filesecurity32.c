// SPDX-License-Identifier: MIT
// Query-only PE32 ownership descriptors, including native lookup failures.
#define API __declspec(dllimport) __stdcall
typedef unsigned U;
API void ExitProcess(U);
API U GetTempPathA(U, char *);
API U GetTempFileNameA(const char *, const char *, U, char *);
API int MultiByteToWideChar(U, U, const char *, int, unsigned short *, int);
API int DeleteFileA(const char *);
API U GetLastError(void);
API int GetFileSecurityA(const char *, U, void *, U, U *);
API int GetFileSecurityW(const unsigned short *, U, void *, U, U *);
API int IsValidSecurityDescriptor(const void *);
API U GetSecurityDescriptorLength(const void *);

static U check(const char *file) {
    U required = 0, sd[14], part[9];
    unsigned short path[261];
    if (!MultiByteToWideChar(0, 0, file, -1, path, 261)) return 2;
    if (GetFileSecurityA(file, 3, 0, 0, &required) ||
        GetLastError() != 122 || required != 52) return 3;
    sd[0] = sd[13] = 123;
    if (GetFileSecurityW(path, 3, sd, 51, &required) ||
        GetLastError() != 122 || required != 52 || sd[0] != 123) return 4;
    if (!GetFileSecurityA(file, 3, sd, 52, &required) || required != 52 ||
        !IsValidSecurityDescriptor(sd) || GetSecurityDescriptorLength(sd) != 52 ||
        sd[0] != 0x80000001 || sd[1] != 20 || sd[2] != 36 || sd[3] || sd[4] ||
        sd[5] != 0x201 || sd[6] != 0x16000000 || sd[7] != 1 ||
        sd[9] != 0x201 || sd[10] != 0x16000000 || sd[11] != 2 || sd[13] != 123)
        return 5;
    for (U kind = 1; kind <= 2; ++kind) {
        if (!GetFileSecurityW(path, kind, part, sizeof(part), &required) ||
            required != sizeof(part) || part[kind] != 20 || part[3-kind] ||
            part[7] != kind || part[8] != sd[4 + 4*kind]) return 6;
    }
    if (GetFileSecurityA(file, 5, sd, sizeof(sd), &required) ||
        GetLastError() != 50 || required != 0) return 7;
    return 0;
}

void mainCRTStartup(void) {
    char dir[261], file[261];
    U n = GetTempPathA(261, dir), required;
    if (!n || n >= 261 || !GetTempFileNameA(dir, "Own", 0, file)) ExitProcess(1);
    U result = check(file);
    if (!DeleteFileA(file)) ExitProcess(8);
    if (GetFileSecurityA(file, 1, 0, 0, &required) || GetLastError() != 2) ExitProcess(9);
    ExitProcess(result);
}
