// SPDX-License-Identifier: MIT
// The dialogs for a folder and for several files. The tester answers four of them:
//   1. begins in C:\Windows: press the button, so that this folder is chosen
//   2. cancel
//   3. shows only one.txt and two.txt of C:\WXE-choose: choose both
//   4. the same: choose only two.txt
// Exit code 0, or the number of the line that failed.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t H;
typedef uint32_t U;
typedef struct { H owner; const void *root; void *name; const void *title; U flags; int (__stdcall *callback)(H, U, H, H); H data; int image; } Browse;
typedef struct {
    U size; H owner, module; const wchar_t *filters; wchar_t *custom; U custom_size, filter; wchar_t *file; U room; wchar_t *name; U name_room;
    const wchar_t *folder, *title; U flags; uint16_t name_at, extension_at; const wchar_t *extension; H data, hook, template, reserved; U more, flags_ex;
} OpenName;
_Static_assert(sizeof(OpenName) == (sizeof(H) == 8 ? 152 : 88), "OPENFILENAMEW");
API(H) GetModuleHandleW(const wchar_t *);
API(__declspec(noreturn) void) ExitProcess(U);
API(int) CreateDirectoryW(const wchar_t *, void *);
API(int) RemoveDirectoryW(const wchar_t *);
API(int) DeleteFileW(const wchar_t *);
API(H) CreateFileW(const wchar_t *, U, U, void *, U, U, H);
API(int) CloseHandle(H);
API(H) CreateWindowExW(U, const wchar_t *, const wchar_t *, U, int, int, int, int, H, H, H, void *);
API(int) DestroyWindow(H);
API(H) SendMessageW(H, U, H, H);
API(int) GetOpenFileNameW(OpenName *);
API(U) CommDlgExtendedError(void);
API(void *) SHBrowseForFolderW(const Browse *);
API(void *) SHBrowseForFolderA(const Browse *);
API(int) SHGetPathFromIDListW(const void *, wchar_t *);
API(void) ILFree(void *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static wchar_t path[260], file[600];
static int called;
static int same(const wchar_t *a, const wchar_t *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int __stdcall begin(H h, U m, H l, H data) {
    (void)l;
    if (m == 1) called += data == 7, SendMessageW(h, 0x467, 1, (H)L"C:\\Windows"); // BFFM_SETSELECTIONW
    return 0;
}
static void make(const wchar_t *name) {
    const H f = CreateFileW(name, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(f != (H)-1 && CloseHandle(f));
}
void mainCRTStartup(void) {
    const H owner = CreateWindowExW(0, L"STATIC", L"Choose files", 0x10cf0000, 60, 60, 300, 120, 0, 0, GetModuleHandleW(0), 0);
    const H inside = CreateWindowExW(0, L"BUTTON", L"Browse", 0x50000000, 10, 10, 80, 24, owner, 3, GetModuleHandleW(0), 0);
    CHECK(owner && inside);
    // A control as the owner stands for its window.
    Browse b = {.owner = inside, .name = path, .title = L"1: press the button", .flags = 0x41, .callback = begin, .data = 7};
    void *list = SHBrowseForFolderW(&b);
    CHECK(list && called == 1 && same(path, L"Windows") && SHGetPathFromIDListW(list, path) && same(path, L"C:\\Windows"));
    ILFree(list);
    b = (Browse){.title = "2: cancel"};
    CHECK(!SHBrowseForFolderA(&b));

    CreateDirectoryW(L"C:\\WXE-choose", 0);
    make(L"C:\\WXE-choose\\one.txt"), make(L"C:\\WXE-choose\\two.txt"), make(L"C:\\WXE-choose\\three.dat");
    OpenName n = {.size = sizeof n, .owner = owner, .filters = L"Text\0*.txt\0", .filter = 1, .file = file, .room = 600,
                  .folder = L"C:\\WXE-choose", .title = L"3: choose both files", .flags = 0x81200};
    CHECK(GetOpenFileNameW(&n) && same(file, L"C:\\WXE-choose") && n.name_at == 14);
    const wchar_t *first = file + 14, *second = first + 8;
    CHECK(same(first, L"one.txt") ? same(second, L"two.txt") : same(first, L"two.txt") && same(second, L"one.txt"));
    CHECK(!second[8]);
    file[0] = 0, n.title = L"4: choose only two.txt";
    CHECK(GetOpenFileNameW(&n) && same(file, L"C:\\WXE-choose\\two.txt") && n.name_at == 14 && !file[23]);
    DeleteFileW(L"C:\\WXE-choose\\one.txt"), DeleteFileW(L"C:\\WXE-choose\\two.txt"), DeleteFileW(L"C:\\WXE-choose\\three.dat");
    CHECK(RemoveDirectoryW(L"C:\\WXE-choose") && DestroyWindow(owner));
    ExitProcess(0);
}
