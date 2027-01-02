// SPDX-License-Identifier: MIT
// Freestanding i386 PE. Exercise TLS before entry, rebased pointers,
// stdcall arguments, an FS-based TEB, heap pointers and service returns.
#include <stdint.h>
typedef uint32_t u32;
#define API __declspec(dllimport) __stdcall
API void Sleep(u32);
API u32 GetConsoleCP(void);
API u32 GetConsoleOutputCP(void);
API u32 GetCurrentThreadId(void);
API u32 GetCurrentProcessId(void);
API u32 GetCurrentDirectoryW(u32, uint16_t *);
API int SetCurrentDirectoryW(const uint16_t *);
API u32 SetFilePointer(u32, int, int *, u32);
API int SetEndOfFile(u32);
API void OutputDebugStringA(const char *);
API void OutputDebugStringW(const uint16_t *);
API int ProcessIdToSessionId(u32, u32 *);
API void SetLastError(u32);
API u32 GetLastError(void);
API int CompareStringW(u32, u32, const uint16_t *, int, const uint16_t *, int);
#include "windows_once.h"
API u32 GetStdHandle(int);
API int WriteFile(u32, const void *, u32, u32 *, void *);
API int GetDiskFreeSpaceA(const char *, uint32_t *, uint32_t *, uint32_t *, uint32_t *);
API int GetDiskFreeSpaceW(const uint16_t *, uint32_t *, uint32_t *, uint32_t *, uint32_t *);
API int GetDiskFreeSpaceExW(const uint16_t *, uint64_t *, uint64_t *, uint64_t *);
API u32 GetDriveTypeW(const uint16_t *);
API u32 GetDriveTypeA(const char *);
API u32 GetTempPathW(u32, uint16_t *);
API u32 GetTempFileNameW(const uint16_t *, const uint16_t *, u32, uint16_t *);
API u32 FindFirstFileExW(const uint16_t *, u32, void *, u32, const void *, u32);
API u32 GetFullPathNameW(const uint16_t *, u32, uint16_t *, uint16_t **);
API u32 GetLongPathNameW(const uint16_t *, uint16_t *, u32);
API int FindNextFileW(u32, void *);
API int FindClose(u32);
API int DeleteFileW(const uint16_t *);
API int ReplaceFileW(const uint16_t *, const uint16_t *, const uint16_t *, u32, const void *, const void *);
API int MoveFileExW(const uint16_t *, const uint16_t *, u32);
API u32 CreateFileW(const uint16_t *, u32, u32, void *, u32, u32, u32);
API int GetFileSizeEx(u32, uint64_t *);
__declspec(dllimport) int __stdio_common_vsscanf(uint64_t, const char *, u32, const char *, void *,
                                               const u32 *);
__declspec(dllimport) int __stdio_common_vswprintf(uint64_t, uint16_t *, u32, const uint16_t *, void *,
                                                  const u32 *);
__declspec(dllimport) int __stdio_common_vsprintf(uint64_t, char *, u32, const char *, void *, const u32 *);
static int test_fixed(void) {
    // i386 passes doubles in two consecutive argument words.
    const u32 words[] = {0, 0x40040000, 0, 0x80000000, 0, 0x4023f000, 1, 0, ~0u, 0x7fefffff};
    uint16_t text[16];
    char small[12];
    if (__stdio_common_vswprintf(2, 0, 0, L"%f", 0, words) != 8 ||
        __stdio_common_vswprintf(2, text, 16, L"%f", 0, words) != 8 ||
        text[0] != '2' || text[1] != '.' || text[2] != '5' || text[7] != '0' || text[8])
        return 0;
    if (__stdio_common_vsprintf(0x20, small, 12, "%.0f", 0, words) != 1 || small[0] != '2' ||
        __stdio_common_vsprintf(0, small, 12, "%.0f", 0, words) != 1 || small[0] != '3' ||
        __stdio_common_vsprintf(0, small, 12, "%+07.2f", 0, words + 2) != 7 ||
        small[0] != '-' || small[1] != '0' || small[4] != '.' || small[6] != '0' || small[7])
        return 0;
    return __stdio_common_vsprintf(0, small, 12, "%#.0f", 0, words + 4) == 3 &&
           small[0] == '1' && small[1] == '0' && small[2] == '.' && !small[3] &&
           __stdio_common_vsprintf(2, 0, 0, "%.1074f", 0, words + 6) == 1076 &&
           __stdio_common_vsprintf(2, 0, 0, "%.0f", 0, words + 8) == 309 &&
           __stdio_common_vsprintf(2, small, 4, "%f", 0, words) == 8 && !small[3];
}

static int test_scan(void) {
    u32 a = 0, b = 0, end = 0;
    int64_t number = 0;
    char tag[5];
    tag[4] = '!';
    u32 args[] = {(u32)&a, (u32)&b, (u32)&number, (u32)tag, (u32)&end};
    if (__stdio_common_vsscanf(0, " 12.34.-5678901234 ab9:!", ~0u, "%2u.%hu.%I64d %3[a-z0-9]%n",
                               0, args) != 4 || a != 12 || b != 34 || number != -5678901234LL ||
        tag[0] != 'a' || tag[2] != '9' || tag[3] || tag[4] != '!' || end != 22)
        return 0;
    static const char raw[] = {'0','x','A','F','F'};
    if (__stdio_common_vsscanf(0, raw, 4, "%i", 0, args) != 1 || a != 175 ||
        __stdio_common_vsscanf(0, "x", 1, "%d", 0, args) || a != 175 ||
        __stdio_common_vsscanf(0, "1", 0, "%d", 0, args) != -1 ||
        __stdio_common_vsscanf(0, "10.5", 4, "%*d.%u", 0, args) != 1 || a != 5)
        return 0;
    u32 secure[] = {(u32)tag, 4, (u32)&a};
    return __stdio_common_vsscanf(1, "abcd", 4, "%s", 0, secure) == 0 && !tag[0] && tag[4] == '!' &&
           __stdio_common_vsscanf(1, "abc:77", 6, "%[^:]:%u", 0, secure) == 2 && a == 77 &&
           tag[0] == 'a' && tag[2] == 'c' && !tag[3] && tag[4] == '!' &&
           __stdio_common_vsscanf(1, "abc", 3, "%[ab", 0, secure) == -1;
}

__declspec(dllimport) int __stdio_common_vsprintf_s(uint64_t, char *, u32, const char *, void *, const u32 *);
__declspec(dllimport) int __stdio_common_vsnprintf_s(uint64_t, char *, u32, u32, const char *, void *,
                                                     const u32 *);
__declspec(dllimport) int __stdio_common_vswprintf_s(uint64_t, uint16_t *, u32, const uint16_t *, void *,
                                                     const u32 *);
API u32 FindResourceW(u32, const uint16_t *, const uint16_t *);
API u32 FindResourceA(u32, const char *, const char *);
API u32 SizeofResource(u32, u32);
API u32 LoadResource(u32, u32);
API const uint16_t *LockResource(u32);
API u32 CoCreateGuid(void *);
API void *CoTaskMemAlloc(u32);
API void CoTaskMemFree(void *);
#include "windows_folders.h"
API int StringFromGUID2(const void *, uint16_t *, int);
API u32 StringFromCLSID(const void *, uint16_t **);
API u32 IIDFromString(const uint16_t *, unsigned char *);
API u32 StringFromIID(const void *, uint16_t **);
API int GdiplusStartup(u32 *, u32 *, void *);
API void GdiplusShutdown(u32);
API int GdipCreateBitmapFromScan0(int, int, int, int, u32 *, u32 *);
API int GdipCreateFromHDC(u32, u32 *);
API int GdipCreateSolidFill(u32, u32 *);
API int GdipDeleteBrush(u32);
API int GdipGetImageGraphicsContext(u32, u32 *);
API int GdipFillRectangleI(u32, u32, int, int, int, int);
API int GdipBitmapGetPixel(u32, int, int, u32 *);
API int GdipCloneImage(u32, u32 *);
API int GdipDrawImageRectI(u32, u32, int, int, int, int);
API int GdipDisposeImage(u32);
API int GdipDeleteGraphics(u32);
API u32 GetModuleHandleA(const char *);
API int SendMessageW(u32, u32, u32, u32);
API u32 LoadCursorW(u32, const uint16_t *);
API u32 SetCursor(u32);
API u32 GetCursor(void);
API u32 LoadIconW(u32, const uint16_t *);
API u32 LoadIconA(u32, const char *);
API u32 LoadImageW(u32, const uint16_t *, u32, int, int, u32);
API u32 CopyIcon(u32);
API int DestroyIcon(u32);
API int GetSystemMetrics(int);
API u32 GetWindowLongW(u32, int);
API u32 GetWindowLongA(u32, int);
API int IsDialogMessageW(u32, const u32 *);
API int IsDialogMessageA(u32, const u32 *);
API u32 GetNextDlgTabItem(u32, u32, int);
API u32 SetFocus(u32);
API u32 SetWindowLongW(u32, int, u32);
API u32 SetWindowLongA(u32, int, u32);
API int InvalidateRect(u32, const int *, int);
API int UpdateWindow(u32);
API int RedrawWindow(u32, const int *, u32, u32);
API int PeekMessageW(u32 *, u32, u32, u32, u32);
API int PostMessageW(u32, u32, u32, u32);
API int GdipCreateBitmapFromHICON(u32, u32 *);
#include "windows_stream.h"
API int GdipLoadImageFromStream(MemoryStream *, u32 *);
API int GdipCreateBitmapFromStream(MemoryStream *, u32 *);
static int png_test(void) {
    u32 item = FindResourceW(0, (const uint16_t *)306, (const uint16_t *)3);
    u32 n = SizeofResource(0, item), image, argb;
    const void *png = LockResource(LoadResource(0, item));
    MemoryStream *stream;
    uint64_t pos;
    if (!png || !n || CreateStreamOnHGlobal(0, 1, &stream) || stream->v->write(stream, png, n, 0) ||
        GdipLoadImageFromStream(stream, &image) || stream->v->seek(stream, 0, 1, &pos) || pos != n ||
        GdipBitmapGetPixel(image, 0, 0, &argb) || argb != 0x80403020 ||
        GdipBitmapGetPixel(image, 1, 1, &argb) || argb != 0xff123456 || GdipDisposeImage(image))
        return 0;
    // Break the IHDR CRC, then truncate the stream.
    if (stream->v->seek(stream, 29, 0, 0) || stream->v->write(stream, "oops", 4, 0) ||
        GdipCreateBitmapFromStream(stream, &image) != 13 || image || stream->v->set_size(stream, 7) ||
        GdipLoadImageFromStream(stream, &image) != 13 || image || stream->v->release(stream))
        return 0;
    u32 icon = LoadImageW(GetModuleHandleA(0), L"PNGICON", 1, 32, 32, 0);
    return icon && !GdipCreateBitmapFromHICON(icon, &image) && DestroyIcon(icon) &&
           !GdipBitmapGetPixel(image, 0, 0, &argb) && argb == 0x80403020 &&
           !GdipBitmapGetPixel(image, 31, 31, &argb) && argb == 0xff123456 && !GdipDisposeImage(image);
}
static int icon_test(void) {
    u32 module = GetModuleHandleA(0), icon = LoadIconW(module, L"APPICON");
    if (!icon || LoadIconA(module, "APPICON") != icon || LoadIconW(module, L"ABSENT") ||
        LoadIconW(module, (const uint16_t *)303) || LoadIconW(module, (const uint16_t *)304) ||
        LoadImageW(module, L"APPICON", 1, -1, 1, 0))
        return 0;
    u32 copy = CopyIcon(icon), image, argb;
    int x = GetSystemMetrics(11) - 1, y = GetSystemMetrics(12) - 1;
    if (!copy || copy == icon || GdipCreateBitmapFromHICON(copy, &image) || !DestroyIcon(copy) ||
        CopyIcon(copy) || DestroyIcon(copy) || GdipBitmapGetPixel(image, 0, 0, &argb) ||
        argb != 0x80403020 || GdipBitmapGetPixel(image, x, y, &argb) || argb != 0xff123456 ||
        GdipBitmapGetPixel(image, x + 1, y, &argb) != 2 || GdipDisposeImage(image))
        return 0;
    u32 small = LoadImageW(module, L"APPICON", 1, 1, 1, 0);
    return small && small != icon && !GdipCreateBitmapFromHICON(small, &image) &&
           DestroyIcon(small) && !GdipBitmapGetPixel(image, 0, 0, &argb) && argb == 0x00123456 &&
           !GdipDisposeImage(image) && DestroyIcon(icon) && LoadIconW(module, L"APPICON") == icon;
}
API u32 LoadLibraryExA(const char *, u32, u32);
API void *GetProcAddress(u32, const char *);
#include "windows_gdip_hooks.h"
static int graphics_test(void) {
    if (!test_gdip_hooks())
        return 0;
    u32 t, other, in[4] = {1}, brush, image, copy, context, argb;
    u32 pixels[4] = {0, 0, 0xff0000ff, 0};
    if (GdipCreateSolidFill(0, &brush) != 18 || GdiplusStartup(&t, in, 0) || GdiplusStartup(&other, in, 0) ||
        !t || !other || t == other)
        return 0;
    GdiplusShutdown(other);
    if (!icon_test() || !png_test())
        return 0;
    if (GdipCreateBitmapFromScan0(2, 2, 8, 0x26200a, pixels, &image) ||
        GdipGetImageGraphicsContext(image, &context) || GdipCreateSolidFill(0x80ff0000, &brush) ||
        GdipFillRectangleI(context, brush, -1, 0, 2, 2) || pixels[0] != 0x80ff0000 || pixels[1] ||
        pixels[2] != 0xff80007f || pixels[3] || GdipCloneImage(image, &copy) ||
        GdipDrawImageRectI(context, copy, 1, 0, 2, 2) || pixels[3] != pixels[2] ||
        GdipBitmapGetPixel(copy, 1, 1, &argb) || argb || GdipDisposeImage(image) != 4 ||
        GdipDeleteGraphics(context) || GdipDeleteBrush(brush) || GdipDisposeImage(copy) ||
        GdipDisposeImage(image))
        return 0;
    u32 rgb = 0x000000ff;
    if (GdipCreateBitmapFromScan0(1, 1, 4, 0x22009, &rgb, &image) ||
        GdipCloneImage(image, &copy) || GdipBitmapGetPixel(copy, 0, 0, &argb) ||
        argb != 0xff0000ff || rgb != 255 || GdipGetImageGraphicsContext(image, &context) ||
        GdipCreateSolidFill(0x80ff0000, &brush) || GdipFillRectangleI(context, brush, 0, 0, 1, 1) ||
        GdipBitmapGetPixel(image, 0, 0, &argb) || argb != 0xff80007f ||
        GdipDeleteGraphics(context) || GdipDeleteBrush(brush) ||
        GdipDisposeImage(copy) || GdipDisposeImage(image))
        return 0;
    GdiplusShutdown(t);
    return GdipCreateSolidFill(0, &brush) == 18;
}
static int resource_test(void) {
    if (!graphics_test())
        return 0;
    u32 item = FindResourceW(0, L"PROBE", (const uint16_t *)10);
    if (!item || FindResourceA(0, "PROBE", "#10") != item || SizeofResource(0, item) != 4 ||
        FindResourceW(0, L"pRoBe", (const uint16_t *)10) != item || FindResourceA(0, "probe", "#10") != item ||
        FindResourceA(0, "UNKNOWN", "#10") || SizeofResource(0, 0xdeadbeef))
        return 0;
    const uint16_t *data = LockResource(LoadResource(0, item));
    if (!data || data[0] != 0x1234 || data[1] != 0x5678)
        return 0;
    u32 (__stdcall *lookup)(u32, const uint16_t *, const uint16_t *, uint16_t) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "FindResourceExW");
    const uint16_t *type = (const uint16_t *)10;
    if (!lookup || lookup(0, type, L"PROBE", 0) != item ||
        lookup(0, type, L"TOKEN", 0x411) || GetLastError() != 1815) return 0;
    for (unsigned lang = 0x407; lang <= 0x409; lang += 2) {
        u32 localized = lookup(0, type, L"token", lang);
        const uint16_t *value = LockResource(LoadResource(0, localized));
        if (!value || SizeofResource(0, localized) != 2 || *value != lang) return 0;
    }
    unsigned char *guid = CoTaskMemAlloc(16);
    uint16_t text[39];
    if (!guid || CoCreateGuid(guid) || (guid[7] >> 4) != 4 || (guid[8] >> 6) != 2 ||
        StringFromGUID2(guid, text, 39) != 39 || text[0] != '{' || text[37] != '}' || text[38])
        return 0;
    uint16_t *clsid = 0, *iid = 0;
    if (StringFromCLSID(guid, &clsid) || StringFromIID(guid, &iid) || !clsid || !iid || clsid == iid)
        return 0;
    for (unsigned i = 0; i < 39; i++)
        if (clsid[i] != text[i] || iid[i] != text[i])
            return 0;
    CoTaskMemFree(clsid);
    unsigned char parsed[16];
    if (IIDFromString(iid, parsed))
        return 0;
    for (unsigned i = 0; i < 16; ++i)
        if (parsed[i] != guid[i]) return 0;
    if (IIDFromString(L"Microsoft.XMLDOM", parsed) != 0x800401f4 ||
        IIDFromString(iid, NULL) != 0x80070057 || IIDFromString(NULL, parsed))
        return 0;
    for (unsigned i = 0; i < 16; ++i)
        if (parsed[i]) return 0;
    CoTaskMemFree(iid);
    CoTaskMemFree(guid);
    return 1;
}
API int ReadFile(u32, void *, u32, u32 *, void *);
API u32 GetFileType(u32);
API int PeekNamedPipe(u32, void *, u32, u32 *, u32 *, u32 *);
API int CreatePipe(u32 *, u32 *, const u32 *, u32);
API int SetHandleInformation(u32, u32, u32);
API int GetHandleInformation(u32, u32 *);
API int DuplicateHandle(u32, u32, u32, u32 *, u32, int, u32);
API int WSAStartup(uint16_t, void *);
API int WSACleanup(void);
API void WSASetLastError(int);
API int WSAGetLastError(void);
API u32 RtlUnwind(void *, void *, void *, u32);
API int LCIDToLocaleName(u32, uint16_t *, int, u32);
API u32 LocaleNameToLCID(const uint16_t *, u32);
API void RaiseException(u32, u32, u32, const u32 *);
API void FreeLibraryAndExitThread(u32, u32);
API int SetDefaultDllDirectories(u32);
API int SetProcessMitigationPolicy(u32, const u32 *, u32);
API int GetProcessMitigationPolicy(u32, u32, u32 *, u32);
API long RegCreateKeyExW(u32, const uint16_t *, u32, void *, u32, u32, void *, u32 *, u32 *);
API long RegSetValueExW(u32, const uint16_t *, u32, u32, const void *, u32);
API long RegQueryValueExW(u32, const uint16_t *, u32 *, u32 *, void *, u32 *);
API long RegGetValueW(u32, const uint16_t *, const uint16_t *, u32, u32 *, void *, u32 *);
API long RegGetValueA(u32, const char *, const char *, u32, u32 *, void *, u32 *);
API long RegQueryValueExA(u32, const char *, u32 *, u32 *, void *, u32 *);
API long RegDeleteValueA(u32, const char *);
API long RegEnumValueA(u32, u32, char *, u32 *, u32 *, u32 *, void *, u32 *);
API long RegOpenKeyExW(u32, const uint16_t *, u32, u32, u32 *);
API long RegCloseKey(u32);
#include "windows_services.h"
#include "windows_regdelete.h"
#include "windows_regstrings.h"
API long RegDeleteValueW(u32, const uint16_t *);
static const uint16_t *regpath = L"software\\wxe test\\mixedabi";
static int registry_prepare(void) {
    u32 key, disposition = 0, n = 2, v = 0, t = 0, data = 0x10203040;
    if (RegCreateKeyExW(0x80000001, regpath, 0, 0, 0, 7, 0, &key, &disposition) ||
        (disposition != 1 && disposition != 2))
        return 60;
    u32 transient, child;
    if (RegCreateKeyExW(key, L"Session", 0, 0, 1, 7, 0, &transient, &disposition) ||
        (disposition != 1 && disposition != 2))
        return 121;
    if (RegSetValueExW(transient, L"Nonce", 0, 4, &data, 4) ||
        RegCreateKeyExW(transient, L"Persistent", 0, 0, 0, 7, 0, &child, 0) != 1021 ||
        RegCloseKey(transient))
        return 122;
    if (RegCreateKeyExW(key, L"session", 0, 0, 0, 1, 0, &transient, &disposition) ||
        disposition != 2 || RegDeleteValueW(transient, L"Nonce") != 5 || RegCloseKey(transient))
        return 123;
    if (RegSetValueExW(key, L"Number", 0, 4, &data, 4))
        return 61;
    unsigned char ansi[5] = {99};
    u32 count = 1;
    if (RegSetValueExW(key, L"Preis", 0, 1, L"3€", 6) ||
        RegGetValueA(key, 0, "preis", 0x20000002, &t, ansi, &count) != 234 || ansi[0] || count != 3 ||
        RegQueryValueExA(key, "PREIS", 0, &t, ansi, &count) || ansi[0] != '3' || ansi[1] != 0x80 ||
        ansi[2] || RegDeleteValueA(key, "Preis"))
        return 61;
    char name[64];
    count = sizeof(name);
    if (RegEnumValueA(key, 0, name, &count, 0, &t, 0, 0) || !count || name[count])
        return 61;
    if (RegQueryValueExW(key, L"number", 0, &t, &v, &n) != 234 || n != 4 || t != 4 || v)
        return 62;
    if (RegQueryValueExW(key, L"Number", 0, 0, &v, &n) || v != data || RegCloseKey(key) ||
        RegCloseKey(key) != 6)
        return 63;
    if (RegOpenKeyExW(0x80000001, regpath, 0, 1, &key) || RegSetValueExW(key, 0, 0, 4, &data, 4) != 5 ||
        RegDeleteValueW(key, L"Number") != 5 || RegCloseKey(key))
        return 64;
    if (RegOpenKeyExW(0x80000001, L"Missing\\Key", 0, 1, &key) != 2)
        return 65;
    return 0;
}
static int registry_session_reply(void) {
    uint16_t text[3];
    u32 bytes = sizeof(text), key;
    if (RegOpenKeyExW(0x80000001, L"Software\\WXE Test\\MixedABI\\Session", 0, 3, &key) ||
        RegGetValueW(key, 0, L"Response", 2, 0, text, &bytes) || bytes != 6 ||
        text[0] != 'O' || text[1] != 'K' || text[2] ||
        RegDeleteValueW(key, L"Response") || RegDeleteValueW(key, L"Nonce") || RegCloseKey(key))
        return 0;
    return 1;
}
static int registry_reply(void) {
    uint16_t text[3];
    u32 bytes = sizeof(text);
    return !RegGetValueW(0x80000001, regpath, L"REPLY", 2, 0, text, &bytes) && bytes == 6 && text[0] == 'O' &&
           text[1] == 'K' && !text[2];
}
API u32 GetProcessHeap(void);
API void *HeapAlloc(u32, u32, u32);
API int HeapFree(u32, u32, void *);
API char *GetCommandLineA(void);
#include "windows_memory_status.h"
#include "windows_shlwapi.h"
#include "windows_parameters.h"
API u32 NetGetJoinInformation(const uint16_t *, uint16_t **, u32 *);
API u32 NetApiBufferFree(void *);
#include "windows_atoms.h"
#include "windows_ime.h"
#include "windows_crt_exit.h"
API int IsWow64Process(u32, int *);
API int IsProcessorFeaturePresent(u32);
API u32 TlsAlloc(void);
API void *TlsGetValue(u32);
API int TlsSetValue(u32, void *);
API int TlsFree(u32);
API uint16_t *GetEnvironmentStringsW(void);
API u32 GetEnvironmentVariableW(const uint16_t *, uint16_t *, u32);
API int SetEnvironmentVariableW(const uint16_t *, const uint16_t *);
API u32 ExpandEnvironmentStringsW(const uint16_t *, uint16_t *, u32);
API int FreeEnvironmentStringsW(uint16_t *);
API uint64_t VerSetConditionMask(uint64_t, u32, unsigned char);
API int VerifyVersionInfoW(const u32 *, u32, uint64_t);
API int CreateProcessW(const uint16_t *, uint16_t *, void *, void *, int, u32, void *, const uint16_t *,
                       u32 *, u32 *);
