// SPDX-License-Identifier: MIT
// A link opened with FILE_FLAG_OPEN_REPARSE_POINT describes itself. The
// Office installer compares its stored target before creating a link again.
#include <stdint.h>
#define IMPORT __declspec(dllimport)
#define W(s) ((const uint16_t *)L##s)
typedef uint16_t Unit;
IMPORT _Noreturn void ExitProcess(unsigned);
IMPORT unsigned GetLastError(void);
IMPORT uintptr_t CreateFileW(const Unit *, unsigned, unsigned, void *, unsigned, unsigned, uintptr_t);
IMPORT int WriteFile(uintptr_t, const void *, unsigned, unsigned *, void *);
IMPORT int ReadFile(uintptr_t, void *, unsigned, unsigned *, void *);
IMPORT int CloseHandle(uintptr_t);
IMPORT int DeleteFileW(const Unit *);
IMPORT unsigned char CreateSymbolicLinkW(const Unit *, const Unit *, unsigned);
IMPORT int GetFileInformationByHandleEx(uintptr_t, unsigned, void *, unsigned);
IMPORT int SetFileInformationByHandle(uintptr_t, unsigned, const void *, unsigned);
IMPORT int GetFileInformationByHandle(uintptr_t, void *);
IMPORT int DeviceIoControl(uintptr_t, unsigned, void *, unsigned, void *, unsigned, unsigned *, void *);
IMPORT uintptr_t FindFirstFileW(const Unit *, void *);
IMPORT int FindClose(uintptr_t);

static const Unit *const file = W("C:\\reparse-target.tmp"), *const link = W("C:\\reparse-link.tmp");
#define CHECK(c) do { if (!(c)) ExitProcess(__LINE__); } while (0)

static int same(const Unit *text, unsigned units, const Unit *want) {
    unsigned i = 0;
    while (i < units && want[i] && text[i] == want[i]) ++i;
    return i == units && !want[i];
}

static uintptr_t open_link(const Unit *path) {
    return CreateFileW(path, 0x80, 7, 0, 3, 0x02200000, 0);
}

static uintptr_t open_delete(const Unit *path) {
    return CreateFileW(path, 0x10080, 7, 0, 3, 0x02200000, 0);
}

// Deleting through a link handle removes the link and keeps its target.
static void check_disposition(void) {
    unsigned char yes = 1, no = 0;
    unsigned posix = 3;
    CHECK(CreateSymbolicLinkW(link, file, 0));
    uintptr_t h = open_link(link); // no DELETE access
    CHECK(h != UINTPTR_MAX && !SetFileInformationByHandle(h, 4, &yes, 1) && GetLastError() == 5 && CloseHandle(h));
    h = open_delete(link);
    CHECK(h != UINTPTR_MAX && !SetFileInformationByHandle(h, 4, &yes, 0) && GetLastError() == 24);
    CHECK(SetFileInformationByHandle(h, 4, &yes, 1) && SetFileInformationByHandle(h, 4, &no, 1) && CloseHandle(h));
    h = open_delete(link); // the cancelled request left the link in place
    CHECK(h != UINTPTR_MAX && SetFileInformationByHandle(h, 4, &yes, 1) && CloseHandle(h));
    CHECK(open_link(link) == UINTPTR_MAX && GetLastError() == 2);
    CHECK(CreateSymbolicLinkW(link, file, 0));
    h = open_delete(link);
    CHECK(h != UINTPTR_MAX && SetFileInformationByHandle(h, 21, &posix, 4));
    CHECK(open_link(link) == UINTPTR_MAX && GetLastError() == 2 && CloseHandle(h));
    h = open_link(file);
    CHECK(h != UINTPTR_MAX && CloseHandle(h));
}

static void check_link(const Unit *target, const Unit *substitute, unsigned relative) {
    static union { uint32_t word[256]; uint16_t half[512]; uint8_t byte[1024]; } data;
    CHECK(CreateSymbolicLinkW(link, target, 0));
    uintptr_t h = open_link(link);
    CHECK(h != UINTPTR_MAX);
    static uint32_t tag[2], basic[10], info[13], found[148];
    CHECK(GetFileInformationByHandleEx(h, 9, tag, sizeof tag) && tag[0] & 0x400 && tag[1] == 0xa000000c);
    CHECK(!GetFileInformationByHandleEx(h, 9, tag, 7) && GetLastError() == 24);
    CHECK(GetFileInformationByHandleEx(h, 0, basic, sizeof basic) && basic[8] == tag[0]);
    CHECK(GetFileInformationByHandle(h, info) && info[0] == tag[0]);
    unsigned got = 0;
    CHECK(!DeviceIoControl(h, 0x900a8, 0, 0, &data, 8, &got, 0) && GetLastError() == 122);
    CHECK(!DeviceIoControl(h, 0x900a8, 0, 0, &data, 32, &got, 0) && GetLastError() == 234 && got == 32);
    CHECK(DeviceIoControl(h, 0x900a8, 0, 0, &data, sizeof data, &got, 0));
    CHECK(data.word[0] == 0xa000000c && got == 8u + data.half[2] && data.word[4] == relative);
    CHECK(same(&data.half[10 + data.half[4] / 2], data.half[5] / 2, substitute));
    CHECK(same(&data.half[10 + data.half[6] / 2], data.half[7] / 2, target));
    CHECK(CloseHandle(h) && !CloseHandle(h));

    // Without the flag the same name still reaches the target's contents.
    char text[8];
    h = CreateFileW(link, 0x80000000, 7, 0, 3, 0, 0);
    CHECK(h != UINTPTR_MAX && ReadFile(h, text, 8, &got, 0) && got == 4 && text[0] == 'd');
    CHECK(GetFileInformationByHandleEx(h, 9, tag, sizeof tag) && !(tag[0] & 0x400) && !tag[1]);
    CHECK(CloseHandle(h));
    h = FindFirstFileW(link, found);
    CHECK(h != UINTPTR_MAX && found[0] & 0x400 && found[9] == 0xa000000c && FindClose(h));
    CHECK(DeleteFileW(link));
}

void start(void) {
    unsigned got = 0;
    DeleteFileW(link);
    uintptr_t h = CreateFileW(file, 0x40000000, 0, 0, 2, 0, 0);
    CHECK(h != UINTPTR_MAX && WriteFile(h, "data", 4, &got, 0) && got == 4 && CloseHandle(h));
    check_link(W("\\\\?\\C:\\reparse-target.tmp"), W("\\??\\C:\\reparse-target.tmp"), 0);
    check_link(file, W("\\??\\C:\\reparse-target.tmp"), 0);
    check_link(W("reparse-target.tmp"), W("reparse-target.tmp"), 1);

    check_disposition();

    // The flag has no effect on an ordinary file.
    uint32_t word[16];
    h = open_link(file);
    CHECK(h != UINTPTR_MAX && GetFileInformationByHandleEx(h, 9, word, 8) && !word[1]);
    CHECK(!DeviceIoControl(h, 0x900a8, 0, 0, word, sizeof word, &got, 0) && GetLastError() == 4390);
    CHECK(CloseHandle(h) && open_link(link) == UINTPTR_MAX && GetLastError() == 2);
    h = open_delete(file);
    CHECK(h != UINTPTR_MAX && SetFileInformationByHandle(h, 4, "\1", 1) && CloseHandle(h));
    CHECK(open_link(file) == UINTPTR_MAX && GetLastError() == 2);
    ExitProcess(0);
}
