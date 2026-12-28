// SPDX-License-Identifier: MIT
// GetSaveFileNameW and GetOpenFileNameW with a list of file types. The title
// of each dialog says what to do. Exit 0, or 10 times the dialog plus the check.
typedef unsigned int u32;
typedef unsigned short u16;
typedef __UINTPTR_TYPE__ P;
#define API(type) __declspec(dllimport) type __stdcall
API(_Noreturn void) ExitProcess(u32);
API(P) GetStdHandle(u32);
API(int) WriteFile(P, const void *, u32, u32 *, void *);
API(int) GetSaveFileNameW(void *);
API(int) GetOpenFileNameW(void *);
API(u32) CommDlgExtendedError(void);
typedef struct {
    u32 size;
    P owner, instance;
    const u16 *filter;
    u16 *custom;
    u32 custom_size, index;
    u16 *file;
    u32 file_size;
    u16 *title_out;
    u32 title_size;
    const u16 *folder, *title;
    u32 flags;
    u16 name_at, ending_at;
    const u16 *ending;
    P data, hook;
    const u16 *template;
    void *reserved;
    u32 reserved2, flags2;
} Dialog;
#define TYPES L"Text (*.txt)\0*.txt\0Log (*.log)\0*.log\0All\0*.*\0"
static u16 file[4000];
static Dialog d;

static int ends(const u16 *text, const u16 *end) {
    u32 n = 0, m = 0;
    while (text[n]) ++n;
    while (end[m]) ++m;
    if (n < m) return 0;
    while (m) if (text[--n] != end[--m]) return 0;
    return 1;
}
// Files outside drive C keep their anyOS path.
static int separator(u16 c) { return c == '\\' || c == '/'; }
static void prepare(const u16 *title, const u16 *name, u32 index, u32 flags) {
    d = (Dialog){.size = sizeof d, .filter = TYPES, .index = index, .file = file, .file_size = 4000, .title = title,
                 .flags = flags | 0x80000, .ending = L"txt"};
    u32 i = 0;
    for (; name[i]; ++i) file[i] = name[i];
    file[i] = 0;
}
// Ends the test and says which name the dialog gave.
static _Noreturn void fail(u32 code) {
    char text[400];
    u32 n = 0;
    while (n < 398 && file[n]) text[n] = (char)file[n], ++n;
    text[n++] = '\n';
    WriteFile(GetStdHandle(-11u), text, n, &n, 0);
    ExitProcess(code);
}
#define CHECK(code, what) do { if (!(what)) fail(code); } while (0)
static void saved(u32 dialog, const u16 *end, u32 index) {
    CHECK(dialog, GetSaveFileNameW(&d));
    CHECK(dialog + 1, ends(file, end));
    CHECK(dialog + 2, d.index == index);
    CHECK(dialog + 3, ends(end, file + d.name_at) && separator(file[d.name_at - 1]));
    CHECK(dialog + 4, file[d.ending_at - 1] == '.');
}
void __stdcall start(void) {
    prepare(L"1: only save", L"one", 2, 0);
    saved(10, L"one.log", 2);
    prepare(L"2: choose Text, then save", L"two", 2, 0);
    saved(20, L"two.txt", 1);
    prepare(L"3: only save", L"three.dat", 3, 0);
    saved(30, L"three.dat", 3);
    prepare(L"4: cancel", L"four", 1, 0);
    CHECK(40, !GetSaveFileNameW(&d));
    CHECK(41, !CommDlgExtendedError());
    prepare(L"5: choose All, select two files, open", L"", 1, 0x200 | 0x1000);
    CHECK(50, GetOpenFileNameW(&d));
    CHECK(51, d.index == 3);
    u32 parts = 0;
    for (const u16 *p = file; *p; ++p, ++parts) while (*p) ++p;
    CHECK(52, parts == 3 && !file[d.name_at - 1]);
    prepare(L"6: open one file", L"", 1, 0x200 | 0x1000);
    CHECK(60, GetOpenFileNameW(&d));
    CHECK(61, d.index == 1 && ends(file, L".txt") && separator(file[d.name_at - 1]));
    ExitProcess(0);
}