API u32 WaitForSingleObject(u32, u32);
API int GetExitCodeProcess(u32, u32 *);
API int CloseHandle(u32);
#include "windows_cabinet.h"
#include "windows_shell.h"
API int GetThreadTimes(u32, uint64_t *, uint64_t *, uint64_t *, uint64_t *);
API int GetProcessTimes(u32, uint64_t *, uint64_t *, uint64_t *, uint64_t *);
API int MultiByteToWideChar(u32, u32, const char *, int, uint16_t *, int);
API int WideCharToMultiByte(u32, u32, const uint16_t *, int, char *, int, const char *, int *);
API void *LocalFree(void *);
API uint16_t **CommandLineToArgvW(const uint16_t *, int *);
typedef int(__stdcall *DialogProc)(u32, u32, u32, u32);
API int DialogBoxParamW(u32, const uint16_t *, u32, DialogProc, u32);
API u32 CreateDialogParamW(u32, const uint16_t *, u32, DialogProc, u32);
API int DestroyWindow(u32);
API int EndDialog(u32, int);
API u32 GetDlgItem(u32, int);
API int GetDlgCtrlID(u32);
API int SetDlgItemTextW(u32, int, const uint16_t *);
API int GetDlgItemTextW(u32, int, uint16_t *, int);
API int EnableWindow(u32, int);
API int IsWindowEnabled(u32);
API int CheckDlgButton(u32, int, u32);
API u32 IsDlgButtonChecked(u32, int);
API int SendDlgItemMessageW(u32, int, u32, u32, u32);
API int MessageBoxW(void *, const uint16_t *, const uint16_t *, u32);
API int MulDiv(int, int, int);
API u32 GetDC(u32);
API u32 BeginPaint(u32, u32 *);
API int EndPaint(u32, const u32 *);
API int BringWindowToTop(u32);
API int SetForegroundWindow(u32);
API int ShowWindow(u32, int);
API int GetPhysicallyInstalledSystemMemory(uint64_t *);
API int ReleaseDC(u32, u32);
API int GetDeviceCaps(u32, int);
API int SetProcessDPIAware(void);
API int IsProcessDPIAware(void);
API u32 GetDpiForSystem(void);
API int SetEnvironmentVariableW(const uint16_t *, const uint16_t *);
#include "windows_events.h"
#define CRT __declspec(dllimport)
CRT int _configure_narrow_argv(int);
CRT int _configure_wide_argv(int);
CRT int *__p___argc(void);
CRT char ***__p___argv(void);
CRT uint16_t ***__p___wargv(void);
CRT int _controlfp_s(u32 *, u32, u32);
CRT int __fpe_flt_rounds(void);
CRT int __initialize_lconv_for_unsigned_char(void);
static volatile u32 index = 0xffffffff;
static const u32 value = 0x3278;
static u32 loaded;
static volatile u32 thread_detach, thread_cleanup;
static u32 *tls(void) {
    u32 **slots;
    __asm__ volatile("movl %%fs:0x2c,%0" : "=r"(slots));
    return slots[index];
}
static void __stdcall attach(u32 base, u32 why, void *reserved) {
    (void)reserved;
    if (why == 2 && base == loaded && !tls()[1] && tls()[0] == value)
        tls()[1] = 91;
    if (why == 3 && base == loaded && tls()[1] == 92)
        thread_detach++;
    if (why == 1 && index == 0 && tls()[0] == value && !tls()[1]) {
        loaded = base;
        tls()[1] = 77;
    }
}
typedef void(__stdcall *Callback)(u32, u32, void *);
static const Callback callbacks[] = {attach, 0};
const struct {
    const u32 *start, *end;
    volatile u32 *index;
    const Callback *callbacks;
    u32 zero_fill, flags;
} _tls_used = {&value, &value + 1, &index, callbacks, sizeof(u32), 0};

API u32 CreateSolidBrush(u32);
API u32 CreateFontA(int, int, int, int, int, u32, u32, u32, u32, u32, u32, u32, u32, const char *);
API u32 CreateFontW(int, int, int, int, int, u32, u32, u32, u32, u32, u32, u32, u32, const uint16_t *);
API u32 CreateFontIndirectW(const void *);
API u32 CreateFontIndirectA(const void *);
API int GetObjectA(u32, int, void *);
API int GetObjectW(u32, int, void *);
API int DeleteObject(u32);
API u32 FormatMessageA(u32, const void *, u32, u32, void *, u32, const u32 *);
API u32 FormatMessageW(u32, const void *, u32, u32, void *, u32, const u32 *);
#include "windows_format_message.h"
#include "windows_attribute_errors.h"
API u32 GetStockObject(u32);
API u32 CreatePen(int, int, u32);
API int Rectangle(u32, int, int, int, int);
API u32 SelectObject(u32, u32);
API u32 GetCurrentObject(u32, u32);
API u32 SetTextColor(u32, u32);
API u32 SetBkColor(u32, u32);
API u32 SetDCPenColor(u32, u32);
API u32 SetDCBrushColor(u32, u32);
API int GetTextMetricsW(u32, void *);
API int GetTextExtentPoint32W(u32, const uint16_t *, int, int *);
static int dc_objects(void) {
    u32 a = GetDC(0), b = GetDC(0);
    u32 font = CreateFontW(-20, 9, 0, 0, 700, 1, 0, 0, 1, 0, 0, 0, 0, L"Mono");
    u32 old = SelectObject(a, font), brush = CreateSolidBrush(0xff0011);
    u32 metric[16] = {0};
    metric[15] = 123;
    // Without a window, texts have the sizes that the host of a window measures.
    int size[2] = {0}, small[2] = {0};
    if (!a || !b || a == b || !font || !old || !brush || old != GetStockObject(13) ||
        GetCurrentObject(b, 6) != old || GetCurrentObject(a, 6) != font || DeleteObject(font) ||
        SelectObject(a, brush) != GetStockObject(0) || DeleteObject(brush) || !GetTextMetricsW(a, metric) ||
        // Negative LOGFONT height specifies the em. Inter adds four pixels of internal leading.
        metric[15] != 123 || metric[0] != 24 || metric[1] != 19 || metric[2] != 5 || metric[3] != 4 || metric[5] != 9 ||
        metric[7] != 700 || !GetTextExtentPoint32W(a, L"abc", 3, size) || size[0] < 24 || size[0] > 45 || size[1] != 24 ||
        !GetTextExtentPoint32W(b, L"abc", 3, small) || small[0] >= size[0] || small[0] < 18 || small[1] != 16 ||
        GetTextExtentPoint32W(a, 0, 1, size) || GetTextMetricsW(a, 0) || SetTextColor(a, 0x1234) ||
        SetTextColor(a, 0) != 0x1234 || SetTextColor(b, 1) || SetBkColor(a, 0) != 0xffffff ||
        SetDCBrushColor(a, 1) != 0xffffff || SetDCPenColor(a, 1))
        return 0;
    if (SelectObject(a, old) != font || !DeleteObject(font) || SelectObject(b, font) || !ReleaseDC(0, a) ||
        !DeleteObject(brush) || !ReleaseDC(0, b))
        return 0;
    b = GetDC(0);
    return b && b != a && !ReleaseDC(0, a) && !GetTextMetricsW(a, metric) &&
           SelectObject(b, GetStockObject(18)) == GetStockObject(0) && GetObjectW(old, 0, 0) == 92 &&
           GetObjectA(GetStockObject(0), 0, 0) == 12 && ReleaseDC(0, b);
}
static int font_objects(void) {
    u32 wide[24] = {0}, ansi[16] = {0};
    u32 h = CreateFontW(-17, 8, 900, 450, 700, 1, 0, 1, 128, 4, 5, 6, 34, L"A\x65e5");
    wide[23] = ansi[15] = 123;
    if (!h || GetObjectW(h, 0, 0) != 92 || GetObjectA(h, 0, 0) != 60 ||
        GetObjectW(h, 91, wide) || GetLastError() != 122 || wide[0] ||
        GetObjectW(h, sizeof(wide), wide) != 92 || (int)wide[0] != -17 || wide[1] != 8 ||
        wide[2] != 900 || wide[3] != 450 || wide[4] != 700 || wide[5] != 0x80010001 ||
        wide[6] != 0x22060504 || wide[7] != 0x65e50041 || wide[8] || wide[23] != 123 ||
        !DeleteObject(h))
        return 0;
    u32 copy = CreateFontIndirectW(wide);
    wide[7] = 0;
    if (!copy || h == copy || DeleteObject(h) || GetObjectW(h, 92, wide) ||
        GetObjectW(copy, 92, wide) != 92 || wide[7] != 0x65e50041 || !DeleteObject(copy))
        return 0;
    h = CreateFontA(12, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, "A\x80"); // code page 1252
    if (!h || GetObjectA(h, sizeof(ansi), ansi) != 60 || ansi[7] != 0x8041 || ansi[15] != 123 ||
        !DeleteObject(h))
        return 0;
    h = CreateFontIndirectA(ansi);
    if (!h || GetObjectW(h, 92, wide) != 92 || wide[7] != 0x20ac0041 || !DeleteObject(h))
        return 0;
    h = CreateFontW(12, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, L"012345678901234567890123456789\x20ac");
    if (!h || GetObjectA(h, 60, ansi) != 60 || ansi[14] != 0x803938 || !DeleteObject(h))
        return 0;
    h = CreateFontW(0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, L"012345678901234567890123456789012");
    return h && GetObjectW(h, 92, wide) == 92 && wide[22] == '0' && DeleteObject(h) &&
           !CreateFontIndirectW(0) && GetLastError() == 87;
}
static int resource_objects(void) {
    if (!font_objects() || !dc_objects())
        return 0;
    u32 brush = CreateSolidBrush(0xa04523), object[4] = {1, 0, 1, 0x1234};
    if (!brush || GetObjectA(brush, 0, 0) != 12 || GetObjectW(brush, 11, object) ||
        GetLastError() != 122 || GetObjectW(brush, 12, object) != 12 || object[0] ||
        object[1] != 0xa04523 || object[2] || object[3] != 0x1234 || !DeleteObject(brush) ||
        DeleteObject(brush) || GetObjectA(brush, 0, 0))
        return 0;
    u32 next = CreateSolidBrush(0);
    if (!next || next == brush || DeleteObject(brush) || !DeleteObject(next))
        return 0;
    return test_format_message(loaded);
}
API u32 RoInitialize(u32);
API void RoUninitialize(void);
API u32 RoActivateInstance(u32, u32 *);
API u32 RoGetActivationFactory(u32, const void *, u32 *);
API u32 WindowsCreateString(const uint16_t *, u32, u32 *);
API u32 WindowsCreateStringReference(const uint16_t *, u32, u32 *, u32 *);
API u32 WindowsDeleteString(u32);
API u32 WindowsDuplicateString(u32, u32 *);
API const uint16_t *WindowsGetStringRawBuffer(u32, u32 *);
API u32 WindowsStringHasEmbeddedNull(u32, int *);
API u32 WindowsConcatString(u32, u32, u32 *);
API u32 WindowsCompareStringOrdinal(u32, u32, int *);
API u32 WindowsGetStringLen(u32);

