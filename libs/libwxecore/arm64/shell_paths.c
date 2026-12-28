// SPDX-License-Identifier: MIT
// The same DOS string rules apply to native ARM64 and x86 Win32 callers.
#include "../win32/dispatcher.h"
#define EXPORT __declspec(dllexport)
#include "../dos_path.h"
#undef WIN
#define WIN(name, bytes) __attribute__((dllexport))
#include "../path_names.h"

DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

EXPORT int PathCanonicalizeA(char *out, const char *path) {
    u16 input[PATH_CAP], clean[PATH_CAP];
    return out && path && MultiByteToWideChar(0, 0, path, -1, input, PATH_CAP) &&
        PathCanonicalizeW(clean, input) &&
        WideCharToMultiByte(0, 0, clean, -1, out, PATH_CAP, NULL, NULL);
}
