// SPDX-License-Identifier: MIT
// The companion image.py run stages a single .txt in C:\test\picker.
#include <stdint.h>
#include <stddef.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef struct {
    U size;
    H owner, module;
    const wchar_t *filters;
    wchar_t *custom;
    U custom_size, filter;
    wchar_t *file;
    U room;
    wchar_t *name;
    U name_room;
    const wchar_t *folder, *title;
    U flags;
    uint16_t name_at, extension_at;
    const wchar_t *extension;
    H data, hook, template_name, reserved;
    U more, flags_ex;
} OpenName;
_Static_assert(sizeof(OpenName) == 152 && offsetof(OpenName, file) == 48, "OPENFILENAMEW");
#define API __declspec(dllimport)
API int GetOpenFileNameW(OpenName *);
API int GetSaveFileNameW(OpenName *);
API U CommDlgExtendedError(void);
API __declspec(noreturn) void ExitProcess(U);

static int same(const wchar_t *a, const wchar_t *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}

void mainCRTStartup(void) {
    static wchar_t file[260] = {0}, name[64] = {0};
    static OpenName pick = {.size = sizeof pick, .file = file, .room = 260, .name = name, .name_room = 64,
                     .folder = L"C:\\test\\picker", .filters = L"Text\0*.txt\0", .filter = 1,
                     .flags = 0x81000, .extension = L"txt"};
    if (!GetOpenFileNameW(&pick)) ExitProcess(60 + CommDlgExtendedError());
    if (pick.owner || !same(file, L"C:\\test\\picker\\input.txt") || !same(name, L"input.txt") ||
        pick.name_at != 15 || pick.extension_at != 21 || CommDlgExtendedError()) ExitProcess(70);

    file[0] = name[0] = 0;
    pick.flags = 0x80000;
    if (!GetSaveFileNameW(&pick)) ExitProcess(80 + CommDlgExtendedError());
    if (pick.owner || !same(file, L"C:\\test\\picker\\output.txt") || !same(name, L"output.txt") ||
        pick.name_at != 15 || pick.extension_at != 22 || CommDlgExtendedError()) ExitProcess(90);
    ExitProcess(42);
}