typedef int(__stdcall *PackageNames)(const uint16_t *, u32 *, uint16_t **, u32 *, uint16_t *);
typedef int(__stdcall *PackageIdentity)(u32 *, uint16_t *);
typedef u32(__stdcall *ObjectMethod)(u32, void *);
typedef u32(__stdcall *FindFamily)(u32, u32, u32 *);
typedef u32(__stdcall *ReleaseObject)(u32);
#define PKG_CALL(obj, slot, kind) ((kind)(*(u32 **)(obj))[slot])
static int test_system_file_version(const u32 *profile) {
    u32 (__stdcall *directory)(uint16_t *, u32) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetSystemDirectoryW");
    u32 mod = GetModuleHandleA("version.dll");
    u32 (__stdcall *size)(const uint16_t *, u32 *) = GetProcAddress(mod, "GetFileVersionInfoSizeW");
    int (__stdcall *load)(const uint16_t *, u32, u32, void *) = GetProcAddress(mod, "GetFileVersionInfoW");
    int (__stdcall *query)(const void *, const uint16_t *, u32 **, u32 *) = GetProcAddress(mod, "VerQueryValueW");
    uint16_t path[260];
    static const uint16_t suffix[] = L"\\kernel32.dll";
    u32 n = directory ? directory(path, 260) : 0;
    if (!n || n > 260 - sizeof suffix / 2 || !size || !load || !query) return 0;
    for (u32 i = 0; i < sizeof suffix / 2; ++i) path[n+i] = suffix[i];
    u32 block[512], *fixed = NULL, bytes = size(path, NULL);
    // Up to 22H2, later versions of Windows 10 keep the system files of 2004.
    u32 files = profile[3] > 19041 && profile[3] <= 19045 ? 19041 : profile[3];
    return bytes && bytes <= sizeof block && load(path, 0, bytes, block) &&
           query(block, L"\\", &fixed, &n) && fixed && n == 52 &&
           fixed[0] == 0xfeef04bd && fixed[2] == (profile[1] << 16 | profile[2]) &&
           fixed[3] >> 16 == files && fixed[9] == 2;
}
static int test_stage_options(void) {
    static const uint16_t name[] = L"Windows.Management.Deployment.StagePackageOptions";
    static const u32 factory_id[] = {0x35, 0, 0xc0, 0x46000000};
    typedef u32(__stdcall *SetFlag)(u32, unsigned char);
    typedef u32(__stdcall *SetNumber)(u32, u32);
    u32 cls, factory, first, second, mode = ~0u;
    unsigned char flag[2] = {2, 73};
    if (WindowsCreateString(name, sizeof name / 2 - 1, &cls) ||
        RoGetActivationFactory(cls, factory_id, &factory) ||
        PKG_CALL(factory, 6, ObjectMethod)(factory, &first) ||
        PKG_CALL(factory, 2, ReleaseObject)(factory) || RoActivateInstance(cls, &second) ||
        WindowsDeleteString(cls) || PKG_CALL(first, 15, SetNumber)(first, 2) ||
        PKG_CALL(first, 14, ObjectMethod)(first, &mode) || mode != 2 ||
        PKG_CALL(first, 19, SetFlag)(first, 1) ||
        PKG_CALL(first, 18, ObjectMethod)(first, flag) || flag[0] != 1 || flag[1] != 73 ||
        PKG_CALL(second, 18, ObjectMethod)(second, flag) || flag[0] ||
        PKG_CALL(first, 27, SetFlag)(first, 1) != 0x80004001 ||
        PKG_CALL(first, 26, ObjectMethod)(first, flag) || flag[0] ||
        PKG_CALL(first, 2, ReleaseObject)(first) || PKG_CALL(second, 2, ReleaseObject)(second))
        return 0;
    return 1;
}
static int test_local_uri(void) {
    static const u32 iid[] = {0x44a9796f, 0x4fdf723e, 0x3e0318a2, 0x84c0b075};
    static const uint16_t name[] = L"Windows.Foundation.Uri";
    static const uint16_t path[] = L"C:\\folder a\\local.msix";
    static const uint16_t canonical[] = L"file:///C:/folder%20a/local.msix";
    u32 cls, factory, input, uri, absolute, raw, ext, n;
    if (WindowsCreateString(name, sizeof name / 2 - 1, &cls) ||
        RoGetActivationFactory(cls, iid, &factory) || WindowsDeleteString(cls) ||
        WindowsCreateString(path, sizeof path / 2 - 1, &input) ||
        PKG_CALL(factory, 6, FindFamily)(factory, input, &uri) || WindowsDeleteString(input) ||
        PKG_CALL(factory, 2, ReleaseObject)(factory) ||
        PKG_CALL(uri, 6, ObjectMethod)(uri, &absolute) ||
        PKG_CALL(uri, 16, ObjectMethod)(uri, &raw) ||
        PKG_CALL(uri, 9, ObjectMethod)(uri, &ext) || PKG_CALL(uri, 2, ReleaseObject)(uri))
        return 0;
    const uint16_t *value = WindowsGetStringRawBuffer(absolute, &n);
    if (!value || n != sizeof canonical / 2 - 1) return 0;
    for (u32 j = 0; j < n; ++j)
        if (value[j] != canonical[j]) return 0;
    value = WindowsGetStringRawBuffer(raw, &n);
    if (!value || n != sizeof path / 2 - 1 || value[2] != '\\') return 0;
    value = WindowsGetStringRawBuffer(ext, &n);
    return value && n == 5 && value[0] == '.' && value[4] == 'x' &&
           !WindowsDeleteString(ext) && !WindowsDeleteString(raw) && !WindowsDeleteString(absolute);
}
static int test_desktop_version(void) {
    static const u32 iid[] = {0x1d5ee066, 0x5ba9188d, 0xaeac8743, 0x05e3e7b0};
    static const uint16_t name[] = L"Windows.System.Profile.AnalyticsInfo";
    int (__stdcall *version)(u32 *) = GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetVersionExW");
    u32 cls, factory, info, family, build, size, profile[69];
    profile[0] = sizeof profile;
    if (!version || !version(profile) || !test_system_file_version(profile) ||
        WindowsCreateString(name, sizeof name / 2 - 1, &cls) ||
        RoGetActivationFactory(cls, iid, &factory) || WindowsDeleteString(cls) ||
        PKG_CALL(factory, 6, ObjectMethod)(factory, &info) ||
        PKG_CALL(factory, 2, ReleaseObject)(factory) ||
        PKG_CALL(info, 6, ObjectMethod)(info, &family) ||
        PKG_CALL(info, 7, ObjectMethod)(info, &build) || PKG_CALL(info, 2, ReleaseObject)(info))
        return 0;
    const uint16_t *value = WindowsGetStringRawBuffer(family, &size);
    if (!value || size != 15) return 0;
    for (u32 j = 0; j < size; ++j)
        if (value[j] != L"Windows.Desktop"[j]) return 0;
    value = WindowsGetStringRawBuffer(build, &size);
    if (!value || !size || size > 20) return 0;
    uint64_t number = 0;
    for (u32 j = 0; j < size; ++j) {
        if (value[j] < '0' || value[j] > '9') return 0;
        number = number * 10 + value[j] - '0';
    }
    return (number >> 48) == profile[1] && ((number >> 32) & 65535) == profile[2] &&
           ((number >> 16) & 65535) == profile[3] && !WindowsDeleteString(family) &&
           !WindowsDeleteString(build);
}
static int package_manager(const uint16_t *family, const uint16_t *full, u32 units) {
    static const u32 factory_iid[4] = {0x35, 0, 0xc0, 0x46000000};
    u32 cls, filter, factory, manager, list, iter, pkg, id, result, length;
    if (RoInitialize(1) || !test_desktop_version() || !test_local_uri() || !test_stage_options() ||
        WindowsCreateString(L"Windows.Management.Deployment.PackageManager", 44, &cls) ||
        WindowsCreateString(family, 24, &filter) ||
        RoGetActivationFactory(cls, factory_iid, &factory) ||
        PKG_CALL(factory, 6, ObjectMethod)(factory, &manager) ||
        PKG_CALL(manager, 19, FindFamily)(manager, filter, &list) ||
        PKG_CALL(list, 6, ObjectMethod)(list, &iter))
        return 0;
    // Both the iterator and the returned package must own the snapshot.
    PKG_CALL(list, 2, ReleaseObject)(list);
    unsigned char has[2] = {0, 92};
    if (PKG_CALL(iter, 7, ObjectMethod)(iter, has) || !has[0] || has[1] != 92 ||
        PKG_CALL(iter, 6, ObjectMethod)(iter, &pkg) ||
        PKG_CALL(iter, 8, ObjectMethod)(iter, has) || has[0] || has[1] != 92 ||
        PKG_CALL(iter, 6, ObjectMethod)(iter, &result) != 0x8000000b || result)
        return 0;
    PKG_CALL(iter, 2, ReleaseObject)(iter);
    if (PKG_CALL(pkg, 6, ObjectMethod)(pkg, &id))
        return 0;
    PKG_CALL(pkg, 2, ReleaseObject)(pkg);
    uint16_t version[4];
    if (PKG_CALL(id, 7, ObjectMethod)(id, version) || version[0] != 1 || version[3] != 4 ||
        PKG_CALL(id, 12, ObjectMethod)(id, &result))
        return 0;
    PKG_CALL(id, 2, ReleaseObject)(id);
    const uint16_t *text = WindowsGetStringRawBuffer(result, &length);
    if (length + 1 != units)
        return 0;
    for (u32 j = 0; j < units; j++)
        if (text[j] != full[j])
            return 0;
    PKG_CALL(manager, 2, ReleaseObject)(manager);
    PKG_CALL(factory, 2, ReleaseObject)(factory);
    WindowsDeleteString(result);
    WindowsDeleteString(filter);
    WindowsDeleteString(cls);
    RoUninitialize();
    return 1;
}
#undef PKG_CALL
static int package_test(void) {
    u32 base = LoadLibraryExA("api-ms-win-appmodel-runtime-l1-1-2", 0, 0x800);
    PackageNames list = GetProcAddress(base, "GetPackagesByPackageFamily");
    int (__stdcall *id)(u32 *, void *) = GetProcAddress(base, "GetCurrentPackageId");
    PackageIdentity current = GetProcAddress(base, "GetCurrentPackageFullName");
    const uint16_t family[] = L"WXE.Sample_abcdefghjkmnp";
    const uint16_t full[] = L"WXE.Sample_1.2.3.4_x86__abcdefghjkmnp";
    u32 n = 0, bytes = 0, key;
    if (!id || id(0, 0) != 87 || id(&n, 0) != 15700 || n)
        return 0;
    if (!base || !list || !current || current(&n, 0) != 15700 || n ||
        list(L"bad", &n, 0, &bytes, 0) != 87 ||
        list(L"WXE.Missing_abcdefghjkmnp", &n, 0, &bytes, 0) || n || bytes)
        return 0;
    if (RegCreateKeyExW(0x80000001u,
            L"Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\"
            L"AppModel\\Repository\\Packages\\WXE.Sample_1.2.3.4_x86__abcdefghjkmnp",
            0, 0, 0, 7, 0, &key, 0) || RegCloseKey(key))
        return 0;
    if (list(family, &n, 0, &bytes, 0) != 122 || n != 1 || bytes != sizeof full / 2)
        return 0;
    uint16_t buffer[64], *name = 0;
    buffer[0] = 123;
    buffer[bytes] = 77;
    --bytes;
    if (list(family, &n, &name, &bytes, buffer) != 122 || name || buffer[0] != 123 ||
        bytes != sizeof full / 2 || list(family, &n, &name, &bytes, buffer) ||
        n != 1 || bytes != sizeof full / 2 || name != buffer || buffer[bytes] != 77)
        return 0;
    for (u32 j = 0; j < bytes; j++)
        if (buffer[j] != full[j])
            return 0;
    if (id(&bytes, buffer) != 15700 || bytes != sizeof full / 2 || buffer[0] != full[0])
        return 0;
    return package_manager(family, full, bytes);
}

static int winrt_test(void) {
    u32 header[5], ref, copy, owned, full, again, n, object = 123;
    uint16_t raw[4] = {'x', 0, 'y', 0};
    int embedded, order;
    u32 base = LoadLibraryExA("api-ms-win-core-winrt-l1-1-0.dll", 0, 0x800);
    u32 strings = LoadLibraryExA("api-ms-win-core-winrt-string-l1-1-0", 0, 0x800);
    if (!base || !strings || !GetProcAddress(base, "RoInitialize") ||
        !GetProcAddress(strings, "WindowsGetStringRawBuffer") || RoInitialize(1) ||
        RoInitialize(1) != 1 || RoInitialize(0) != 0x80010106)
        return 0;
    RoUninitialize();
    if (WindowsCreateString(0, 0, &owned) || owned || *WindowsGetStringRawBuffer(0, &n) || n ||
        WindowsCreateStringReference(raw, 2, header, &ref) != 0x80070057 ||
        WindowsCreateStringReference(raw, 3, header, &ref) || WindowsGetStringRawBuffer(ref, &n) != raw ||
        n != 3 || header[0] != 1 || header[1] != 3 || header[4] != (u32)raw ||
        WindowsStringHasEmbeddedNull(ref, &embedded) || !embedded ||
        WindowsDuplicateString(ref, &copy) || WindowsDeleteString(ref))
        return 0;
    raw[0] = 'z';
    if (WindowsCreateString(L"Test.Class", 10, &owned) || WindowsDuplicateString(owned, &again) ||
        WindowsDeleteString(owned) || WindowsGetStringLen(again) != 10 ||
        RoActivateInstance(again, &object) != 0x80040154 || object ||
        WindowsConcatString(copy, again, &full) || WindowsCompareStringOrdinal(full, copy, &order) ||
        order != 1 || WindowsDeleteString(again) || WindowsDeleteString(copy))
        return 0;
    const uint16_t *joined = WindowsGetStringRawBuffer(full, &n);
    if (n != 13 || joined[0] != 'x' || joined[1] || joined[2] != 'y' || joined[3] != 'T' ||
        joined[13] || WindowsDeleteString(full))
        return 0;
    // A fast-pass class name can be built directly by the caller.
    const uint16_t *name = L"Test.Class";
    u32 borrowed[5] = {1, 10, 13, 37, (u32)name};
    object = 123;
    if (WindowsGetStringRawBuffer((u32)borrowed, &n) != name || n != 10 ||
        RoActivateInstance((u32)borrowed, &object) != 0x80040154 || object ||
        WindowsDuplicateString((u32)borrowed, &copy) || copy == (u32)borrowed ||
        WindowsDeleteString((u32)borrowed) || borrowed[0] != 1 || borrowed[2] != 13 ||
        WindowsGetStringRawBuffer(copy, &n) == name || n != 10 || WindowsDeleteString(copy))
        return 0;
    RoUninitialize();
    return 1;
}

#include "windows_station.h"
#include "windows_ansi_queries.h"
#include "windows_thread_power.h"

static int test_random(void) {
    typedef unsigned char(__stdcall *Random)(void *, u32);
    u32 prov = LoadLibraryExA("api-ms-win-security-systemfunctions-l1-1-0", 0, 0x800);
    Random fill = GetProcAddress(GetModuleHandleA("advapi32.dll"), "SystemFunction036");
    unsigned char data[515], seen = 0;
    for (unsigned j = 1; j <= 513; ++j)
        ((volatile unsigned char *)data)[j] = 0;
    data[0] = 17;
    data[514] = 91;
    if (!fill || !prov || GetProcAddress(prov, "SystemFunction036") != fill || !fill(0, 0) ||
        fill(0, 3) || fill((void *)0xfffffff0, 64) || !fill(data + 1, 513) ||
        data[0] != 17 || data[514] != 91)
        return 0;
    for (unsigned j = 1; j <= 513; ++j)
        seen |= data[j];
    u32 module = LoadLibraryExA("bcryptprimitives.dll", 0, 0x800);
    int (__stdcall *prng)(void *, u32) = GetProcAddress(module, "ProcessPrng");
    if (!seen || !module || !prng || !prng(0, 0) || prng(0, 3) ||
        prng((void *)0xfffffff0, 64) || !prng(data + 1, 513) || data[0] != 17 || data[514] != 91)
        return 0;
    return 1;
}
static unsigned init_count, destroy_count, paint_count;
static int paint_border(u32 dc) {
    u32 pen = CreatePen(0, 0, 0x1678ef), info[5] = {0, 1, 1, 0, 123};
    u32 previous = SelectObject(dc, pen);
    u32 brush = SelectObject(dc, GetStockObject(5));
    if (!pen || !previous || !brush || DeleteObject(pen) || GetCurrentObject(dc, 1) != pen ||
        GetObjectA(pen, 0, 0) != 16 || GetObjectW(pen, 15, info) || GetLastError() != 122 ||
        GetObjectW(pen, sizeof(info), info) != 16 || info[0] || info[1] || info[2] ||
        info[3] != 0x1678ef || info[4] != 123 || !Rectangle(dc, 349, 49, 387, 67) ||
        SelectObject(dc, previous) != pen || !SelectObject(dc, brush) || !DeleteObject(pen))
        return 0;
    u32 replacement = CreatePen(1, 3, 0);
    return replacement && replacement != pen && !SelectObject(dc, pen) && !DeleteObject(pen) &&
           GetObjectA(replacement, 16, info) == 16 && info[0] == 0 && info[1] == 3 &&
           DeleteObject(replacement) && !CreatePen(7, 1, 0) && GetLastError() == 87;
}
static int paint_client(u32 h) {
    u32 ps[17] = {0}, token, input[4] = {1}, graphics, brush;
    ps[16] = 123;
    u32 dc = BeginPaint(h, ps);
    if (!dc || ps[0] != dc || ps[2] || ps[3] || ps[4] != 456 || ps[5] != 176 || ps[16] != 123 ||
        EndPaint(h + 1, ps) || ReleaseDC(h, dc) || GdiplusStartup(&token, input, 0) ||
        GdipCreateFromHDC(0, &graphics) != 2 || graphics || GdipCreateFromHDC(dc, &graphics) ||
        GdipCreateSolidFill(0xff146db4, &brush) || GdipFillRectangleI(graphics, brush, 350, 50, 36, 16) ||
        GdipDeleteBrush(brush) || GdipDeleteGraphics(graphics) ||
        GdipCreateFromHDC(dc, &graphics) || GdipCreateSolidFill(0xff22c485, &brush) ||
        GdipFillRectangleI(graphics, brush, 368, 50, 18, 16) || GdipDeleteBrush(brush) ||
        GdipDeleteGraphics(graphics) || !paint_border(dc) || !EndPaint(h, ps) || EndPaint(h, ps) ||
        GdipCreateFromHDC(dc, &graphics) != 2 || graphics)
        return 0;
    GdiplusShutdown(token);
    return 1;
}
/* A dialog is hidden until WM_INITDIALOG ends, and hidden windows are not painted.
 * The window host asks for a paint of its own soon after a window is shown. Take
 * that first, so that paint_test can count. */
