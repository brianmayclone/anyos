// SPDX-License-Identifier: MIT
// Texts that name a string resource, "@file,-number;comment", for PE32 and
// PE32+: SHLoadIndirectString and RegLoadMUIStringW.
#include "dispatcher.h"
#define CALL __stdcall
typedef uintptr_t Handle;
DISPATCH_IMPORT Handle CALL LoadLibraryExW(const u16 *, Handle, u32);
DISPATCH_IMPORT int CALL FreeLibrary(Handle);
DISPATCH_IMPORT int CALL LoadStringW(Handle, u32, u16 *, int);
DISPATCH_IMPORT u32 CALL ExpandEnvironmentStringsW(const u16 *, u16 *, u32);
DISPATCH_IMPORT long CALL RegQueryValueExW(Handle, const u16 *, u32 *, u32 *, void *, u32 *);

enum { TEXT = 1024, FAILED = (int)0x80004005, INVALID = (int)0x80070057, SMALL = (int)0x8007007a };
enum { MISSING = 2, PARAMETER = 87, MORE_DATA = 234, BAD_FLAGS = 1004, NO_RESOURCE = 1814, TRUNCATE = 1 };

static u32 length(const u16 *s) {
    u32 n = 0;
    while (s[n]) ++n;
    return n;
}
// Copy what fits. Returns whether that was everything.
static int copy(u16 *out, u32 room, const u16 *in) {
    u32 i = 0;
    for (; i + 1 < room && in[i]; ++i) out[i] = in[i];
    if (room) out[i] = 0;
    return room && !in[i];
}
// The string that "@file,-number" names. A file without a folder is looked up
// in the given one, if any. Returns 0 if there is none.
__attribute__((noinline)) static int load(const u16 *source, const u16 *folder, u16 *text) {
    u16 name[2 * 260 + 2];
    u32 n = folder ? length(folder) : 0, comma = 0, id = 0;
    int plain = 1;
    for (u32 i = 1; source[i] && source[i] != ';'; ++i)
        if (source[i] == ',') comma = i;
    if (comma < 2 || comma > 260 || source[comma + 1] != '-' || n > 260) return 0;
    const u16 *digit = source + comma + 2;
    for (; *digit >= '0' && *digit <= '9'; ++digit)
        if ((id = id * 10 + *digit - '0') > 0xffff) return 0;
    if (digit == source + comma + 2 || (*digit && *digit != ';')) return 0;
    for (u32 i = 1; i < comma; ++i)
        if (source[i] == '\\' || source[i] == '/' || source[i] == ':' || source[i] == '%') plain = 0;
    if (!plain) n = 0;
    for (u32 i = 0; i < n; ++i) name[i] = folder[i];
    if (n && name[n - 1] != '\\') name[n++] = '\\';
    for (u32 i = 1; i < comma; ++i) name[n++] = source[i];
    name[n] = 0;
    u16 path[TEXT / 2];
    u32 size = ExpandEnvironmentStringsW(name, path, TEXT / 2);
    if (!size || size > TEXT / 2) return 0;
    Handle module = LoadLibraryExW(path, 0, 0x22); // as data and image resource
    if (!module) return 0;
    int found = LoadStringW(module, id, text, TEXT);
    FreeLibrary(module);
    return found > 0;
}

int WIN(SHLoadIndirectString, 16) SHLoadIndirectString(const u16 *source, u16 *out, u32 room, void **reserved) {
    (void)reserved;
    if (!source || !out || !room) return INVALID;
    if (*source != '@') return copy(out, room, source) ? 0 : SMALL;
    u16 text[TEXT];
    if (!load(source, NULL, text)) {
        *out = 0;
        return FAILED;
    }
    return copy(out, room, text) ? 0 : SMALL;
}

long WIN(RegLoadMUIStringW, 28)
RegLoadMUIStringW(Handle key, const u16 *value, u16 *out, u32 bytes, u32 *used, u32 flags, const u16 *folder) {
    if (flags & ~TRUNCATE) return BAD_FLAGS;
    if ((flags && used) || (bytes && !out) || bytes % 2) return PARAMETER;
    u16 stored[TEXT + 1];
    u32 type = 0, size = TEXT * 2;
    long error = RegQueryValueExW(key, value, NULL, &type, stored, &size);
    if (error) return error;
    if (type != 1 && type != 2) return MISSING;
    stored[size / 2] = 0;
    // load() is done with the source before it writes the text.
    if (*stored == '@' && !load(stored, folder, stored)) return NO_RESOURCE;
    if (used) *used = (length(stored) + 1) * 2;
    return copy(out, bytes / 2, stored) || flags ? 0 : MORE_DATA;
}
