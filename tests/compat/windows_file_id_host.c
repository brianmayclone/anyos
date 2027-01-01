// SPDX-License-Identifier: MIT
// cc -std=c11 -Wall -Wextra -Werror tests/compat/windows_file_id_host.c -o /tmp/file-id
#include <assert.h>
#include <stdint.h>
#include <stddef.h>
#include <string.h>
#define DISPATCH_IMPORT
#define EXPORT
typedef uint16_t u16;
typedef uint32_t u32;
static u32 error, opens, changed, closed;
static void SetLastError(u32 code) { error = code; }
static int fail(u32 code) { SetLastError(code); return 0; }
static int CloseHandle(uintptr_t file) { assert(file == 2); return ++closed; }
static u32 GetFinalPathNameByHandleW(uintptr_t file, u16 *out, u32 capacity, u32 flags) {
    assert(file == 1 && capacity >= 2);
    if (flags == 3) return fail(87);
    out[0] = 0xfc;
    out[1] = 0;
    return 1;
}
static int WideCharToMultiByte(u32 cp, u32 flags, const u16 *in, int units,
                               char *out, int room, const char *def, int *used) {
    assert(!cp && !flags && !def && !used && units == 2 && in[0] == 0xfc && !in[1]);
    if (out) {
        assert(room == 3);
        memcpy(out, "\xc3\xbc", 3);
    }
    return 3;
}
#include "../../libs/libwxecore/win32/file_id64.h"
uintptr_t CreateFileW(const u16 *path, u32 access, u32 share, const void *sa, u32 mode,
                      u32 flags, uintptr_t source) {
    assert(*path == 0xfc && access == 0x80000000 && share == 7 && !sa);
    assert(mode == 3 && !flags && !source);
    ++opens;
    return 2;
}
int GetFileInformationByHandleEx(uintptr_t file, u32 type, void *out, u32 bytes) {
    assert(type == 18 && bytes == 24);
    uint64_t id[3] = {123, 42, 0};
    if (file == 2 && changed) ++id[changed - 1];
    memcpy(out, id, bytes);
    return 1;
}
int main(void) {
    char text[5] = "!!!!";
    assert(GetFinalPathNameByHandleA(1, NULL, 0, 0) == 3);
    assert(GetFinalPathNameByHandleA(1, text, 2, 0) == 3 && text[0] == '!');
    assert(GetFinalPathNameByHandleA(1, text, 3, 0) == 2 && !memcmp(text, "\xc3\xbc\0!", 4));
    assert(!GetFinalPathNameByHandleA(1, text, 3, 3) && error == 87);
    IdDescriptor d = {24, 0, {41, 0}};
    assert(OpenFileById(1, &d, 0, 7, NULL, 0) == UINTPTR_MAX && error == 50);
    d.id[0]++;
    assert(OpenFileById(1, &d, 0, 7, NULL, 0x4000000) == UINTPTR_MAX && !opens);
    assert(OpenFileById(1, &d, 0x80000000, 7, NULL, 0) == 2 && !closed);
    d.kind = 2;
    for (changed = 1; changed <= 3; ++changed)
        assert(OpenFileById(1, &d, 0x80000000, 7, NULL, 0) == UINTPTR_MAX && closed == changed);
}