static int show_now(u32 h) {
    u32 msg[7];
    if (ShowWindow(h, 5)) return 0;
    for (int i = 0; i < 30; ++i) {
        Sleep(10);
        PeekMessageW(msg, h, 15, 15, 1);
    }
    return InvalidateRect(h, 0, 0);
}
static int paint_test(u32 h) {
    int empty[4] = {5, 6, 5, 8}, area[4] = {1, 2, 5, 6};
    u32 msg[7];
    if (!PostMessageW(h, 15, 123, 456) || !PostMessageW(h, 0x100, 'A', 1) || !UpdateWindow(h) ||
        paint_count != 1 || !UpdateWindow(h) || paint_count != 1 || !PeekMessageW(msg, h, 15, 15, 1) ||
        msg[2] != 123 || msg[3] != 456 || !PeekMessageW(msg, h, 0x100, 0x100, 1) || msg[2] != 'A' ||
        !InvalidateRect(h, empty, 0) || !UpdateWindow(h) || paint_count != 1 || !InvalidateRect(h, area, 0) ||
        !InvalidateRect(h, 0, 0) || !PeekMessageW(msg, h, 15, 15, 0) || !UpdateWindow(h) ||
        paint_count != 2 || !UpdateWindow(h) || paint_count != 2 || PeekMessageW(msg, h, 15, 15, 1) ||
        !RedrawWindow(h, empty, 0, 0x101) || paint_count != 2 ||
        !RedrawWindow(h, area, 0, 1) || !RedrawWindow(h, 0, 0, 0x108) || paint_count != 2 ||
        !RedrawWindow(h, area, 0, 0x105) || paint_count != 3 ||
        !RedrawWindow(h, 0, 0, 0x102) || paint_count != 4 ||
        !RedrawWindow(h, 0, 0, 2) || !RedrawWindow(h, 0, 0, 0x110) || paint_count != 4 ||
        !InvalidateRect(h, area, 0) || !PeekMessageW(msg, h, 15, 15, 0) ||
        !RedrawWindow(h, 0, 0, 0x110) || paint_count != 5 ||
        RedrawWindow(~0u, 0, 0, 1) || GetLastError() != 1400)
        return 0;
    return 1;
}
static u32 default_commands, details_commands;
static int __stdcall on_dialog(u32 h, u32 msg, u32 wp, u32 lp) {
    if (msg == 15) {
        if (!paint_count && !paint_client(h)) {
            EndDialog(h, 48);
            return 0;
        }
        ++paint_count;
    }
    if (msg == 0x110) {
        u32 label = GetDlgItem(h, 10);
        if (!label)
            return 0;
        if (lp == 123) {
            u32 font = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, 0);
            SendMessageW(label, 0x30, font, 1);
            if (!font || (u32)SendMessageW(label, 0x31, 0, 0) != font || DeleteObject(font)) {
                EndDialog(h, 48);
                return 0;
            }
            SendMessageW(label, 0x30, 0, 1);
            if (SendMessageW(label, 0x31, 0, 0) || !DeleteObject(font)) {
                EndDialog(h, 48);
                return 0;
            }
            u32 arrow = LoadCursorW(0, (const uint16_t *)32512);
            u32 icon = LoadIconW(loaded, L"PNGICON");
            if (!arrow || SetCursor(0) != arrow || GetCursor() || SetCursor(arrow) ||
                GetCursor() != arrow || !icon || SendMessageW(h, 0x80, 1, icon) ||
                (u32)SendMessageW(h, 0x7f, 1, 0) != icon ||
                (u32)SendMessageW(h, 0x80, 1, 0) != icon ||
                SendMessageW(h, 0x80, 1, icon)) {
                EndDialog(h, 48);
                return 0;
            }
            uint16_t buf[48];
            u32 check = GetDlgItem(h, 11);
            u32 cancel = GetDlgItem(h, 2), tab[7] = {check, 0x100, 9};
            if (!check || !cancel || GetNextDlgTabItem(h, check, 0) != cancel ||
                GetNextDlgTabItem(h, check, 1) != cancel || GetNextDlgTabItem(h, cancel, 0) != check ||
                !IsDialogMessageW(h, tab) || SetFocus(check) != cancel) {
                EndDialog(h, 48);
                return 0;
            }
            int (__stdcall *allow)(u32) = GetProcAddress(GetModuleHandleA("user32.dll"), "AllowSetForegroundWindow");
            if (!allow || allow(0) || GetLastError() != 87 || !allow(0xffffffffu) ||
                !allow(GetCurrentProcessId()) || !check || !BringWindowToTop(h) || !BringWindowToTop(label) ||
                BringWindowToTop(0xdeadbeef) || GetLastError() != 1400 ||
                !SetForegroundWindow(h) || SetForegroundWindow(label) || GetLastError() != 1400 ||
                !show_now(h) || !paint_test(h) || GetWindowLongW(h, 4) != (u32)on_dialog ||
                SetWindowLongA(h, 8, 567) || GetWindowLongW(h, 8) != 567 || GetWindowLongA(h, -21) ||
                GetDlgCtrlID(label) != 10 || GetWindowLongW(label, -12) != 10 || GetWindowLongA(label, -8) != h ||
                (GetWindowLongW(check, -16) & 0x58000000) != 0x50000000 ||
                !SetDlgItemTextW(h, 10, L"Press Escape to close.") || GetDlgItemTextW(h, 10, buf, 48) != 22 ||
                buf[0] != 'P' || buf[21] != '.' || !IsWindowEnabled(check) || EnableWindow(check, 0) ||
                IsWindowEnabled(check) || !(GetWindowLongW(check, -16) & 0x08000000) ||
                GetNextDlgTabItem(h, cancel, 0) != cancel ||
                !EnableWindow(check, 1) || !CheckDlgButton(h, 11, 1) || IsDlgButtonChecked(h, 11) != 1 ||
                SendDlgItemMessageW(h, 12, 0x402, 65, 0) || SendDlgItemMessageW(h, 12, 0x402, 75, 0) != 65) {
                EndDialog(h, 48);
                return 0;
            }
        } else if (lp != 456)
            return 0;
        ++init_count;
        return 1;
    }
    if (msg == 0x111 && wp == 2)
        return EndDialog(h, 34);
    if (msg == 0x111 && wp == 3 && lp && lp == GetDlgItem(h, 3))
        return ++details_commands;
    if (msg == 0x111 && wp == 1 && lp && lp == GetDlgItem(h, 1))
        return ++default_commands;
    if (msg == 2)
        ++destroy_count;
    return 0;
}
static u32 (__stdcall *dialog_focus)(void);
static u32 (__stdcall *dialog_foreground)(void);
// A command posted during WM_INITDIALOG can precede desktop activation.
// Wait for the surface, then sample keyboard focus without moving it.
static int focused_control(u32 window, u32 control) {
    for (unsigned i = 0; i < 200; ++i) {
        if (dialog_foreground() == window) return dialog_focus() == control;
        Sleep(10);
    }
    return 0;
}
static int __stdcall owned_dialog(u32 h, u32 msg, u32 wp, u32 lp) {
    if (msg == 0x110) {
        if (GetWindowLongW(h, -8) != lp || IsWindowEnabled(lp) ||
            !PostMessageW(h, 0x111, 4, GetDlgItem(h, 4)))
            EndDialog(h, 61);
        return 1;
    }
    if (msg == 0x111 && wp == 4)
        return EndDialog(h, lp && lp == GetDlgItem(h, 4) && focused_control(h, lp) ? 34 : 62);
    return 0;
}
static int __stdcall inner_dialog(u32 h, u32 msg, u32 wp, u32 lp) {
    // Check both levels while the inner popup is live, before EndDialog
    // can restore input to the intermediate owner.
    if (msg == 0x110 || (msg == 0x111 && wp == 4)) {
        u32 parent = GetWindowLongW(h, -8);
        u32 root = GetWindowLongW(parent, -8);
        if (!parent || !root || IsWindowEnabled(parent) || IsWindowEnabled(root) ||
            !IsWindowEnabled(h))
            return EndDialog(h, 77);
    }
    return owned_dialog(h, msg, wp, lp);
}
static int __stdcall nested_dialog(u32 h, u32 msg, u32 wp, u32 lp) {
    if (msg == 0x111 && wp == 4) {
        u32 owner = GetWindowLongW(h, -8);
        if (!owner || IsWindowEnabled(owner) || !IsWindowEnabled(h) || !focused_control(h, lp))
            return EndDialog(h, 68);
        int inner = DialogBoxParamW(loaded, L"DETAILSPANEL", h, inner_dialog, h);
        if (inner != 34) return EndDialog(h, inner == 77 ? 77 : 69);
        // Only this popup regains input. The original owner is still blocked.
        if (IsWindowEnabled(owner) || !IsWindowEnabled(h)) return EndDialog(h, 70);
    }
    return owned_dialog(h, msg, wp, lp);
}
static int template_test(void) {
    if (DialogBoxParamW(loaded, (const uint16_t *)999, 0, on_dialog, 0) != -1 || GetLastError() != 1814)
        return 49;
    int result = DialogBoxParamW(loaded, (const uint16_t *)101, 0, on_dialog, 123);
    if (result != 34 || init_count != 1 || destroy_count != 1)
        return result == 48 ? 48 : 50;
    u32 second = CreateDialogParamW(loaded, (const uint16_t *)102, 0, on_dialog, 456);
    u32 button = GetDlgItem(second, 1), enter[7] = {second, 0x100, 13};
    u32 details = GetDlgItem(second, 3);
    if (!details || SendMessageW(details, 0x87, 0, 0) != 0x2020 ||
        SendMessageW(button, 0x87, 0, 0) != 0x2010) return 52;
    SetFocus(details);
    if (!IsDialogMessageW(second, enter) || details_commands != 1 || default_commands)
        return 53;
    u32 access[7] = {second, 0x106, 'd'};
    if (!IsDialogMessageW(second, access) || details_commands != 2 || default_commands)
        return 54;
    access[2] = 'D';
    if (!IsDialogMessageA(second, access) || details_commands != 3 || default_commands)
        return 55;
    access[2] = 'X'; // &&X is literal text, not an accelerator
    IsDialogMessageW(second, access);
    if (details_commands != 3) return 56;
    access[2] = 'D';
    if (EnableWindow(details, 0)) return 57;
    IsDialogMessageA(second, access);
    if (details_commands != 3 || !EnableWindow(details, 1)) return 58;
    SetFocus(button);
    if (!second || !button || init_count != 2 || EnableWindow(button, 0) ||
        !IsDialogMessageA(second, enter) || default_commands || !EnableWindow(button, 1) ||
        !IsDialogMessageW(second, enter) || default_commands != 1)
        return 51;
    // A modal popup takes focus and temporarily disables its owner.
    dialog_focus = GetProcAddress(GetModuleHandleA("user32.dll"), "GetFocus");
    dialog_foreground = GetProcAddress(GetModuleHandleA("user32.dll"), "GetForegroundWindow");
    if (!dialog_foreground || !dialog_focus) return 76;
    ShowWindow(second, 5);
    SetFocus(details);
    if (!focused_control(second, details) || !IsWindowEnabled(second)) return 63;
    result = DialogBoxParamW(loaded, L"DETAILSPANEL", second, owned_dialog, second);
    if (result != 34) return result == -1 ? 64 : result;
    if (!IsWindowEnabled(second)) return 65;
    if (!focused_control(second, details)) return 66;
    if (!IsDialogMessageW(second, enter) || details_commands != 4) return 67;
    // A nested dialog restores focus one owner at a time.
    result = DialogBoxParamW(loaded, L"DETAILSPANEL", second, nested_dialog, second);
    if (result != 34) return result == -1 ? 71 : result;
    if (!IsWindowEnabled(second) || !focused_control(second, details)) return 72;
    // A dialog must not undo a disablement that preceded it.
    if (EnableWindow(second, 0) || IsWindowEnabled(second)) return 73;
    result = DialogBoxParamW(loaded, L"DETAILSPANEL", second, owned_dialog, second);
    if (result != 34) return result == -1 ? 74 : result;
    if (IsWindowEnabled(second) || !EnableWindow(second, 1)) return 75;
    // A named modeless popup leaves its owner enabled and dies with it.
    u32 popup = CreateDialogParamW(loaded, L"DETAILSPANEL", second, on_dialog, 456);
    if (!popup || init_count != 3 || !GetDlgItem(popup, 4) ||
        GetDlgItem(popup, 10) == GetDlgItem(second, 10))
        return 59;
    if (GetWindowLongW(popup, -8) != second || !IsWindowEnabled(second))
        return 60;
    if (!DestroyWindow(second) || destroy_count != 3 || IsDialogMessageW(second, enter))
        return 51;
    return 34;
}
static volatile u32 dispatch_count;
static int __cdecl handle_raise(const u32 *r, void *frame, const u32 *context, void *dispatcher) {
    (void)frame;
    (void)dispatcher;
    if (r[0] == 0xe0001234 && !r[1] && r[4] == 2 && r[5] == 123 && r[6] == 456 && context[46] == r[3] &&
        context[47] == 0x1b && context[49])
        dispatch_count++;
    return 0;
}
static int __cdecl cleanup_frame(const u32 *r, void *frame, const u32 *context, void *dispatcher) {
    (void)frame;
    (void)dispatcher;
    if (r[0] == 0xc0000027 && (r[1] & 2) && context[44] == 42)
        dispatch_count++;
    return 1;
}
static int unwind_test(void) {
    void *reg[4], *top;
    __asm__ volatile("movl %%fs:0,%0" : "=r"(reg[2]));
    reg[0] = &reg[2];
    reg[1] = cleanup_frame;
    reg[3] = handle_raise;
    __asm__ volatile("movl %0,%%fs:0" ::"r"(reg) : "memory");
    u32 value = RtlUnwind(&reg[2], (void *)1, 0, 42);
    __asm__ volatile("movl %%fs:0,%0" : "=r"(top)::"memory");
    __asm__ volatile("movl %0,%%fs:0" ::"r"(reg[2]) : "memory");
    return top == &reg[2] && value == 42 && dispatch_count == 2;
}
static volatile u32 nested_steps;
static int __cdecl nested_raise(const u32 *r, void *frame, const u32 *context, void *dispatcher) {
    (void)context;
    (void)dispatcher;
    if (r[1] & 2)
        return 1;
    if (r[0] == 0xe0001236) {
        if (r[1] & 0x10)
            nested_steps |= 2;
        return 1;
    }
    if (r[0] == 0xe0001235) {
        void **saved, *target;
        __asm__ volatile("movl %%fs:0,%0" : "=r"(saved) : : "memory");
        if (saved == frame || saved[0] != frame)
            return 0;
        if (RtlUnwind(frame, 0, 0, 91) != 91)
            return 0;
        __asm__ volatile("movl %%fs:0,%0" : "=r"(target) : : "memory");
        if (target != frame)
            return 0;
        nested_steps |= 1;
        saved[0] = target;
        __asm__ volatile("movl %0,%%fs:0" : : "r"(saved) : "memory");
        RaiseException(0xe0001236, 0, 0, 0);
    }
    return 0;
}
static int __cdecl nested_outer(const u32 *r, void *frame, const u32 *context, void *dispatcher) {
    (void)frame;
    (void)context;
    (void)dispatcher;
    if (r[0] == 0xe0001236 && !r[1])
        nested_steps |= 4;
    return 0;
}
static int nested_test(void) {
    void *reg[4], *top;
    __asm__ volatile("movl %%fs:0,%0" : "=r"(reg[2]));
    reg[0] = &reg[2];
    reg[1] = nested_raise;
    reg[3] = nested_outer;
    __asm__ volatile("movl %0,%%fs:0" : : "r"(reg) : "memory");
    RaiseException(0xe0001235, 0, 0, 0);
    __asm__ volatile("movl %%fs:0,%0" : "=r"(top) : : "memory");
    __asm__ volatile("movl %0,%%fs:0" : : "r"(reg[2]) : "memory");
    return top == reg && reg[0] == &reg[2] && nested_steps == 7;
}
typedef int (__stdcall *VectorFilter)(const u32 **);
API void *AddVectoredExceptionHandler(u32, VectorFilter);
API u32 RemoveVectoredExceptionHandler(void *);
API int SetThreadStackGuarantee(u32 *);
static void *first_vector;
static volatile unsigned vector_sequence;
static int __stdcall first_raise(const u32 **p) {
    if (p && p[0] && p[0][0] == 0xe0001237 && RemoveVectoredExceptionHandler(first_vector))
        vector_sequence = 1;
    return 0;
}
static int __stdcall final_raise(const u32 **p) {
    if (!p || !p[0] || !p[1] || p[0][0] != 0xe0001237) return 0;
    vector_sequence = 10 * vector_sequence + 2;
    return -1;
}
static int exception_test(void) {
    u32 reserve = 0;
    if (!SetThreadStackGuarantee(&reserve) || reserve) return 0;
    reserve = 4096;
    if (!SetThreadStackGuarantee(&reserve) || reserve ||
        !SetThreadStackGuarantee(&reserve) || reserve != 4096 ||
        SetThreadStackGuarantee(NULL) || GetLastError() != 87) return 0;
    void *last = AddVectoredExceptionHandler(0, final_raise);
    first_vector = AddVectoredExceptionHandler(1, first_raise);
    if (!last || !first_vector) return 0;
    RaiseException(0xe0001237, 0, 0, NULL);
    RaiseException(0xe0001237, 0, 0, NULL);
    if (vector_sequence != 122 || RemoveVectoredExceptionHandler(first_vector) ||
        !RemoveVectoredExceptionHandler(last)) return 0;
    void *reg[2];
    const u32 args[] = {123, 456};
    __asm__ volatile("movl %%fs:0,%0" : "=r"(reg[0]));
    reg[1] = handle_raise;
    __asm__ volatile("movl %0,%%fs:0" ::"r"(reg) : "memory");
    RaiseException(0xe0001234, 0, 2, args);
    __asm__ volatile("movl %0,%%fs:0" ::"r"(reg[0]) : "memory");
    return dispatch_count == 1;
}
API void InitializeSListHead(uint64_t *);
API void *InterlockedPushEntrySList(uint64_t *, void *);
API void *InterlockedPopEntrySList(uint64_t *);
API void *InterlockedFlushSList(uint64_t *);
API uint16_t QueryDepthSList(uint64_t *);
API int OpenProcessToken(u32, u32, u32 *);
API int GetTokenInformation(u32, u32, void *, u32, u32 *);
API int AllocateAndInitializeSid(const void *, unsigned char, u32, u32, u32, u32, u32, u32, u32, u32,
                                 void **);
API int EqualSid(const void *, const void *);
API void *FreeSid(void *);
API int DuplicateToken(u32, u32, u32 *);
API u32 CreateEventExW(void *, const uint16_t *, u32, u32);
API int SetEvent(u32);

// A single-threaded apartment waits for events and consumes each one once.
static int test_com_wait(void) {
    u32 ole = LoadLibraryExA("ole32.dll", 0, 0x800), index, events[2];
    u32 (__stdcall *init)(void *, u32) = GetProcAddress(ole, "CoInitializeEx");
    void (__stdcall *uninit)(void) = GetProcAddress(ole, "CoUninitialize");
    u32 (__stdcall *wait)(u32, u32, u32, const u32 *, u32 *) = GetProcAddress(ole, "CoWaitForMultipleHandles");
    for (unsigned i = 0; i < 2; i++)
        if (!(events[i] = CreateEventExW(0, 0, 0, 0x100002))) return 0;
    if (!init || !uninit || !wait || init(0, 2) > 1) return 0;
    int ok = wait(32, 0, 2, events, &index) == 0x80070057 && wait(0, 0, 0, events, &index) == 0x80010120 &&
             wait(0, 5, 2, events, &index) == 0x80010115 && SetEvent(events[1]) &&
             !wait(0, 100, 2, events, &index) && index == 1 && wait(2, 0, 2, events, &index) == 0x80010115 &&
             SetEvent(events[0]) && SetEvent(events[1]) && !wait(1, 100, 2, events, &index) && !index;
    uninit();
    return ok && CloseHandle(events[0]) && CloseHandle(events[1]);
}
API int ResetEvent(u32);
#include "windows_timer_queue.h"
API u32 WaitForMultipleObjects(u32, u32 *, int, u32);
API u32 CreateMutexExW(void *, const uint16_t *, u32, u32);
API u32 CreateMutexW(void *, int, const uint16_t *);
API u32 OpenMutexW(u32, int, const uint16_t *);
API u32 OpenMutexA(u32, int, const char *);
API int ReleaseMutex(u32);
API u32 CreateSemaphoreW(void *, int, int, const uint16_t *);
API int ReleaseSemaphore(u32, int, int *);
API u32 CreateIoCompletionPort(u32, u32, u32, u32);
API int PostQueuedCompletionStatus(u32, u32, u32, u32);
API int GetQueuedCompletionStatus(u32, u32 *, u32 *, u32 *, u32);
API int GetProcessAffinityMask(u32, u32 *, u32 *);
API int GetLogicalProcessorInformation(void *, u32 *);
API int SetProcessAffinityMask(u32, u32);
API u32 SetThreadAffinityMask(u32, u32);
API void GetSystemInfo(u32 *);
API int GetLocaleInfoEx(const uint16_t *, u32, uint16_t *, int);
__declspec(dllimport) int __cdecl strncat_s(char *, u32, const char *, u32);

API u32 CreateThread(void *, u32, u32(__stdcall *)(void *), void *, u32, u32 *);
API int WaitOnAddress(const volatile void *, const void *, u32, u32);
API void WakeByAddressSingle(void *);
API void WakeByAddressAll(void *);

static u32 __stdcall address_worker(void *p) {
    u32 expected = 0;
    while (!__atomic_load_n((u32 *)p, __ATOMIC_ACQUIRE)) {
        if (!WaitOnAddress(p, &expected, 4, 2000)) return 1;
    }
    return 0;
}
static int test_address_wait(void) {
    uint64_t value = 0, match = 0, other = 1;
    for (u32 size = 1; size <= 8; size *= 2) {
        if (!WaitOnAddress(&value, &other, size, 0) ||
            WaitOnAddress(&value, &match, size, 0) || GetLastError() != 1460) return 0;
    }
    if (WaitOnAddress(&value, &match, 3, 0) || GetLastError() != 87 ||
        WaitOnAddress(&value, &match, 4, 10) || GetLastError() != 1460) return 0;
    static u32 flag;
    u32 tid, a = CreateThread(NULL, 0, address_worker, &flag, 0, &tid);
    u32 b = CreateThread(NULL, 0, address_worker, &flag, 0, &tid);
    if (!a || !b) return 0;
    Sleep(30);
    __atomic_store_n(&flag, 1, __ATOMIC_RELEASE);
    WakeByAddressSingle(&flag);
    if (WaitForSingleObject(a, 200) && WaitForSingleObject(b, 200)) return 0;
    WakeByAddressAll(&flag);
    return !WaitForSingleObject(a, 500) && !WaitForSingleObject(b, 500) &&
           CloseHandle(a) && CloseHandle(b);
}

