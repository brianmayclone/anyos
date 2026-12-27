// SPDX-License-Identifier: MIT
// SHLWAPI path functions with ANSI strings, on top of the wide ones.
// Shared by PE32 and PE32+.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
#define API_IMPORT
#else
#define API
#define API_IMPORT DISPATCH_IMPORT
#endif
API_IMPORT int API MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
API_IMPORT int API WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
enum { CAP = 260 };

int API PathRemoveFileSpecW(u16 *);
u16 *API PathCombineW(u16 *, const u16 *, const u16 *);
u16 *API PathAddBackslashW(u16 *);
u16 *API PathRemoveBackslashW(u16 *);
void API PathStripPathW(u16 *);
int API PathFileExistsW(const u16 *);
int API PathIsDirectoryW(const u16 *);
int API PathIsRelativeW(const u16 *);
int API PathIsRootW(const u16 *);
int API PathRenameExtensionW(u16 *, const u16 *);
int API PathAddExtensionW(u16 *, const u16 *);
int API PathQuoteSpacesW(u16 *);
int API PathMatchSpecW(const u16 *, const u16 *);

static const u16 *widen(const char *text, u16 *out) {
    return text && MultiByteToWideChar(0, 0, text, -1, out, CAP) ? out : NULL;
}
// Every caller lends a buffer of MAX_PATH bytes.
static int narrow(const u16 *text, char *out) {
    return WideCharToMultiByte(0, 0, text, -1, out, CAP, NULL, NULL) != 0;
}
static u32 length(const char *text) {
    u32 n = 0;
    while (text[n]) ++n;
    return n;
}

DISPATCH_IMPORT u32 API GetLongPathNameW(const u16 *, u16 *, u32);
u32 WIN(GetLongPathNameA, 12) GetLongPathNameA(const char *path, char *out, u32 room) {
    u16 from[CAP], to[CAP];
    if (!widen(path, from)) return SetLastError(87), 0;
    const u32 n = GetLongPathNameW(from, to, CAP);
    if (!n || n >= CAP) return n ? SetLastError(206), 0 : 0; // ERROR_FILENAME_EXCED_RANGE
    const int bytes = WideCharToMultiByte(0, 0, to, -1, NULL, 0, NULL, NULL);
    if (bytes < 1) return 0;
    if (!out || room < (u32)bytes) return (u32)bytes;
    WideCharToMultiByte(0, 0, to, -1, out, (int)room, NULL, NULL);
    return (u32)bytes - 1;
}
int WIN(PathRemoveFileSpecA, 4) PathRemoveFileSpecA(char *path) {
    u16 wide[CAP];
    return widen(path, wide) && PathRemoveFileSpecW(wide) && narrow(wide, path);
}
WIN(PathCombineA, 12) char *PathCombineA(char *out, const char *directory, const char *file) {
    u16 wide[CAP], first[CAP], second[CAP];
    if (!out) return NULL;
    if ((directory && !widen(directory, first)) || (file && !widen(file, second)) ||
        !PathCombineW(wide, directory ? first : NULL, file ? second : NULL) || !narrow(wide, out)) {
        *out = 0;
        return NULL;
    }
    return out;
}
WIN(PathAddBackslashA, 4) char *PathAddBackslashA(char *path) {
    u16 wide[CAP];
    return widen(path, wide) && PathAddBackslashW(wide) && narrow(wide, path) ? path + length(path) : NULL;
}
WIN(PathRemoveBackslashA, 4) char *PathRemoveBackslashA(char *path) {
    u16 wide[CAP];
    if (!widen(path, wide)) return NULL;
    u32 before = length(path);
    PathRemoveBackslashW(wide);
    if (!narrow(wide, path)) return NULL;
    // The end of the text if a backslash went away, else the last character.
    u32 n = length(path);
    return path + (n && n == before ? n - 1 : n);
}
void WIN(PathStripPathA, 4) PathStripPathA(char *path) {
    u16 wide[CAP];
    if (!widen(path, wide)) return;
    PathStripPathW(wide);
    narrow(wide, path);
}
int WIN(PathFileExistsA, 4) PathFileExistsA(const char *path) {
    u16 wide[CAP];
    return widen(path, wide) && PathFileExistsW(wide);
}
int WIN(PathIsDirectoryA, 4) PathIsDirectoryA(const char *path) {
    u16 wide[CAP];
    return widen(path, wide) ? PathIsDirectoryW(wide) : 0;
}
int WIN(PathIsRelativeA, 4) PathIsRelativeA(const char *path) {
    u16 wide[CAP];
    return !widen(path, wide) || PathIsRelativeW(wide);
}
int WIN(PathIsRootA, 4) PathIsRootA(const char *path) {
    u16 wide[CAP];
    return widen(path, wide) && PathIsRootW(wide);
}
int WIN(PathRenameExtensionA, 8) PathRenameExtensionA(char *path, const char *extension) {
    u16 wide[CAP], end[CAP];
    return widen(path, wide) && widen(extension, end) && PathRenameExtensionW(wide, end) && narrow(wide, path);
}
int WIN(PathAddExtensionA, 8) PathAddExtensionA(char *path, const char *extension) {
    u16 wide[CAP], end[CAP];
    return widen(path, wide) && (!extension || widen(extension, end)) &&
           PathAddExtensionW(wide, extension ? end : NULL) && narrow(wide, path);
}
int WIN(PathQuoteSpacesA, 4) PathQuoteSpacesA(char *path) {
    u16 wide[CAP];
    return widen(path, wide) && PathQuoteSpacesW(wide) && narrow(wide, path);
}
int WIN(PathMatchSpecA, 8) PathMatchSpecA(const char *path, const char *pattern) {
    u16 wide[CAP], spec[CAP];
    return widen(path, wide) && widen(pattern, spec) && PathMatchSpecW(wide, spec);
}
#ifdef _M_IX86 // PE32+ has these in system64.c and dos_path.h.
int API PathAppendW(u16 *, const u16 *);
int API PathCanonicalizeW(u16 *, const u16 *);
int WIN(PathAppendA, 8) PathAppendA(char *path, const char *more) {
    u16 whole[CAP], part[CAP];
    return widen(path, whole) && widen(more, part) && PathAppendW(whole, part) && narrow(whole, path);
}
int WIN(PathCanonicalizeA, 8) PathCanonicalizeA(char *out, const char *path) {
    u16 wide[CAP], clean[CAP];
    return out && widen(path, wide) && PathCanonicalizeW(clean, wide) && narrow(clean, out);
}
#endif
