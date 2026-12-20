// SPDX-License-Identifier: MIT
// Exercise both static imports and the name/ordinal lookup used by delay loading.
API uint16_t *PathBuildRootW(uint16_t *, int);
API int PathIsRelativeW(const uint16_t *);
API int PathGetDriveNumberW(const uint16_t *);
API int PathIsUNCW(const uint16_t *);
API int PathIsNetworkPathW(const uint16_t *);
API unsigned PathGetCharTypeW(uint16_t);
API const uint16_t *PathGetArgsW(const uint16_t *);
API u32 StrRetToBufW(void *, const uint16_t *, uint16_t *, u32);
API u32 QISearch(void *, const void *, const u32 *, void **);

static void *shell_ref;
static u32 __stdcall shell_addref(void *self) {
    shell_ref = self;
    return 2;
}

#include "windows_dos_paths.h"

static int test_shlwapi(void) {
    u32 lib = LoadLibraryExA("sHlWaPi", 0, 0x800);
    void *qi = GetProcAddress(lib, "QISearch");
    if (!lib || !qi || GetProcAddress(lib, (const char *)219) != qi ||
        GetProcAddress(lib, (const char *)218) || GetLastError() != 127)
        return 0;
    MemoryStream *(__stdcall *make)(const void *, u32) = GetProcAddress(lib, "SHCreateMemStream");
    if (!make || GetProcAddress(lib, (const char *)12) != (void *)make) return 0;
    char data[] = "abc";
    MemoryStream *stream = make(data, 3);
    data[0] = 'x';
    u32 count;
    if (!stream || stream->v->read(stream, data, 4, &count) != 1 || count != 3 ||
        data[0] != 'a' || data[2] != 'c' || stream->v->read(stream, data, 1, &count) != 1 ||
        count || stream->v->write(stream, "d", 1, &count) || count != 1 ||
        stream->v->seek(stream, 0, 0, 0) || stream->v->read(stream, data, 4, &count) ||
        count != 4 || data[3] != 'd' || stream->v->release(stream)) return 0;
    stream = make(0, 0);
    if (!stream || stream->v->read(stream, data, 1, &count) != 1 || count ||
        stream->v->release(stream)) return 0;
    if (!test_dos_paths())
        return 0;
    const u32 first[4] = {1}, second[4] = {2}, other[4] = {3}, unknown[4] = {0,0,0xc0,0x46000000};
    const struct { const u32 *iid; int offset; } table[] = {{first, 4}, {second, 8}, {0, 0}};
    void *vt[] = {0, shell_addref}, *object[] = {0, vt, vt}, *iface = 0;
    if (QISearch(object, table, second, &iface) || iface != &object[2] || shell_ref != iface ||
        QISearch(object, table, unknown, &iface) || iface != &object[1] || shell_ref != iface ||
        QISearch(object, table, other, &iface) != 0x80004002 || iface)
        return 0;
    struct {
        u32 kind;
        union { uint16_t *wide; u32 offset; char narrow[260]; };
    } result;
    result.kind = 0;
    result.wide = CoTaskMemAlloc(4);
    if (!result.wide)
        return 0;
    result.wide[0] = 0x3a9;
    result.wide[1] = 0;
    uint16_t buf[3] = {1, 1, 123};
    if (StrRetToBufW(&result, 0, buf, 2) || buf[0] != 0x3a9 || buf[1] || buf[2] != 123)
        return 0;
    result.kind = 2;
    result.narrow[0] = 'a';
    result.narrow[1] = 0;
    if (StrRetToBufW(&result, 0, buf, 2) || buf[0] != 'a' || buf[1] || buf[2] != 123)
        return 0;
    result.kind = 1;
    result.offset = 2;
    const uint16_t item[] = {4, 'b', 0};
    if (StrRetToBufW(&result, item, buf, 2) || buf[0] != 'b' || buf[1] || buf[2] != 123)
        return 0;
    result.offset = 4;
    return StrRetToBufW(&result, item, buf, 2) == 0x80070057 && !buf[0];
}