API u32 ResumeThread(u32);
API int GetExitCodeThread(u32, u32 *);
#include "windows_nested_worker.h"
#include "windows_wcsftime.h"
API u32 FlsAlloc(void(__stdcall *)(void *));
API void *FlsGetValue(u32);
API int FlsSetValue(u32, void *);
API int FlsFree(u32);
API u32 GetErrorInfo(u32, void **);
API u32 SetErrorInfo(u32, void *);
typedef struct {
    void **vtable;
    u32 count;
} ProbeError;
static u32 __stdcall error_add(ProbeError *error) {
    return __atomic_add_fetch(&error->count, 1, __ATOMIC_SEQ_CST);
}
static u32 __stdcall error_drop(ProbeError *error) {
    return __atomic_sub_fetch(&error->count, 1, __ATOMIC_SEQ_CST);
}
static u32 __stdcall error_worker(void *arg) {
    void *info = arg;
    if (GetErrorInfo(0, &info) != 1 || info || SetErrorInfo(0, arg))
        return 1;
    return 0; // the worker still owns a reference at thread exit
}
static int error_info_test(void) {
    static void *methods[] = {0, error_add, error_drop};
    ProbeError a = {methods, 1}, b = {methods, 1};
    void *info = &a;
    u32 module = LoadLibraryExA("oleaut32.dll", 0, 0x800);
    if (!module || GetProcAddress(module, (const char *)200) != GetProcAddress(module, "GetErrorInfo") ||
        GetProcAddress(module, (const char *)201) != GetProcAddress(module, "SetErrorInfo") ||
        GetErrorInfo(0, &info) != 1 || info || SetErrorInfo(0, &a) || a.count != 2 ||
        SetErrorInfo(0, &a) || a.count != 2 || SetErrorInfo(0, &b) || a.count != 1 || b.count != 2)
        return 0;
    u32 tid, code;
    u32 thread = CreateThread(0, 0, error_worker, &a, 0, &tid);
    if (!thread || WaitForSingleObject(thread, 3000) || !GetExitCodeThread(thread, &code) || code ||
        !CloseHandle(thread) || a.count != 1 || GetErrorInfo(0, &info) || info != &b || b.count != 2 ||
        error_drop(info) != 1 || GetErrorInfo(0, &info) != 1 || info || SetErrorInfo(0, &a) ||
        SetErrorInfo(0, 0) || a.count != 1)
        return 0;
    return 1;
}
API u32 CreateWaitableTimerW(void *, int, const uint16_t *);
API int SetWaitableTimerEx(u32, const int64_t *, int, void *, void *, void *, u32);
API int CancelWaitableTimer(u32);
#include "windows_ucrt_util.h"
CRT int64_t _time64(int64_t *);
CRT int *_errno(void);
CRT int _localtime64_s(int *, const int64_t *);
CRT int _gmtime64_s(int *, const int64_t *);
CRT double strtod(const char *, char **);
CRT double wcstod(const uint16_t *, uint16_t **);
CRT int rand_s(u32 *);
CRT long strtol(const char *, char **, int);
CRT int64_t strtoll(const char *, char **, int);
CRT uint64_t strtoull(const char *, char **, int);
CRT long wcstol(const uint16_t *, uint16_t **, int);
CRT unsigned long wcstoul(const uint16_t *, uint16_t **, int);
CRT int64_t _wcstoi64(const uint16_t *, uint16_t **, int);
CRT uint64_t _wcstoui64(const uint16_t *, uint16_t **, int);
CRT int64_t _wtoi64(const uint16_t *);
int _fltused = 0;
static int crt_integer_test(void) {
    char *end;
    uint16_t *wide;
    const char *empty = "  -!";
    *_errno() = 0;
    if (strtoll(empty, &end, 0) || end != empty || strtol("0x", &end, 0) || *end != 'x' ||
        strtoll(" -0X8000000000000000;", &end, 0) != INT64_MIN || *end != ';' ||
        strtoull("18446744073709551615", &end, 10) != UINT64_MAX || *end ||
        strtoull("-1", 0, 10) != UINT64_MAX || wcstol(L"0779", &wide, 0) != 63 || *wide != '9' ||
        wcstoul(L"Zz.", &wide, 36) != 1295 || *wide != '.' || _wtoi64(L"-4294967296") != -4294967296LL ||
        _wcstoi64(L"7fffffffffffffff", &wide, 16) != INT64_MAX || *wide ||
        _wcstoui64(L"0xffffffffffffffff", 0, 16) != UINT64_MAX || *_errno())
        return 0;
    if (strtoll("9223372036854775808123;", &end, 10) != INT64_MAX || *end != ';' || *_errno() != 34)
        return 0;
    *_errno() = 0;
    if (strtoull("-18446744073709551616", &end, 10) != UINT64_MAX || *end || *_errno() != 34)
        return 0;
    *_errno() = 0;
    if (wcstol(L"-2147483649!", &wide, 10) != INT32_MIN || *wide != '!' || *_errno() != 34)
        return 0;
    return !strtol(empty, &end, 37) && end == empty && *_errno() == 22;
}

static int crt_math_test(void) {
    typedef double (__vectorcall *Binary)(double, double);
    typedef double (__vectorcall *Unary)(double);
    u32 crt = GetModuleHandleA("ucrtbase.dll");
    Binary power = GetProcAddress(crt, "_libm_sse2_pow_precise");
    Unary ln = GetProcAddress(crt, "_libm_sse2_log_precise");
    Unary lg = GetProcAddress(crt, "_libm_sse2_log10_precise");
    Unary exponential = GetProcAddress(crt, "_libm_sse2_exp_precise");
    u32 before, after;
    if (!power || !ln || !lg || !exponential || _controlfp_s(&before, 0, 0))
        return 0;
    for (int i = 0; i < 16; ++i) {
        double x = exponential(ln(3.0));
        if (x < 2.99999999999999 || x > 3.00000000000001 || x != x || lg(1000) != 3 ||
            power(9, 0.5) != 3 || power(-2, -3) != -0.125 || power(10, i) <= 0 ||
            power(-2, 4) != 16 || power(0, 0) != 1)
            return 0;
    }
    *_errno() = 0;
    double invalid = power(-4, 0.5);
    return invalid != invalid && *_errno() == 33 && !_controlfp_s(&after, 0, 0) && before == after;
}

static int crt_convert_test(void) {
    u32 random[5] = {0, 0, 0, 0, 123};
    if (rand_s(0) != 22 || *_errno() != 22)
        return 0;
    for (int i = 0; i < 4; ++i)
        if (rand_s(&random[i]))
            return 0;
    if (!(random[0] | random[1] | random[2] | random[3]) || random[4] != 123)
        return 0;
    int tm[9];
    int64_t now = 951827696; // Tuesday 2000-02-29 12:34:56 UTC
    if (_localtime64_s(tm, &now) || tm[0] != 56 || tm[1] != 34 || tm[2] != 12 || tm[3] != 29 ||
        tm[4] != 1 || tm[5] != 100 || tm[6] != 2 || tm[7] != 59 || tm[8])
        return 0;
    now = 32535215999LL;
    if (_gmtime64_s(tm, &now) || tm[3] != 31 || tm[4] != 11 || tm[5] != 1100 || tm[7] != 364)
        return 0;
    ++now;
    *_errno() = 0;
    if (_localtime64_s(tm, &now) != 22 || *_errno() != 22)
        return 0;
    for (int i = 0; i < 9; ++i)
        if (tm[i] != -1)
            return 0;
    char *end;
    const char *empty = "  +.";
    *_errno() = 0;
    if (strtod(empty, &end) != 0 || end != empty || strtod("\t-12.5E+2!", &end) != -1250 || *end != '!' ||
        strtod("0x1.8p-1", &end) != 0.75 || *end || strtod("7e-", &end) != 7 || *end != 'e' ||
        strtod("1.00000000000000011102230246251565404236316680908203125", 0) != 1 || *_errno())
        return 0;
    union { double x; uint64_t bits; } value;
    uint16_t *wide_end;
    const uint16_t *bad = L"  +.\u0134", *wide = L"\t-12.5e+2\u0133";
    if (wcstod(bad, &wide_end) != 0 || wide_end != bad ||
        wcstod(wide, &wide_end) != -1250 || wide_end != wide + 9 ||
        wcstod(L"0x1.8P-1!", &wide_end) != 0.75 || *wide_end != '!' ||
        wcstod(L"7E-", &wide_end) != 7 || *wide_end != 'E' ||
        wcstod(L"1.00000000000000011102230246251565404236316680908203125", 0) != 1 || *_errno())
        return 0;
    value.x = wcstod(L"-infinity", &wide_end);
    if (*wide_end || value.bits != 0xfff0000000000000ULL || *_errno())
        return 0;
    value.x = wcstod(L"1e99999", 0);
    if (value.bits != 0x7ff0000000000000ULL || *_errno() != 34)
        return 0;
    *_errno() = 0;
    value.x = strtod("-0", 0);
    if (value.bits != 0x8000000000000000ULL)
        return 0;
    value.x = strtod("1e9999999999", 0);
    if (value.bits != 0x7ff0000000000000ULL || *_errno() != 34)
        return 0;
    value.x = strtod("4.9406564584124654e-324", 0);
    return value.bits == 1;
}
CRT u32 _beginthreadex(const u32 *, u32, u32(__stdcall *)(void *), void *, u32, u32 *);
CRT void _endthreadex(u32);
static u32 __stdcall crt_worker(void *arg) {
    if (*_errno() || GetCurrentThreadId() != *(u32 *)arg)
        return 1;
    *_errno() = 309;
    _endthreadex(98);
    return 2;
}
static int crt_thread_test(void) {
    int64_t now = 0;
    if (_time64(&now) != now || now <= 0 || _time64(0) < now)
        return 0;
    if (_beginthreadex(0, 0, 0, 0, 0, 0) || *_errno() != 22)
        return 0;
    u32 tid = 0, code = 0;
    u32 h = _beginthreadex(0, 0, crt_worker, &tid, 4, &tid);
    return h && tid && ResumeThread(h) == 1 && !WaitForSingleObject(h, 3000) &&
           GetExitCodeThread(h, &code) && code == 98 && *_errno() == 22 && CloseHandle(h);
}
static void __stdcall cleanup(void *arg) {
    if ((u32)arg == 73)
        thread_cleanup++;
}
static u32 __stdcall thread_main(void *arg) {
    u32 *state = arg;
    if (tls()[1] != 91 || GetCurrentProcessId() != state[0] || GetCurrentThreadId() != state[1] ||
        (u32)GetCommandLineA() != state[2] || TlsGetValue(state[3]) || FlsGetValue(state[4]) ||
        !TlsSetValue(state[3], arg) || !FlsSetValue(state[4], (void *)73) ||
        !PostQueuedCompletionStatus(state[5], 9, GetCurrentThreadId(), 0))
        return 3;
    SetLastError(445);
    tls()[1] = 92;
    if (GetLastError() != 445)
        return 4;
    u32 module = LoadLibraryExA("kernel32.dll", 0, 0x800);
    if (module)
        FreeLibraryAndExitThread(module, 97);
    return 5;
}
static int thread_test(void) {
    u32 state[6] = {GetCurrentProcessId(),  0,
                    (u32)GetCommandLineA(), TlsAlloc(),
                    FlsAlloc(cleanup),      CreateIoCompletionPort(~0u, 0, 0, 0)};
    if (!state[5] || !TlsSetValue(state[3], state) || !FlsSetValue(state[4], state))
        return 0;
    u32 h = CreateThread(0, 0, thread_main, state, 4, &state[1]), code, bytes, key, over;
    if (!h || !state[1] || !GetExitCodeThread(h, &code) || code != 259 || WaitForSingleObject(h, 0) != 258)
        return 0;
    SetLastError(135);
    if (ResumeThread(h) != 1 || !GetQueuedCompletionStatus(state[5], &bytes, &key, &over, 3000) ||
        bytes != 9 || key != state[1] || over || WaitForSingleObject(h, 3000) || GetLastError() != 135 ||
        !GetExitCodeThread(h, &code) || code != 97 || thread_cleanup != 1 || thread_detach != 1 ||
        tls()[1] != 77 || TlsGetValue(state[3]) != state || FlsGetValue(state[4]) != state)
        return 0;
    return CloseHandle(h) && CloseHandle(state[5]) && TlsFree(state[3]) && FlsFree(state[4]);
}
static int timer_test(void) {
    int64_t due = -20000, expired = 0;
    u32 h = CreateWaitableTimerW(0, 0, 0);
    if (!h || WaitForSingleObject(h, 0) != 258 || !SetWaitableTimerEx(h, &due, 0, 0, 0, 0, 0) ||
        WaitForSingleObject(h, 1000) || WaitForSingleObject(h, 0) != 258 || !CloseHandle(h))
        return 0;
    h = CreateWaitableTimerW(0, 1, 0);
    return h && SetWaitableTimerEx(h, &expired, 100, 0, 0, 0, 0) && CancelWaitableTimer(h) &&
           !WaitForSingleObject(h, 0) && !WaitForSingleObject(h, 0) && CloseHandle(h);
}
API u32 RegisterWindowMessageW(const uint16_t *);
API u32 RegisterWindowMessageA(const char *);
API int UnregisterClassW(const uint16_t *, u32);
API int GetStringTypeA(u32, u32, const char *, int, uint16_t *);
API int GetStringTypeExA(u32, u32, const char *, int, uint16_t *);
API int GetStringTypeW(u32, const uint16_t *, int, uint16_t *);
API int LCMapStringEx(const uint16_t *, u32, const uint16_t *, int, uint16_t *, int, void *, void *, u32);
API uint16_t RegisterClassExW(const u32 *);
API u32 CreateWindowExW(u32, u32, const uint16_t *, u32, int, int, int, int, u32, u32, u32, u32);
API int DefWindowProcW(u32, u32, u32, u32);
API u32 SHGetFolderPathW(u32, u32, u32, u32, uint16_t *);
API u32 K32GetModuleFileNameExW(u32, u32, uint16_t *, u32);
API int GetSystemPowerStatus(u32 *);
API void GetSystemTimePreciseAsFileTime(uint64_t *);
API int CreateWellKnownSid(u32, const void *, void *, u32 *);
API int IsUserAnAdmin(void);
API int CheckTokenMembership(u32, const void *, int *);
API int RevertToSelf(void);
API int OpenThreadToken(u32, u32, int, u32 *);
static u32 messages, dispatched;
static int __stdcall window_proc(u32 h, u32 msg, u32 w, u32 l) {
    if (msg == 0x81 && l && *(u32 *)l == 199 && ((u32 *)l)[3] == ~2u && !GetWindowLongW(h, -21) &&
        !SetWindowLongW(h, -21, 0xa1234567) && !SetWindowLongW(h, 0, 0xabcde123) &&
        GetWindowLongA(h, 0) == 0xabcde123)
        messages |= 1;
    if (msg == 1)
        messages |= 2;
    if (msg == 0x401)
        ++dispatched;
    if (msg == 0x400)
        return w + l;
    if (msg == 2)
        messages |= 4;
    if (msg == 0x82 && GetWindowLongA(h, -21) == 199 && GetWindowLongA(h, 0) == 0xabcde123)
        messages |= 8;
    return DefWindowProcW(h, msg, w, l);
}
API int GetMessageW(u32 *, u32, u32, u32);
API int DispatchMessageW(u32 *);
API u32 MsgWaitForMultipleObjectsEx(u32, const u32 *, u32, u32, u32);
API int IdnToAscii(u32, const uint16_t *, int, uint16_t *, int);
API int IdnToUnicode(u32, const uint16_t *, int, uint16_t *, int);
API int GetComputerNameExW(u32, uint16_t *, u32 *);
API int GetComputerNameW(uint16_t *, u32 *);
API int GetUserNameW(uint16_t *, u32 *);
API unsigned char GetUserNameExW(u32, uint16_t *, u32 *);
API int GetModuleHandleExW(u32, const void *, u32 *);
API int WinHttpGetIEProxyConfigForCurrentUser(void *);
CRT int _itow_s(int, uint16_t *, u32, int);
CRT int _ui64tow_s(uint64_t, uint16_t *, u32, int);

static int text_equal(const uint16_t *a, const uint16_t *b) {
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return *a == *b;
}
API u32 WinHttpOpen(const uint16_t *, u32, const uint16_t *, const uint16_t *, u32);
API u32 WinHttpConnect(u32, const uint16_t *, uint16_t, u32);
API u32 WinHttpOpenRequest(u32, const uint16_t *, const uint16_t *, const uint16_t *, const uint16_t *,
                           const uint16_t **, u32);
