// SPDX-License-Identifier: MIT
// What setup programs and games of the 32-bit era expect beside their own
// files: shortcuts, RIFF files, kana comparison, list boxes and window
// messages that arrive before the call returns. Exits with 0, or with the
// number of the first failed step.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uint8_t B;
#define NULL ((void *)0)
#define STD __stdcall
#define API __declspec(dllimport) STD
API __declspec(noreturn) void ExitProcess(U);
API U CreateFileW(const W *, U, U, void *, U, U, U);
API int WriteFile(U, const void *, U, U *, void *);
API int CloseHandle(U);
API int DeleteFileW(const W *);
API int CompareStringW(U, U, const W *, int, const W *, int);
API U CoInitialize(void *);
API U CoCreateInstance(const B *, void *, U, const B *, void **);
API void *mmioOpenW(const W *, void *, U);
API U mmioClose(void *, U);
API int mmioRead(void *, void *, int);
API int mmioSeek(void *, int, int);
API U mmioDescend(void *, U *, const U *, U);
API U mmioAscend(void *, U *, U);
API U CreateAcceleratorTableW(const W *, int);
API int DestroyAcceleratorTable(U);
API W RegisterClassW(const U *);
API U CreateWindowExW(U, const W *, const W *, U, int, int, int, int, U, U, U, U);
API int DestroyWindow(U);
API U DefWindowProcW(U, U, U, U);
API U SendMessageW(U, U, U, U);
API int SetWindowPos(U, U, int, int, int, int, U);

static void check(int ok, U step) {
    if (!ok) ExitProcess(step);
}
static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
#define CALL(object, index, type, ...) ((U(STD *) type)(*(void ***)(object))[index])(object, ##__VA_ARGS__)

static void shortcut(void) {
    static const B link[16] = {1, 0x14, 2, [8] = 0xc0, [15] = 0x46}, wide[16] = {0xf9, 0x14, 2, [8] = 0xc0, [15] = 0x46},
                   ansi[16] = {0xee, 0x14, 2, [8] = 0xc0, [15] = 0x46}, file[16] = {0x0b, 1, [8] = 0xc0, [15] = 0x46};
    static const W name[] = L"C:\\wxe-setup-game32.lnk", target[] = L"C:\\Program Files\\Spiel \x00e4\\game.exe";
    void *l, *f, *a;
    W text[260];
    char narrow[260];
    int icon = 0;
    CoInitialize(NULL);
    check(!CoCreateInstance(link, NULL, 1, wide, &l), 1);
    check(!CALL(l, 0, (void *, const B *, void **), file, &f), 2);
    check(!CALL(l, 0, (void *, const B *, void **), ansi, &a), 3);
    check(!CALL(l, 20, (void *, const W *), target), 4);
    check(!CALL(a, 11, (void *, const char *), "/one two"), 5);
    check(!CALL(l, 17, (void *, const W *, int), target, 3), 6);
    check(!CALL(f, 6, (void *, const W *, int), name, 1), 7);
    CALL(l, 2, (void *)), CALL(a, 2, (void *));
    check(!CALL(f, 2, (void *)), 8);
    check(!CoCreateInstance(link, NULL, 1, file, &f), 9);
    check(!CALL(f, 5, (void *, const W *, U), name, 0), 10);
    check(!CALL(f, 0, (void *, const B *, void **), wide, &l), 11);
    check(!CALL(f, 0, (void *, const B *, void **), ansi, &a), 12);
    check(!CALL(l, 3, (void *, W *, int, void *, U), text, 260, NULL, 0) && same(text, target), 13);
    check(!CALL(l, 10, (void *, W *, int), text, 260) && same(text, L"/one two"), 14);
    check(!CALL(a, 16, (void *, char *, int, int *), narrow, 260, &icon) && icon == 3 && narrow[0] == 'C', 15);
    CALL(l, 2, (void *)), CALL(a, 2, (void *)), CALL(f, 2, (void *));
    check(DeleteFileW(name), 16);
}