API int WinHttpSetTimeouts(u32, int, int, int, int);
API int WinHttpQueryOption(u32, u32, void *, u32 *);
API int WinHttpAddRequestHeaders(u32, const uint16_t *, u32, u32);
API int WinHttpSendRequest(u32, const uint16_t *, u32, const void *, u32, u32, u32);
API int WinHttpReceiveResponse(u32, void *);
API int WinHttpQueryHeaders(u32, u32, const uint16_t *, void *, u32 *, u32 *);
API int WinHttpQueryDataAvailable(u32, u32 *);
API int WinHttpReadData(u32, void *, u32, u32 *);
API int WinHttpCloseHandle(u32);
#include "windows_wininet.h"
#include "windows_crack_url.h"
static int http_test(void) {
    u32 session = WinHttpOpen(L"WXE probe", 1, 0, 0, 0);
    if (!session || !WinHttpSetTimeouts(session, 1000, 3000, 5000, 8000))
        return 71;
    u32 connection = WinHttpConnect(session, L"127.0.0.1", 80, 0);
    u32 request = WinHttpOpenRequest(connection, 0, L"/wxe-probe-absent.html", 0, 0, 0, 0);
    u32 n = 4, value;
    if (!request || !WinHttpQueryOption(request, 6, &value, &n) || value != 8000 ||
        WinHttpReceiveResponse(request, 0) || GetLastError() != 12019 ||
        !WinHttpAddRequestHeaders(request, L"X-Wxe-Probe: 1", ~0u, 0x20000000))
        return 72;
    if (!WinHttpSendRequest(request, 0, 0, 0, 0, 0, 0))
        return 73;
    if (!WinHttpReceiveResponse(request, 0))
        return GetLastError();
    if (!WinHttpQueryHeaders(request, 0x20000013, 0, &value, &n, 0) || value != 404)
        return 74;
    if (!WinHttpQueryHeaders(request, 0x20000005, 0, &value, &n, 0) || !value || value > 4096)
        return 75;
    n = 0;
    uint16_t type[128];
    if (WinHttpQueryHeaders(request, 1, 0, 0, &n, 0) || GetLastError() != 122 || n < 10 || n > sizeof(type) ||
        !WinHttpQueryHeaders(request, 65535, L"content-TYPE", type, &n, 0) || type[0] != 't')
        return 76;
    u32 total = 0;
    for (;;) {
        char data[17];
        if (!WinHttpQueryDataAvailable(request, &n))
            return 77;
        if (!n)
            break;
        if (!WinHttpReadData(request, data, sizeof data, &n) || !n || (!total && data[0] != '<') ||
            total + n > value)
            return 78;
        total += n;
    }
    if (total != value || !WinHttpCloseHandle(request) || WinHttpCloseHandle(request) ||
        !WinHttpCloseHandle(connection) || !WinHttpCloseHandle(session))
        return 79;
    return wininet_test();
}
API int InternetCrackUrlA(const char *, u32, u32, void *);
API int InternetCrackUrlW(const uint16_t *, u32, u32, void *);
API u32 CoInternetCreateSecurityManager(void *, void **, u32);
static int url_test(void) {
    // The PE32 layout has a two-byte port at offset 24 and 4-byte pointers.
    const char input[] = "HtTpS://example.org:8443/path?q=1#f";
    u32 parts[15] = {60, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 1, 0, 1};
    if (!InternetCrackUrlA(input, sizeof(input) - 1, 0, parts) || parts[3] != 4 ||
        parts[4] != (u32)(input + 8) || parts[5] != 11 || parts[6] != 8443 ||
        parts[11] != (u32)(input + 24) || parts[12] != 5 || parts[13] != (u32)(input + 29) || parts[14] != 6)
        return 0;
    uint16_t host[32] = {9};
    u32 output[15] = {60, 0, 0, 0, (u32)host, 3};
    if (InternetCrackUrlW(L"http://example.org/test", 0, 0, output) || GetLastError() != 122 ||
        output[5] != 12 || host[0] != 9 || !InternetCrackUrlW(L"http://example.org/test", 0, 0, output) ||
        !text_equal(host, L"example.org") || output[5] != 11 || output[6] != 80 ||
        InternetCrackUrlW(L"http://host:65536/", 0, 0, output) || GetLastError() != 12005)
        return 0;
    void *obj = 0;
    if (CoInternetCreateSecurityManager(0, &obj, 0) || !obj)
        return 0;
    void **v = *(void ***)obj;
    u32(__stdcall * zone)(void *, const uint16_t *, u32 *, u32) = v[5];
    u32(__stdcall * query)(void *, const u32 *, void **) = v[0];
    u32(__stdcall * release)(void *) = v[2];
    u32(__stdcall * policy)(void *, const uint16_t *, u32, u32 *, u32, void *, u32, u32, u32) = v[7];
    u32(__stdcall * identify)(void *, const uint16_t *, unsigned char *, u32 *, uintptr_t) = v[6];
    u32 unknown[] = {0, 0, 0xc0, 0x46000000}, result = 0, bytes = 8;
    void *same = 0;
    unsigned char id[64];
    if (identify(obj, L"file:///C:/a.xsd", id, &bytes, 0) != 0x8007007a || (bytes = sizeof id, 0) ||
        identify(obj, L"file:///C:/a.xsd", id, &bytes, 0) || bytes != 9 || id[0] != 'f' || id[4] != ':' || id[5] || id[8] ||
        (bytes = sizeof id, 0) || identify(obj, L"HTTP://A.org:81/x", id, &bytes, 0) || bytes != 14 || id[5] != 'a' ||
        id[9] != 'g' || id[10] != 3 || id[13])
        return 0;
    if (query(obj, unknown, &same) || same != obj || release(same) != 1 ||
        zone(obj, L"https://example.org", &result, 0) || result != 3 ||
        zone(obj, L"https://example.org", &result, 0x100) || result != 4 ||
        zone(obj, L"file:///C:/Program Files/a b.xsd", &result, 0) || result != 0 ||
        zone(obj, L"C:\\Windows\\win.ini", &result, 0) || result != 0 ||
        zone(obj, L"file://localhost/C:/a", &result, 0) || result != 0 ||
        zone(obj, L"file://server/share/a", &result, 0) || result != 3 ||
        zone(obj, L"\\\\server\\share\\a", &result, 0) || result != 3 ||
        !zone(obj, L"files:///C:/a", &result, 0) || result != 4 ||
        policy(obj, L"https://example.org", 0x1200, &result, 4, 0, 0, 0, 0) != 1 || result != 3 ||
        release(obj) != 0)
        return 0;
    return 1;
}
static int name_test(void) {
    uint16_t a[520], b[520];
    u32 n = 520, h, proxy[4];
    if (!GetComputerNameW(a, &n) || !n || a[n])
        return 0;
    int (__stdcall *physical)(u32, uint16_t *, u32 *) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetComputerNameExW");
    if (!physical || GetComputerNameExW(8, NULL, &n) || GetLastError() != 87)
        return 0;
    for (u32 kind = 0; kind < 4; ++kind) {
        u32 count = 0, cap = 520;
        if (GetComputerNameExW(kind, NULL, &count) || GetLastError() != 234 ||
            !count || count > 520 || !GetComputerNameExW(kind, a, &count) || a[count] ||
            !physical(kind + 4, b, &cap) || count != cap || b[cap] || !text_equal(a, b))
            return 0;
    }
    n = 520;
    if (!GetUserNameW(a, &n) || n < 2 || a[n - 1])
        return 0;
    n = 0;
    if (GetUserNameExW(2, 0, &n) || GetLastError() != 234 || !n || n > 520 || !GetUserNameExW(2, a, &n) ||
        a[n] || !GetModuleHandleExW(6, window_proc, &h) || h != loaded)
        return 0;
    if (WinHttpGetIEProxyConfigForCurrentUser(proxy) || GetLastError() != 2)
        return 0;
    if (SHGetFolderPathW(0, 38, 0, 0, a) || !text_equal(a, L"C:\\Program Files (x86)") ||
        SHGetFolderPathW(0, 37, 0, 0, a) || !text_equal(a, L"C:\\Windows\\SysWOW64"))
        return 0;
    return !_itow_s((int)0x80000000, a, 12, 10) && text_equal(a, L"-2147483648") &&
           !_ui64tow_s(UINT64_MAX, a, 21, 10) && text_equal(a, L"18446744073709551615") &&
           _ui64tow_s(UINT64_MAX, a, 20, 10) == 34 && !*a &&
           IdnToAscii(2, L"bücher.example", -1, a, 520) == 22 && text_equal(a, L"xn--bcher-kva.example") &&
           IdnToUnicode(2, a, -1, b, 520) == 15 && text_equal(b, L"bücher.example") &&
           !IdnToAscii(2, L"a..b", -1, a, 520) && GetLastError() == 123;
}
#include "windows_notify.h"
#include "windows_ui_threads.h"
#include "windows_syslink.h"

#include "windows_properties.h"
static int window_test(void) {
    u32 msg = RegisterWindowMessageW(L"WxeProbeEvent");
    if (msg < 0xc000 || msg > 0xffff || RegisterWindowMessageA("WxeProbeEvent") != msg ||
        RegisterWindowMessageA("WxeAnotherEvent") == msg)
        return 0;
    u32 wc[12] = {48, 0, (u32)window_proc, 0, ~0u, loaded, 0, 0, 0, 0, (u32)L"WXE32Test", 0};
    if (RegisterClassExW(wc) || GetLastError() != 87)
        return 0;
    wc[4] = 9;
    u32 atom = RegisterClassExW(wc);
    if (!atom || RegisterClassExW(wc) || GetLastError() != 1410)
        return 0;
    u32 h = CreateWindowExW(0x80, atom, L"worker", 0, 0, 0, 0, 0, ~2u, 0, loaded, 199);
    u32 (__stdcall *field)(u32, int) = GetProcAddress(GetModuleHandleA("user32.dll"), "GetClassLongW");
    if (!field || !h || field(h, -32) != atom || field(h, -24) != (u32)window_proc ||
        field(h, -16) != loaded || field(h, -18) != 9 || field(h, 0) || GetLastError() != 1413 ||
        !tray_lifecycle(h, LoadIconW(loaded, L"APPICON"), 0))
        return 0;
    u32 (__stdcall *ancestor)(u32, u32) = GetProcAddress(GetModuleHandleA("user32.dll"), "GetAncestor");
    u32 popup = CreateWindowExW(0, atom, L"owned", 0x80000000u, 0, 0, 0, 0, h, 0, loaded, 0);
    int (__stdcall *cp_info)(u32, u32, u32 *) = GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetCPInfoExW");
    u32 info32[136];
    if (!cp_info || !cp_info(0, 0, info32) || info32[0] != 1 || info32[5] != 1252 ||
        !cp_info(65001, 0, info32) || info32[0] != 4 || info32[5] != 65001)
        return 0;
    int (__stdcall *screen)(u32, int *) = GetProcAddress(GetModuleHandleA("user32.dll"), "ClientToScreen");
    int (__stdcall *client)(u32, int *) = GetProcAddress(GetModuleHandleA("user32.dll"), "ScreenToClient");
    int point[2] = {-15, 41};
    if (!screen || !client || !screen(popup, point) || !client(popup, point) || point[0] != -15 || point[1] != 41)
        return 0;
    u32 (__stdcall *find)(u32, const uint16_t *) = GetProcAddress(GetModuleHandleA("user32.dll"), "FindWindowW");
    if (!find || find(atom, L"worker") || find(atom, L"OWNED") != popup ||
        find((u32)L"wxe32test", 0) != popup || find(0, L"owned") != popup)
        return 0;
    if (!test_properties(h, popup)) return 0;
    int (__stdcall *touch)(u32, u32) = GetProcAddress(GetModuleHandleA("user32.dll"), "RegisterTouchHitTestingWindow");
    if (!touch || !touch(popup, 1) || !touch(popup, 2) || !touch(popup, 0) || touch(h, 3) || GetLastError() != 87)
        return 0;
    if (!ancestor || !popup || ancestor(h, 2) != h || ancestor(popup, 1) != 1 ||
        ancestor(popup, 2) != popup || ancestor(popup, 3) != h || !DestroyWindow(popup) ||
        ancestor(popup, 2) || GetLastError() != 1400 || touch(popup, 1) || GetLastError() != 1400)
        return 0;
    u32 peer = CreateWindowExW(0, wc[10], L"peer", 0, 0, 0, 0, 0, ~2u, 0, loaded, 0);
    u32 listener_user = GetModuleHandleA("user32.dll");
    int (__stdcall *unicode)(u32) = GetProcAddress(listener_user, "IsWindowUnicode");
    if (!unicode || !unicode(peer) || unicode(0) || GetLastError() != 1400)
        return 0;
    int (__stdcall *listen)(u32) = GetProcAddress(listener_user, "AddClipboardFormatListener");
    int (__stdcall *unlisten)(u32) = GetProcAddress(listener_user, "RemoveClipboardFormatListener");
    u32 (__stdcall *sequence)(void) = GetProcAddress(listener_user, "GetClipboardSequenceNumber");
    if (!listen || !unlisten || !sequence || !sequence() || listen(0) || GetLastError() != 1400 ||
        !listen(peer) || listen(peer) || !unlisten(peer) || unlisten(peer) || !listen(peer))
        return 0;
    u32 wts = LoadLibraryExA("wtsapi32.dll", 0, 0x800);
    int (__stdcall *watch)(u32, u32) = GetProcAddress(wts, "WTSRegisterSessionNotification");
    int (__stdcall *unwatch)(u32) = GetProcAddress(wts, "WTSUnRegisterSessionNotification");
    if (!wts || !watch || !unwatch || !watch(h, 0) || unwatch(peer) || !unwatch(h) ||
        unwatch(h) || watch(0, 0) || GetLastError() != 1400)
        return 0;
    u32 delivery[7] = {peer, 0x401}, quit[7] = {h, 0x12};
    if (IsDialogMessageW(h, 0) || IsDialogMessageW(h, quit) || IsDialogMessageW(h, delivery) ||
        dispatched || !IsDialogMessageW(peer, delivery) || dispatched != 1)
        return 0;
    if (!peer || GetWindowLongW(peer, 0) || SetWindowLongA(peer, 0, 0x90000007) ||
        GetWindowLongW(peer, 0) != 0x90000007 || GetWindowLongW(h, 0) != 0xabcde123 ||
        SetWindowLongA(h, 5, 0x44332211) || GetWindowLongW(h, 4) != 0x33221100 ||
        SetWindowLongW(h, 6, 9) || GetLastError() != 1413 || GetWindowLongA(h, 5) != 0x44332211 ||
        GetWindowLongW(h, 0x7fffffff) || GetLastError() != 1413 || !DestroyWindow(peer) || unlisten(peer))
        return 0;
    u32 pending[7];
    if (!h || GetWindowLongW(h, -4) != (u32)window_proc || GetWindowLongA(h, -6) != loaded ||
        GetWindowLongW(h, -8) != ~2u || GetWindowLongA(h, -20) != 0x80 ||
        GetWindowLongA(h, -21) != 0xa1234567 || SetWindowLongA(h, -21, 199) != 0xa1234567 ||
        GetWindowLongW(h, -21) != 199 || GetWindowLongW(h, 8) || GetLastError() != 1413 ||
        SetWindowLongW(h, -16, 1) || GetLastError() || GetWindowLongW(h, -16) != 1 ||
        SetWindowLongW(h, -16, 0) != 1)
        return 0;
    if (!h || !PostMessageW(h, 0x400, 7, 10) || MsgWaitForMultipleObjectsEx(0, 0, 0, 8, 0) ||
        !PeekMessageW(pending, h, 0, 0, 0) || pending[1] != 0x400 ||
        MsgWaitForMultipleObjectsEx(0, 0, 0, 8, 0) != 258 || MsgWaitForMultipleObjectsEx(0, 0, 0, 8, 4) ||
        GetMessageW(pending, h, 0, 0) != 1 || DispatchMessageW(pending) != 17 ||
        PeekMessageW(pending, h, 0, 0, 1))
        return 0;
    return h && messages == 7 && SendMessageW(h, 0x400, 3, 7) == 10 &&
           !UnregisterClassW((const uint16_t *)atom, loaded) && GetLastError() == 1412 && DestroyWindow(h) &&
           messages == 15 && !GetWindowLongW(h, -21) && GetLastError() == 1400 &&
           UnregisterClassW(L"WXE32Test", loaded) && !UnregisterClassW(L"WXE32Test", loaded) &&
           GetLastError() == 1411 && RegisterClassExW(wc) == atom &&
           UnregisterClassW((const uint16_t *)atom, loaded);
}
API void GetLocalTime(uint16_t *);
API void GetSystemTime(uint16_t *);
API u32 GetTimeZoneInformation(int *);
API int SystemTimeToFileTime(const uint16_t *, int64_t *);
API int FileTimeToSystemTime(const int64_t *, uint16_t *);
API int TzSpecificLocalTimeToSystemTime(const int *, const uint16_t *, uint16_t *);
API int SystemTimeToTzSpecificLocalTime(const int *, const uint16_t *, uint16_t *);
API int QueryUnbiasedInterruptTime(uint64_t *);
static int calendar_test(void) {
    uint16_t date[8] = {1970, 1, 0, 1}, out[8];
    int64_t ticks;
    uint64_t uptime;
    int zone[43];
    if (!SystemTimeToFileTime(date, &ticks) || ticks != 116444736000000000LL ||
        !FileTimeToSystemTime(&ticks, out) || out[2] != 4 || GetTimeZoneInformation(zone) || zone[0])
        return 0;
    date[0] = 1900;
    date[1] = 2;
    date[3] = 29;
    if (SystemTimeToFileTime(date, &ticks) || GetLastError() != 87)
        return 0;
    date[0] = 2000;
    date[4] = 23;
    date[7] = 999;
    zone[0] = 90;
    if (!TzSpecificLocalTimeToSystemTime(zone, date, out) || out[1] != 3 || out[3] != 1 || out[4] ||
        out[5] != 30 || out[7] != 999 || !SystemTimeToTzSpecificLocalTime(zone, out, date) || date[3] != 29 ||
        date[4] != 23 || date[7] != 999)
        return 0;
    GetLocalTime(date);
    GetSystemTime(out);
    return date[0] >= 1970 && out[0] >= 1970 && QueryUnbiasedInterruptTime(&uptime) && uptime;
}
static int status_test(void) {
    uint16_t buf[260];
    u32 power[3], sid[4], n = 0, h;
    uint64_t now = 0;
    int member;
    GetSystemTimePreciseAsFileTime(&now);
    return now && calendar_test() && GetSystemPowerStatus(power) && (power[0] & 255) == 255 &&
           K32GetModuleFileNameExW(~0u, 0, buf, 260) > 0 && !SHGetFolderPathW(0, 35, 0, 0, buf) &&
           buf[0] == 'C' && buf[3] == 'P' && !OpenThreadToken(~1u, 8, 0, &h) && GetLastError() == 1008 &&
           RevertToSelf() && !CreateWellKnownSid(26, 0, 0, &n) && GetLastError() == 122 && n == 16 &&
           CreateWellKnownSid(26, 0, sid, &n) && sid[2] == 32 && sid[3] == 544 &&
           CheckTokenMembership(0, sid, &member) && IsUserAnAdmin() == member &&
           CreateWellKnownSid(1, 0, sid, &n) && n == 12 && CheckTokenMembership(0, sid, &member) && member;
}
API int GetUserGeoID(u32);
API int IsValidLocale(u32, u32);
API int ResolveLocaleName(const uint16_t *, uint16_t *, int);
API int EnumSystemLocalesW(int(__stdcall *)(uint16_t *), u32);
API int EnumSystemLocalesEx(int(__stdcall *)(uint16_t *, u32, intptr_t), u32, intptr_t, void *);
static unsigned locale_count;
static int __stdcall first_locale(uint16_t *id) {
    locale_count += text_equal(id, L"00000409") ? 1 : 100;
    return 0;
}
static int __stdcall count_locales(uint16_t *name, u32 flags, intptr_t param) {
    unsigned *count = (unsigned *)param;
    *count += flags == 0x11 && name[0] && name[1] && !name[2] ? 1 : 100;
    return *count < 3;
}
static int profile_test(void) {
    uint16_t path[96];
    if (GetEnvironmentVariableW(L"programfiles", path, 96) != 22 ||
        !text_equal(path, L"C:\\Program Files (x86)") ||
        ExpandEnvironmentStringsW(L"%ProgramW6432%\\bin", path, 96) != 21 ||
        !text_equal(path, L"C:\\Program Files\\bin") ||
        !ExpandEnvironmentStringsW(L"%commonprogramfiles%", path, 96) ||
        !text_equal(path, L"C:\\Program Files (x86)\\Common Files") ||
        !SetEnvironmentVariableW(L"WxeCase", L"A") || !SetEnvironmentVariableW(L"WXECASE", L"Z") ||
        GetEnvironmentVariableW(L"wxecase", path, 96) != 1 || !text_equal(path, L"Z") ||
        !SetEnvironmentVariableW(L"wxecase", 0) || GetEnvironmentVariableW(L"WxeCase", path, 96) ||
        GetLastError() != 203 || ExpandEnvironmentStringsW(L"%WxeCase%", path, 96) != 10 ||
        !text_equal(path, L"%WxeCase%"))
        return 0;
    uint64_t kib = ~0ULL;
    if (!test_memory_status(GetModuleHandleA("kernel32.dll")) || GetPhysicallyInstalledSystemMemory(0) || GetLastError() != 87)
        return 0;
    if (GetPhysicallyInstalledSystemMemory(&kib)) {
        if (kib == ~0ULL || !kib)
            return 0;
        char report[] = "WXE32_RAM_KIB=0000000000000000\n";
        for (int i = 0; i < 16; ++i) {
            report[sizeof(report) - 3 - i] = "0123456789abcdef"[kib & 15];
            kib >>= 4;
        }
        u32 written;
        if (!WriteFile(GetStdHandle(-11), report, sizeof(report) - 1, &written, 0) ||
            written != sizeof(report) - 1)
            return 0;
    } else if (GetLastError() != 13 || kib != ~0ULL)
        return 0;
    u32 p, sys, info[9] = {0}, value = 0;
    uint16_t buf[8];
    unsigned count = 0;
    if (GetUserGeoID(99) != -1 || GetLastError() != 87 || !IsValidLocale(0x407, 1) ||
        IsValidLocale(0xffff, 2) || ResolveLocaleName(L"de", buf, 8) != 6 || !text_equal(buf, L"de-DE") ||
        !EnumSystemLocalesW(first_locale, 2) || locale_count != 1 || EnumSystemLocalesW(first_locale, 3) ||
        GetLastError() != 1004 || !EnumSystemLocalesEx(count_locales, 16, (intptr_t)&count, 0) || count != 3)
        return 0;
    GetSystemInfo(info);
    char str[6] = "12";
    buf[4] = 0xcafe;
    if (!GetStringTypeA(0x407, 1, "A3 \xdf", 4, buf) || !(buf[0] & 1) || !(buf[1] & 4) ||
        !(buf[2] & 8) || !(buf[3] & 2) || buf[4] != 0xcafe ||
        !GetStringTypeExA(0x409, 1, "a", -1, buf) || !(buf[1] & 32) ||
        GetStringTypeA(0x407, 1, "a", 0, buf) || GetLastError() != 87 ||
        GetStringTypeExA(0x407, 0, "a", 1, buf) || GetLastError() != 1004)
        return 0;
    if (!GetStringTypeW(1, L"A3 ß", -1, buf) || !(buf[0] & 1) || !(buf[1] & 4) || !(buf[2] & 8) ||
        !(buf[3] & 2) || !(buf[4] & 32) ||
        LCMapStringEx(L"de-DE", 0x200, L"fünf", -1, buf, 8, 0, 0, 0) != 5 || buf[0] != 'F' ||
        buf[1] != 0xdc || buf[4] || LCMapStringEx(0, 0x100, buf, 4, buf, 3, 0, 0, 0) || GetLastError() != 122)
        return 0;
    u32 (__stdcall *lower_buffer)(uint16_t *, u32) =
        GetProcAddress(GetModuleHandleA("user32.dll"), "CharLowerBuffW");
    uint16_t counted[] = {'A', 0, 0xdc, 'Z'};
    if (!lower_buffer || lower_buffer(counted, 3) != 3 || counted[0] != 'a' || counted[1] ||
        counted[2] != 0xfc || counted[3] != 'Z' || lower_buffer(counted, 0)) return 0;
    static struct { u32 mask, relation; uint64_t data[2]; } rows[34 + 8 * 32]; // caches follow, see windows_caches.c
    u32 bytes = 0, cores = 0;
    if (GetLogicalProcessorInformation(rows, 0) || GetLastError() != 87 ||
        GetLogicalProcessorInformation(0, &bytes) || GetLastError() != 122 ||
        bytes < (info[5] + 2) * 24 || bytes % 24 || bytes > sizeof rows ||
        !GetLogicalProcessorInformation(rows, &bytes))
        return 0;
    for (u32 i = 0; i < info[5]; ++i) {
        if (rows[i].relation || rows[i].mask != (1u << i) || rows[i].data[0] || rows[i].data[1])
            return 0;
        cores |= rows[i].mask;
    }
    if (cores != info[4] || rows[info[5]].mask != cores || rows[info[5]].relation != 1 ||
        rows[info[5]+1].mask != cores || rows[info[5]+1].relation != 3)
        return 0;
    u32 affinity_thread = 0;
    if (!DuplicateHandle(~0u, ~1u, ~0u, &affinity_thread, 0, 0, 2) ||
        SetThreadAffinityMask(affinity_thread, 1) != cores ||
        SetThreadAffinityMask(affinity_thread, cores) != 1 || !CloseHandle(affinity_thread) ||
        SetThreadAffinityMask(affinity_thread, cores) || GetLastError() != 6)
        return 0;
    return GetProcessAffinityMask(~0u, &p, &sys) && p && p == sys && sys == info[4] &&
           SetProcessAffinityMask(~0u, p) && !SetProcessAffinityMask(~0u, 0) && GetLastError() == 87 &&
           !SetProcessAffinityMask(0, p) && GetLastError() == 6 &&
           SetThreadAffinityMask(~1u, p) == p && !SetThreadAffinityMask(~1u, 0) && GetLastError() == 87 &&
           !SetThreadAffinityMask(0, p) && GetLastError() == 6 &&
           SetThreadAffinityMask(~1u, 1) == p && SetThreadAffinityMask(~1u, p) == 1 &&
           SetProcessAffinityMask(~0u, 1) && GetProcessAffinityMask(~0u, &p, &sys) &&
           p == 1 && sys == info[4] && SetProcessAffinityMask(~0u, sys) &&
           GetLocaleInfoEx(0, 0x5c, 0, 0) == 6 && GetLocaleInfoEx(L"en-US", 0x5c, buf, 6) == 6 &&
           buf[3] == 'U' && GetLocaleInfoEx(L"de-DE", 0x20000001, (uint16_t *)&value, 2) == 2 &&
           value == 0x407 && GetLocaleInfoEx(L"en-US", 0x20000070, (uint16_t *)&value, 2) == 2 &&
           !value && GetLocaleInfoEx(L"de-DE", 0x70, buf, 2) == 2 && buf[0] == '0' && !buf[1] &&
           !GetLocaleInfoEx(0, 0x5c, buf, 5) && GetLastError() == 122 &&
           strncat_s(str, sizeof str, "3456", ~0u) == 80 && str[4] == '5' && !str[5] &&
           strncat_s(str, sizeof str, "6", 1) == 34 && !*str;
}
static int sync_test(void) {
    u32 a = CreateEventExW(0, 0, 1, 0x1f0003), b = CreateEventExW(0, 0, 2, 0x100002);
    u32 items[2] = {a, b};
    if (!a || !b || a == b || WaitForMultipleObjects(2, items, 1, 0) != 258 ||
        WaitForMultipleObjects(2, items, 0, 0) != 1 || !SetEvent(a) || !SetEvent(b) ||
        WaitForMultipleObjects(2, items, 1, 0) ||
        WaitForSingleObject(b, 0) != 258 || !SetEvent(a) || WaitForSingleObject(a, 0) ||
        WaitForSingleObject(a, 0) || !ResetEvent(a) || WaitForSingleObject(a, 0) != 258 || !CloseHandle(a) ||
        SetEvent(a) || !CloseHandle(b))
        return 0;
    a = CreateMutexW(0, 1, L"Local\\WxeI386");
    b = CreateMutexExW(0, L"Local\\WxeI386", 0, 0x100000);
    if (!a || !b || GetLastError() != 183)
        return 0;
    u32 restricted = OpenMutexW(1, 0, L"WxeI386");
    u32 allowed = OpenMutexA(0x100000, 0, "Local\\WxeI386");
    if (!restricted || !allowed || WaitForSingleObject(restricted, 0) != UINT32_MAX ||
        GetLastError() != 5 || WaitForSingleObject(allowed, 0) || !ReleaseMutex(allowed) ||
        !CloseHandle(restricted) || !CloseHandle(allowed))
        return 0;
    if (WaitForSingleObject(b, 0) || !ReleaseMutex(b) || !ReleaseMutex(a) || ReleaseMutex(a) ||
        !CloseHandle(b) || !CloseHandle(a) || OpenMutexA(0x100000, 0, "WxeI386") || GetLastError() != 2)
        return 0;
    int prev = -1;
    a = CreateSemaphoreW(0, 0, 1, 0);
    if (!a || WaitForSingleObject(a, 0) != 258 || !ReleaseSemaphore(a, 1, &prev) || prev ||
        ReleaseSemaphore(a, 1, &prev) || WaitForSingleObject(a, 0) || !CloseHandle(a))
        return 0;
    u32 bytes, key, over = 19;
    a = CreateIoCompletionPort(~0u, 0, 0, 0);
    return a && !GetQueuedCompletionStatus(a, &bytes, &key, &over, 0) && GetLastError() == 258 && !over &&
           PostQueuedCompletionStatus(a, 9, 15, 0x1234) && PostQueuedCompletionStatus(a, 0, 4, 0) &&
           GetQueuedCompletionStatus(a, &bytes, &key, &over, 1) && bytes == 9 && key == 15 &&
           over == 0x1234 && GetQueuedCompletionStatus(a, &bytes, &key, &over, 0) && !bytes && key == 4 &&
           !over && CloseHandle(a) && !PostQueuedCompletionStatus(a, 1, 2, 3) && GetLastError() == 6;
}
static int token_test(void) {
    u32 h, n = 0, buf[36];
    if (GetTokenInformation((u32)-4, 25, 0, 0, &n) || GetLastError() != 122 || n != 20 ||
        !GetTokenInformation((u32)-4, 25, buf, n, &n) || buf[0] != (u32)(buf + 2) || buf[1] != 0x60 ||
        buf[2] != 0x101 || buf[3] != 0x10000000 || (buf[4] != 0x2000 && buf[4] != 0x3000) ||
        !GetTokenInformation((u32)-6, 29, buf, 4, &n) || n != 4 || buf[0])
        return 0;
    if (!OpenProcessToken(~0u, 0x28, &h) || !CloseHandle(h) || OpenProcessToken(~0u, 0x208, &h) ||
        GetLastError() != 5 || !OpenProcessToken(~0u, 8, &h) ||
        GetTokenInformation(h, 1, 0, 0, &n) || GetLastError() != 122 || n != 24 ||
        !GetTokenInformation(h, 1, buf, n, &n) || buf[0] != (u32)(buf + 2))
        return 0;
    u32 uid = buf[5], user[4];
    __builtin_memcpy(user, buf + 2, sizeof user);
    u32 logon = GetTokenInformation(h, 28, buf, sizeof buf, &n); // part of a logon session
    if (!logon && GetLastError() != 1168) return 0;
    const unsigned char auth[] = {0, 0, 0, 0, 0, 22};
    void *s = 0;
    if (!AllocateAndInitializeSid(auth, 2, 1, uid, 0, 0, 0, 0, 0, 0, &s) || !EqualSid(s, user) ||
        FreeSid(s) || !GetTokenInformation(h, 2, buf, sizeof buf, &n) || buf[0] != (uid ? 3u : 4u) + 2 * logon ||
        n != buf[0] * 24 - 4 || buf[n / 4 - 6] != 0x101 ||
        buf[n / 4 - 5] != 5u << 24 || buf[n / 4 - 4] != 11 ||
        // Whoever logs on at the screen is INTERACTIVE, S-1-5-4, as on Windows
        (logon && (buf[n / 4 - 9] != 0x101 || buf[n / 4 - 8] != 5u << 24 || buf[n / 4 - 7] != 4)) ||
        !CloseHandle(h) || GetTokenInformation(h, 1, buf, sizeof buf, &n) || GetLastError() != 6)
        return 0;
    u32 dup, denied = 1;
    return OpenProcessToken(~0u, 0x2000a, &h) && !DuplicateToken(h, 3, &dup) &&
           GetLastError() == 1346 && !dup && DuplicateToken(h, 2, &dup) &&
           GetTokenInformation(dup, 9, buf, 4, &n) && buf[0] == 2 &&
           GetTokenInformation(dup, 1, buf, sizeof buf, &n) && buf[5] == uid &&
           !DuplicateToken(dup, 2, &denied) && GetLastError() == 5 && !denied &&
           CloseHandle(dup) && DuplicateToken(h, 1, &dup) &&
           GetTokenInformation(dup, 9, buf, 4, &n) && buf[0] == 1 &&
           CloseHandle(h) && GetTokenInformation(dup, 8, buf, 4, &n) && buf[0] == 2 && CloseHandle(dup);
}
static int list_test(void) {
    uint64_t head, a = 0, b = 0;
    InitializeSListHead(&head);
    return !InterlockedPushEntrySList(&head, &a) && InterlockedPushEntrySList(&head, &b) == &a &&
           QueryDepthSList(&head) == 2 && InterlockedPopEntrySList(&head) == &b &&
           InterlockedFlushSList(&head) == &a && !QueryDepthSList(&head) && !InterlockedPopEntrySList(&head);
}
#include "windows_copyfile.h"
#include "windows_thread_files.h"
#include "windows_actctx.h"
#include "windows_ucrt_strings.h"
#include "windows_sddl.h"
#include "windows_named_events.h"
#include "windows_heap_size.h"
#include "windows_rpc.h"
#include "windows_ucrt_files.h"

static int file_test(void) {
    uint16_t dir[260], a[260], b[260];
    if (!GetCurrentDirectoryW(260, dir) || !SetCurrentDirectoryW(L"C:\\Windows") ||
        GetFullPathNameW(L"c:.", 260, a, 0) != 10 || !text_equal(a, L"C:\\Windows") ||
        GetFullPathNameW(L"C:x", 260, a, 0) != 12 || !text_equal(a, L"C:\\Windows\\x") ||
        GetFullPathNameW(L"C:\\x", 260, a, 0) != 4 || !text_equal(a, L"C:\\x") ||
        !SetCurrentDirectoryW(dir))
        return 54;
    uint16_t *parts[2] = {0, b};
    const uint16_t *name = L"C:\\folder\\..\\x.txt";
    if (GetFullPathNameW(name, 0, 0, parts) != 9 || parts[0] || GetFullPathNameW(name, 260, a, parts) != 8 ||
        parts[0] != a + 3 || parts[1] != b || !text_equal(a, L"C:\\x.txt"))
        return 54;
    uint64_t avail, total, free_bytes, len;
    if (GetDriveTypeW(L"C:\\") != 3 || GetDriveTypeA("c:\\") != 3 ||
        GetDriveTypeW(0) != 3 || GetDriveTypeW(L"\\\\?\\C:\\") != 3 ||
        GetDriveTypeA("Q:\\") != 1 || GetDriveTypeW(L"\\\\server\\share\\") != 1)
        return 186;
    if (!GetTempPathW(260, dir) || !GetDiskFreeSpaceExW(dir, &avail, &total, &free_bytes) || !total ||
        free_bytes > total || avail > free_bytes)
        return 52;
    uint32_t sectors, sector_size, clusters, capacity;
    if (!GetDiskFreeSpaceW(L"C:\\", &sectors, &sector_size, &clusters, &capacity) ||
        !sectors || !sector_size || clusters > capacity || (uint64_t)capacity * sectors * sector_size != total ||
        !GetDiskFreeSpaceA(NULL, &sectors, NULL, NULL, NULL) || GetDiskFreeSpaceW(L"Q:\\", NULL, NULL, NULL, &capacity))
        return 52;
    if (!GetTempFileNameW(dir, L"WXE", 0, a) || !GetTempFileNameW(dir, L"WXE", 0, b))
        return 53;
    if (MoveFileExW(a, b, 0) || GetLastError() != 183 || !DeleteFileW(b) || !MoveFileExW(a, b, 0))
        return 54;
    if (!GetLongPathNameW(b, a, 260) || !text_equal(a, b))
        return 54;
    u32 h = CreateFileW(b, 0x40000000, 0, 0, 3, 0, 0), n = 0;
    if (h == ~0u || SetFilePointer(h, -1, 0, 2) != ~0u || GetLastError() != 131 ||
        SetFilePointer(h, 0, 0, 1) != 0 || !WriteFile(h, "test", 4, &n, 0) || n != 4 || !CloseHandle(h))
        return 55;
    if (!GetTempFileNameW(dir, L"WXE", 0, a) ||
        ReplaceFileW(a, b, 0, 0, 0, a) || GetLastError() != 87 ||
        ReplaceFileW(a, b, 0, 8, 0, 0) || GetLastError() != 50 ||
        !ReplaceFileW(a, b, 0, 1, 0, 0) ||
        CreateFileW(b, 0x80000000, 1, 0, 3, 0, 0) != ~0u || GetLastError() != 2 ||
        !MoveFileExW(a, b, 0))
        return 55;
    u32 record[592 / 4];
    if (FindFirstFileExW(b, 2, record, 0, 0, 0) != ~0u || GetLastError() != 87 ||
        FindFirstFileExW(b, 0, record, 2, 0, 0) != ~0u || GetLastError() != 50)
        return 56;
    h = FindFirstFileExW(b, 1, record, 0, 0, 2);
    if (h == ~0u || record[8] != 4 || !record[11] || record[141] || FindNextFileW(h, record) ||
        GetLastError() != 18 || !FindClose(h))
        return 56;
    h = CreateFileW(b, 0x80000000, 1, 0, 3, 0, 0);
    if (h == ~0u || !GetFileSizeEx(h, &len) || len != 4 || !CloseHandle(h))
        return 56;
    // FILE_APPEND_DATA without FILE_WRITE_DATA must ignore a seek before writing.
    u32 (__stdcall *nt_write)(u32, u32, void *, void *, u32 *, const void *, u32,
                              const int64_t *, const u32 *) =
        GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtWriteFile");
    u32 io[2] = {1, 0};
    char content[6];
    if (!nt_write || CreateFileW(b, 0x120114, 7, 0, 5, 0, 0) != ~0u || GetLastError() != 5)
        return 57;
    h = CreateFileW(b, 0x120114, 7, 0, 4, 0, 0);
    if (h == ~0u || SetFilePointer(h, 0, 0, 0) ||
        SetEndOfFile(h) || GetLastError() != 5 ||
        nt_write(h, 0, NULL, NULL, io, "1", 1, NULL, NULL) || io[0] || io[1] != 1 ||
        SetFilePointer(h, 0, 0, 0) || !WriteFile(h, "2", 1, &n, 0) || n != 1 ||
        !CloseHandle(h)) return 57;
    h = CreateFileW(b, 0x80000000, 1, 0, 3, 0, 0);
    if (h == ~0u || !GetFileSizeEx(h, &len) || len != sizeof content ||
        !ReadFile(h, content, sizeof content, &n, 0) || n != sizeof content ||
        !CloseHandle(h) || !DeleteFileW(b)) return 57;
    for (unsigned i = 0; i < sizeof content; ++i)
        if (content[i] != "test12"[i]) return 57;
    return 0;
}
static int format_test(void) {
    char text[64];
    uint16_t wide[16];
    const char expected[] = "v17 0x001f -4294967296 ABC %";
    const u32 args[] = {17, 31, 0, 0xffffffff, (u32)L"ABCD"};
    if (__stdio_common_vsprintf_s(0, text, sizeof text, "v%u %#06x %I64d %.3ls %%", 0, args) !=
        sizeof expected - 1)
        return 0;
    for (unsigned i = 0; i < sizeof expected; i++)
        if (text[i] != expected[i])
            return 0;
    if (__stdio_common_vsprintf_s(0, text, 2, "%u", 0, args) != -1 || *text)
        return 0;
    if (__stdio_common_vsnprintf_s(0, text, 2, ~0u, "%u", 0, args) != -1 || text[0] != '1' || text[1])
        return 0;
    return __stdio_common_vswprintf_s(4, wide, 16, L"%s!", 0, args + 4) == 5 && wide[0] == 'A' &&
           wide[4] == '!' && !wide[5];
}
static int pipe_test(void) {
    u32 r, w, flags = 0, n = 0, buf = 0, word = 12345678, attrs[] = {12, 0, 1};
    u32 thread = 0, copy = 0;
    if (!DuplicateHandle(~0u, ~1u, ~0u, &thread, 0, 1, 2) ||
        !GetHandleInformation(thread, &flags) || flags != 1 ||
        !DuplicateHandle(~0u, thread, ~0u, &copy, 0, 0, 2) ||
        !GetHandleInformation(copy, &flags) || flags ||
        !SetHandleInformation(thread, 1, 0) || !GetHandleInformation(thread, &flags) || flags ||
        !CloseHandle(copy) || !CloseHandle(thread))
        return 0;
    u32 (__stdcall *dos_error)(u32) =
        GetProcAddress(GetModuleHandleA("ntdll.dll"), "RtlNtStatusToDosError");
    if (!dos_error || dos_error(0) || dos_error(0xc0000008) != 6 ||
        dos_error(0xc0000034) != 2 || dos_error(0xc0000022) != 5 ||
        dos_error(0x80070057) != 87 || dos_error(0xd00000bb) != 50 ||
        dos_error(0xcfffffff) != 317) return 0;
    u32 (__stdcall *nt_write)(u32, u32, void *, void *, u32 *, const void *, u32,
                              const int64_t *, const u32 *) =
        GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtWriteFile");
    u32 io[3] = {1, 0, 123};
    if (!nt_write || !CreatePipe(&r, &w, attrs, 0) ||
        nt_write(w, 1, NULL, NULL, io, &word, 4, NULL, NULL) != 0xc00000bb ||
        nt_write(w, 0, NULL, NULL, io, &word, 4, NULL, NULL) || io[0] || io[1] != 4 ||
        io[2] != 123 || !ReadFile(r, &buf, 4, &n, 0) || n != 4 || buf != word ||
        !CloseHandle(w) || !CloseHandle(r)) return 0;
    if (!CreatePipe(&r, &w, attrs, 0) || r == w || r < 3 || GetFileType(r) != 3 ||
        !GetHandleInformation(r, &flags) || flags != 1 || !SetHandleInformation(r, 1, 0) ||
        !GetHandleInformation(r, &flags) || flags || !WriteFile(w, &word, 4, &n, 0) || n != 4 ||
        !CloseHandle(w) || !ReadFile(r, &buf, 4, &n, 0) || n != 4 || buf != word ||
        ReadFile(r, &buf, 4, &n, 0) || n || GetLastError() != 109 || !CloseHandle(r) ||
        GetHandleInformation(r, &flags))
        return 0;
    return 1;
}
API u32 GetAdaptersInfo(void *, u32 *);
static int winsock_test(void) {
    u32 record[161], size = 0;
    record[0] = record[160] = 0x12345678;
    if (GetAdaptersInfo(0, &size) != 111 || size != 640 || GetAdaptersInfo(record, 0) != 87)
        return 0;
    size--;
    if (GetAdaptersInfo(record, &size) != 111 || size != 640 || record[0] != 0x12345678 ||
        GetAdaptersInfo(record, &size) || record[0] || !record[2] || record[100] != 6 ||
        !record[103] || !record[108] || record[160] != 0x12345678)
        return 0;
    u32 data[101], policy = 4, flags = 0;
    data[100] = 0x12345678;
    if (!SetDefaultDllDirectories(0x1000) || !SetProcessMitigationPolicy(10, &policy, 4) ||
        !GetProcessMitigationPolicy(~0u, 10, &flags, 4) || flags != 4 ||
        LoadLibraryExA("ws2_32.dll", 0, 0x200) || GetLastError() != 126)
        return 0;
    u32 dll = LoadLibraryExA("ws2_32.dll", 0, 0x800);
    if (!dll || !GetProcAddress(dll, (const char *)115) ||
        GetProcAddress(dll, (const char *)115) != GetProcAddress(dll, "WSAStartup") ||
        WSAStartup(0x202, data) || data[0] != 0x02020202 || !data[1] || data[99] || data[100] != 0x12345678)
        return 0;
    WSASetLastError(10022);
    return WSAGetLastError() == 10022 && !WSACleanup() && WSACleanup() == -1 && WSAGetLastError() == 10093;
}
int mainCRTStartup(void) {
    u32 *teb;
    unsigned short selector;
    __asm__ volatile("movl %%fs:0x18,%0" : "=r"(teb));
    __asm__ volatile("movw %%cs,%0" : "=r"(selector));
    if (selector != 0x1b || !loaded || loaded == 0x400000 || loaded != GetModuleHandleA(0))
        return 1;
    if (!teb[8] || teb[8] != GetCurrentProcessId() || teb[9] != GetCurrentThreadId())
        return 2;
    if (CompareStringW(0x409, 1, L"Test", -1, L"test!", 4) != 2 ||
        CompareStringW(0x400, 0, L"Z", 1, L"a", 1) != 3 ||
        CompareStringW(0x7f, 0, L"a", 1, L"b", 1) != 1 ||
        CompareStringW(0xffff, 0, L"Z", 1, L"a", 1) || GetLastError() != 87 ||
        CompareStringW(0, 0x80000000, L"A", 1, L"a", 1) || GetLastError() != 1004)
        return 181;
    u32 session = ~0u;
    if (ProcessIdToSessionId(0, &session) || session != ~0u || ProcessIdToSessionId(teb[8], 0) ||
        !ProcessIdToSessionId(teb[8], &session) || session != ((u32 *)teb[12])[0x1d4 / 4])
        return 2;
    if (!test_station(session) || !test_ansi_queries()) return 2;
    if (GetConsoleCP() != 65001 || GetConsoleOutputCP() != 65001) return 248;
    if (!test_address_wait()) return 247;
    if (!test_thread_yield() || !test_thread_power()) return 245;
    if (((u32 *)teb[12])[2] != loaded || !*GetCommandLineA())
        return 3;
    int (__stdcall *wow2)(u32, uint16_t *, uint16_t *) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "IsWow64Process2");
    uint16_t process_machine = 1, native_machine = 0;
    if (!wow2 || !wow2(~0u, &process_machine, &native_machine) ||
        process_machine != 0x14c || native_machine != 0x8664 ||
        !wow2(~0u, &process_machine, NULL) ||
        wow2(~0u, NULL, NULL) || GetLastError() != 87 ||
        wow2(0, &process_machine, &native_machine) || GetLastError() != 6)
        return 212;
    int wow = 0;
    if (!IsWow64Process(~0u, &wow) || !wow || !IsProcessorFeaturePresent(10))
        return 4;
    u32 h = GetProcessHeap();
    u32 *p = HeapAlloc(h, 8, 4096);
    if (!p || p[1023])
        return 5;
    p[1023] = 0x89abcd;
    SetLastError(123);
    Sleep(20);
    if (GetLastError() != 123 || tls()[1] != 77 || p[1023] != 0x89abcd)
        return 6;
    if (!HeapFree(h, 0, p))
        return 7;
    u32(__stdcall * id)(void) = GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetCurrentThreadId");
    if (!id || id() != teb[9])
        return 8;
    u32 slot = TlsAlloc();
    if (slot == ~0u || TlsGetValue(slot) || GetLastError() || !TlsSetValue(slot, teb))
        return 10;
    Sleep(20);
    if (TlsGetValue(slot) != teb || !TlsFree(slot) || TlsGetValue(slot) || GetLastError() != 87)
        return 11;
    if (_configure_narrow_argv(1) || _configure_wide_argv(1))
        return 12;
    char **av = *__p___argv();
    uint16_t **wv = *__p___wargv();
    if (*__p___argc() == 2 && av && av[1]) {
        if (av[1][0] == 'w' && av[1][1] == 'a')
            return sync_test() ? 0 : 99;
        if (av[1][0] == 'q')
            return 80;
        if (av[1][0] == 'z')
            return run_service_probe();
        if (av[1][0] == 'J') {
            Sleep(300);
            return 42;
        }
        if (av[1][0] == 'j')
            return ndr_child();
        if (av[1][0] == 'k')
            return atom_cross(ATOM_READ) ? 80 : 81;
        if (av[1][0] == 'x')
            return semaphore_child() ? 80 : 81;
        if (av[1][0] == 'p') {
            // These must never appear in the six-byte stdout/stderr pipe.
            OutputDebugStringA("WXE32_DEBUG_A\n");
            OutputDebugStringW(L"WXE32_DEBUG_W_\u03a9\n");
            u32 n = 0;
            if (GetFileType(1) != 3 || GetFileType(2) != 3 || GetFileType(3) != 0)
                return 44;
            return WriteFile(GetStdHandle(-11), "out", 3, &n, 0) && n == 3 &&
                           WriteFile(GetStdHandle(-12), "err", 3, &n, 0) && n == 3
                       ? 43
                       : 45;
        }
        if (av[1][0] == 's') {
            uint16_t path[256];
            const uint16_t *expected = L"C:\\Windows";
            if (GetCurrentDirectoryW(256, path) != 10 || av[1][1] != ' ' || av[1][2] != 'x' || av[1][3])
                return 47;
            for (unsigned i = 0; i <= 10; i++)
                if (path[i] != expected[i])
                    return 48;
            return 46;
        }
        if (av[1][0] == 'c')
            return 42;
        if (av[1][0] == 'v') {
            u32 gone;
            return registry_reply() &&
                   RegOpenKeyExW(0x80000001, L"Software\\WXE Test\\MixedABI\\Session", 0, 1, &gone) == 2
                       ? 67 : 68;
        }
        if (av[1][0] == 'h')
            return http_test();
        if (av[1][0] == 'l')
            return syslink_test(av[1][1] == 'r' ? 2 : av[1][1] == 'i');
        if (av[1][0] == 'm')
            return ui_threads_test();
        if (av[1][0] == 't')
            return template_test();
        if (av[1][0] == 'd')
            return MessageBoxW(0, L"Cancel this operation with Escape.", L"Windows - WXE (i386)", 1) == 2
                       ? 33
                       : 27;
    }
    if (*__p___argc() != 3 || !av || !wv || av[3] || wv[3] || av[1][0] != 'a' || wv[2][0] != 'b')
        return 13;
    uint16_t *env = GetEnvironmentStringsW();
    if (!env || !*env || !FreeEnvironmentStringsW(env))
        return 14;
    if (__initialize_lconv_for_unsigned_char())
        return 15;
    u32 current, before;
    if (_controlfp_s(&before, 0, 0) || _controlfp_s(&current, 0x100, 0x300) || (current & 0x300) != 0x100 ||
        __fpe_flt_rounds() != 3 || _controlfp_s(0, before, 0x300))
        return 16;
    u32 target[71];
    for (u32 i = 0; i < 71; i++)
        target[i] = 0;
    target[0] = sizeof(target);
    target[1] = 6;
    target[2] = 3;
    uint64_t mask = VerSetConditionMask(VerSetConditionMask(0, 2, 3), 1, 3);
    if (!VerifyVersionInfoW(target, 3, mask))
        return 17;
    target[1] = 11;
    if (VerifyVersionInfoW(target, 3, mask) || GetLastError() != 1150)
        return 18;
    uint64_t created, ended, kernel, user, parent;
    if (!GetThreadTimes(~1u, &created, &ended, &kernel, &user) || !created || ended ||
        !GetProcessTimes(~0u, &parent, &ended, &kernel, &user) || parent != created)
        return 19;
    if (!test_shell_launch())
        return 159;
    if (!test_com_wait())
        return 158;
    u32 si[17], pi[4], status = 0;
    for (unsigned i = 0; i < 17; i++)
        si[i] = 0;
    si[0] = sizeof(si);
    uint16_t line[300];
    unsigned n = 0;
    line[n++] = '"';
    for (const uint16_t *src = wv[0]; *src && n < 280; src++)
        line[n++] = *src;
    line[n++] = '"';
    line[n++] = ' ';
    line[n++] = 'c';
    line[n] = 0;
    // Current PE32 standard slots are valid with inheritance disabled.
    // FORCEOFFFEEDBACK and SW_SHOWNORMAL need no startup cursor or UI change.
    si[11] = 0x181;
    si[12] = 1;
    for (unsigned i = 0; i < 3; ++i) si[14+i] = GetStdHandle(-10 - (int)i);
    if (!CreateProcessW(0, line, 0, 0, 0, 0x400, 0, 0, si, pi) || !pi[2] || pi[2] == GetCurrentProcessId())
        return 20;
    for (unsigned i = 11; i < 17; ++i) si[i] = 0;
    u32 child_session;
    if (!ProcessIdToSessionId(pi[2], &child_session) || child_session != session)
        return 20;
    if (!CloseHandle(pi[1]) || CloseHandle(pi[1]))
        return 21;
    if (WaitForSingleObject(pi[0], 5000) || WaitForSingleObject(pi[0], 0) ||
        !GetExitCodeProcess(pi[0], &status) || status != 42 || !CloseHandle(pi[0]))
        return 22;
    uint16_t wide[50];
    char small[8];
    if (MultiByteToWideChar(65001, 8, "\xc3\xa4", -1, wide, 50) != 2 || wide[0] != 228 ||
        WideCharToMultiByte(65001, 0, wide, -1, small, 8, 0, 0) != 3 || (unsigned char)small[1] != 0xa4)
        return 23;
    int count = 0;
    uint16_t **v = CommandLineToArgvW(line, &count);
    if (!v || count != 2 || !v[1] || v[1][0] != 'c' || v[2] || LocalFree(v))
        return 24;
    int strings_error = test_registry_strings();
    if (strings_error) return strings_error;
    int deletion = test_registry_delete();
    if (deletion) return deletion;
    int sc_error = test_services();
    if (sc_error)
        return sc_error;
    int reg_error = registry_prepare();
    if (reg_error)
        return reg_error;
    if (!MultiByteToWideChar(65001, 0, "/system/bin/child64.exe", -1, wide, 50) ||
        !CreateProcessW(0, wide, 0, 0, 0, 0, 0, 0, si, pi))
        return 25;
    if (WaitForSingleObject(pi[1], 5000) || !GetExitCodeProcess(pi[0], &status) || status != 64 ||
        !CloseHandle(pi[0]) || !CloseHandle(pi[1]) || teb[9] != GetCurrentThreadId())
        return 26;
    if (!registry_session_reply() || !registry_reply())
        return 66;
    u32 rd, wr, attr[] = {12, 0, 1}, got = 0;
    char data[8];
    if (!CreatePipe(&rd, &wr, attr, 0) || !SetHandleInformation(rd, 1, 0))
        return 38;
    si[11] = 0x100;
    si[15] = si[16] = wr;
    line[n - 1] = 'p';
    // Without inheritance the child starts, finds no pipe and returns 44.
    if (!CreateProcessW(0, line, 0, 0, 0, 0, 0, 0, si, pi) || WaitForSingleObject(pi[0], 5000) ||
        !GetExitCodeProcess(pi[0], &status) || status != 44 || !CloseHandle(pi[0]) || !CloseHandle(pi[1]))
        return 39;
    if (CreateProcessW(L"missing-test-child.exe", line, 0, 0, 1, 0, 0, 0, si, pi))
        return 39;
    if (!CreateProcessW(0, line, 0, 0, 1, 0x08000020, 0, 0, si, pi) || !CloseHandle(wr))
        return 40;
    if (WaitForSingleObject(pi[0], 5000) || !GetExitCodeProcess(pi[0], &status) || status != 43 ||
        !CloseHandle(pi[0]) || !CloseHandle(pi[1]))
        return status > 43 && status < 46 ? status : 41;
    u32 avail = 0, left = 1;
    if (!PeekNamedPipe(rd, data, 2, &got, &avail, &left) || got != 2 || avail != 6 || left ||
        data[0] != 'o' || data[1] != 'u' || !PeekNamedPipe(rd, 0, 0, 0, &avail, 0) || avail != 6)
        return 47;
    if (!ReadFile(rd, data, 8, &got, 0) || got != 6 || data[0] != 'o' || data[3] != 'e' ||
        ReadFile(rd, data, 8, &got, 0) || GetLastError() != 109 || PeekNamedPipe(rd, 0, 0, 0, 0, 0) ||
        GetLastError() != 109 || !CloseHandle(rd))
        return 46;
    if (!SetProcessDPIAware() || !IsProcessDPIAware())
        return 28;
    u32 dc = GetDC(0);
    if (!dc || (u32)GetDeviceCaps(dc, 88) != GetDpiForSystem() || !GetDeviceCaps(dc, 8) ||
        !ReleaseDC(0, dc) || ReleaseDC(0, dc))
        return 29;
    if (MulDiv(-7, 1, 2) != -4 || MulDiv(5, -3, -2) != 8 || MulDiv(5, 2, 0) != -1 ||
        MulDiv(0x7fffffff, 2, 1) != -1)
        return 30;
    if (!event_test())
        return 31;
    if (!exception_test())
        return 35;
    if (!unwind_test() || !nested_test())
        return 71;
    uint16_t locale[6];
    if (LCIDToLocaleName(0x407, locale, 6, 0) != 6 || locale[0] != 'd' ||
        LocaleNameToLCID(locale, 0) != 0x407 || LCIDToLocaleName(0x409, locale, 5, 0) ||
        GetLastError() != 122)
        return 72;
    if (!winsock_test())
        return 36;
    _clearfp();
    if (!test_crt_util() || _clearfp() || !timer_test())
        return 76;
    if (!test_once_callback())
        return 188;
    if (!known_folder_test())
        return 187;
    if (!package_test())
        return 185;
    if (!error_info_test())
        return 184;
    if (!thread_test() || !crt_thread_test())
        return 77;
    if (!crt_convert_test())
        return 190;
    if (!crt_math_test())
        return 191;
    if (!test_nested_worker())
        return 199;
    if (!test_fixed())
        return 202;
    if (!test_scan())
        return 201;
    if (!test_wcsftime())
        return 200;
    if (!test_timer_queue())
        return 198;
    if (!crt_integer_test())
        return 192;
    if (!test_global_atoms())
        return 212;
    uint16_t *join_name = NULL;
    u32 join_state = 0;
    if (NetGetJoinInformation(NULL, &join_name, &join_state) || !join_name || *join_name ||
        join_state != 1 || NetApiBufferFree(join_name))
        return 195;
    if (!test_join_information())
        return 213;
    if (!test_exit_tables() || !test_shlwapi() || !test_parameters() || !test_ime())
        return 193;
    if (!window_test())
        return 78;
    if (!status_test())
        return 79;
    if (!url_test() || !test_crack_url())
        return 101;
    if (!name_test())
        return 80;
    if (!profile_test())
        return 74;
    if (!sync_test())
        return 75;
    if (!token_test() || !list_test())
        return 73;
    if (!cabinet_test())
        return 70;
    if (!test_attribute_errors())
        return 583;
    if (!resource_objects())
        return 97;
    int stream_error = test_memory_stream();
    if (stream_error)
        return stream_error;
    if (!winrt_test())
        return 98;
    if (!test_random())
        return 96;
    if (!resource_test())
        return 69;
    if (!format_test())
        return 57;
    int copy_error = test_copy_file();
    if (copy_error)
        return copy_error;
    int string_error = test_crt_strings();
    if (string_error)
        return string_error;
    int sddl_error = test_sddl();
    if (sddl_error)
        return sddl_error;
    int named_event_error = test_named_events();
    if (named_event_error)
        return named_event_error;
    int heap_size_error = test_heap_size();
    if (heap_size_error)
        return heap_size_error;
    int thread_file_error = test_thread_files();
    if (thread_file_error)
        return 410 + thread_file_error;
    int activation_error = test_activation();
    if (activation_error)
        return 420 + activation_error;
    int rpc_error = test_rpc();
    if (rpc_error)
        return rpc_error;
    int file_error = shared_stream_test();
    if (file_error)
        return file_error;
    file_error = file_test();
    if (file_error)
        return file_error;
    if (!pipe_test())
        return 37;
    static const char ok[] = "WXE32_I386_OK\n";
    u32 written = 0;
    if (!WriteFile(GetStdHandle(-11), ok, sizeof(ok) - 1, &written, 0) || written != sizeof(ok) - 1)
        return 9;
    return 32;
}