static void riff(void) {
    static const W name[] = L"C:\\wxe-setup-game32.wav";
    static const B wave[] = "RIFF\x1e\0\0\0WAVEodd \x03\0\0\0abc\0data\x06\0\0\0sample";
    U n, file = CreateFileW(name, 0x40000000, 0, NULL, 2, 0x80, 0);
    check(file != UINT32_MAX && WriteFile(file, wave, sizeof wave - 1, &n, NULL) && CloseHandle(file), 20);
    void *m = mmioOpenW(name, NULL, 0);
    U top[5] = {0, 0, 0x45564157}, part[5] = {0x61746164}; // WAVE, data
    char text[7] = {0};
    check(m && !mmioDescend(m, top, NULL, 0x20) && top[1] == 30, 21);
    check(!mmioDescend(m, part, top, 0x10) && part[1] == 6 && part[3] == 32, 22);
    check(mmioRead(m, text, 6) == 6 && text[0] == 's' && text[5] == 'e', 23);
    check(!mmioAscend(m, part, 0) && mmioSeek(m, 0, 1) == 38, 24);
    check(mmioDescend(m, part, top, 0x10) == 265 && mmioSeek(m, 12, 0) == 12, 25);
    check(!mmioClose(m, 0) && !mmioOpenW(L"C:\\no-such.wav", NULL, 0) && DeleteFileW(name), 26);
}

static U order[16], count, inside;
static U STD parent(U h, U m, U w, U l) {
    if (inside && count < 16 && (m == 0x46 || m == 0x47 || m == 5 || m == 3)) order[count++] = m;
    return DefWindowProcW(h, m, w, l);
}
static void windows(void) {
    U class[10] = {0, (U)parent, [9] = (U)L"WxeSetupGame32"};
    check(RegisterClassW(class), 30);
    U top = CreateWindowExW(0, L"WxeSetupGame32", L"", 0x00cf0000, 10, 10, 300, 200, 0, 0, 0, 0);
    U pane = CreateWindowExW(0, L"WxeSetupGame32", L"", 0x50000000, 0, 0, 50, 50, top, 0, 0, 0);
    check(top && pane, 31);
    // The new geometry is announced and reported before the call returns.
    inside = 1;
    check(SetWindowPos(pane, 0, 5, 6, 120, 90, 0x14), 32);
    inside = 0;
    check(count >= 4 && order[0] == 0x46 && order[1] == 0x47, 33);
    U list = CreateWindowExW(0, L"ListBox", L"", 0x50000003, 0, 0, 100, 80, pane, 7, 0, 0); // LBS_NOTIFY | LBS_SORT
    check(list != 0, 34);
    SendMessageW(list, 0x180, 0, (U)L"pear");
    SendMessageW(list, 0x180, 0, (U)L"apple");
    check(SendMessageW(list, 0x180, 0, (U)L"fig") == 1, 35);
    W text[16];
    check(SendMessageW(list, 0x18b, 0, 0) == 3 && SendMessageW(list, 0x189, 2, (U)text) == 4 && same(text, L"pear"), 36);
    check(SendMessageW(list, 0x19a, 1, 77) != UINT32_MAX && SendMessageW(list, 0x199, 1, 0) == 77, 37);
    check(SendMessageW(list, 0x186, 1, 0) == 1 && SendMessageW(list, 0x188, 0, 0) == 1, 38);
    check(SendMessageW(list, 0x18f, UINT32_MAX, (U)L"PE") == 2, 39);
    check(DestroyWindow(top), 40);
}

void mainCRTStartup(void) {
    shortcut();
    riff();
    // Hiragana and katakana, half and full width.
    check(CompareStringW(0x400, 0x30001, L"\x3066\x3059\x3068", -1, L"\xff83\xff7d\xff84", -1) == 2, 50);
    check(CompareStringW(0x400, 0, L"\x3066", -1, L"\x30c6", -1) != 2, 51);
    check(CompareStringW(0x400, 0x20000, L"\xff21", -1, L"A", -1) == 2, 52);
    W key[3] = {1 | 8, 'S', 100}; // FVIRTKEY | FCONTROL
    U table = CreateAcceleratorTableW(key, 1);
    check(table && DestroyAcceleratorTable(table), 60);
    windows();
    ExitProcess(0);
}
