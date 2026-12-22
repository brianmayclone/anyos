// SPDX-License-Identifier: MIT
// Put ordinary files at C:\Case.Name and C:\Café\Case.Name in the disposable guest.
#include <stdint.h>
typedef uint16_t W;
#define IMPORT __declspec(dllimport)
IMPORT unsigned __stdcall SearchPathW(const W *, const W *, const W *, unsigned, W *, W **);
IMPORT unsigned __stdcall SearchPathA(const char *, const char *, const char *, unsigned, char *, char **);
IMPORT int __stdcall GetVolumePathNameW(const W *, W *, unsigned);
IMPORT unsigned __stdcall GetACP(void);
IMPORT unsigned __stdcall GetLastError(void);
IMPORT __declspec(noreturn) void __stdcall ExitProcess(unsigned);
static int same(const W *a, const W *b) {
    while (*a && *a == *b) {
        ++a;
        ++b;
    }
    return *a == *b;
}
static int same_a(const char *a, const char *b) {
    if (!a) return 0;
    while (*a && *a == *b) {
        ++a;
        ++b;
    }
    return *a == *b;
}

static int volume_is(const W *path, const W *root) {
    W out[64];
    return GetVolumePathNameW(path, out, 64) && same(out, root);
}
static void volumes(void) {
    W out[8] = {'Z'};
    // Neither the file nor its directory has to exist.
    if (!volume_is(L"C:\\Windows\\System32", L"C:\\") || !volume_is(L"C:\\missing\\file.txt", L"C:\\") ||
        !volume_is(L"C:\\", L"C:\\") || !volume_is(L"relative.txt", L"C:\\"))
        ExitProcess(30);
    if (!volume_is(L"\\\\?\\C:\\Windows", L"\\\\?\\C:\\") ||
        !volume_is(L"\\\\server\\share\\dir\\file", L"\\\\server\\share\\"))
        ExitProcess(31);
    if (GetVolumePathNameW(L"C:\\Windows", out, 3) || GetLastError() != 206 || out[0] != 'Z' ||
        !GetVolumePathNameW(L"C:\\Windows", out, 4) || !same(out, L"C:\\"))
        ExitProcess(32);
    if (GetVolumePathNameW(L"", out, 8) || GetVolumePathNameW(0, out, 8))
        ExitProcess(33);
}

static void check_ansi(const char *list, const char *full, unsigned required, unsigned base) {
    char out[512], *part = 0;
    if (SearchPathA(list, "Case", ".Name", 0, 0, &part) != required)
        ExitProcess(base);
    out[0] = 'Z';
    if (SearchPathA(list, "Case", ".Name", required - 1, out, &part) != required || out[0] != 'Z')
        ExitProcess(base + 1);
    // lpFilePart counts bytes, even after a multibyte directory component.
    out[required] = '!';
    if (SearchPathA(list, "Case", ".Name", required, out, &part) != required - 1 ||
        out[required] != '!' || out[required - 1] || !same_a(out, full))
        ExitProcess(base + 2);
    if (part != out + required - sizeof("Case.Name") || !same_a(part, "Case.Name"))
        ExitProcess(base + 3);
    if (SearchPathA("C:\\Windows", full, ".exe", sizeof out, out, 0) != required - 1 ||
        !same_a(out, full)) ExitProcess(base + 4);
}

static void ansi(void) {
    char out[512], *part = 0;
    static const char list[] = "C:\\Missing;C:\\;";
    static const char full[] = "C:\\Case.Name";
    check_ansi(list, full, sizeof full, 10);
    if (SearchPathA(list, "Windows", 0, sizeof out, out, 0) || GetLastError() != 2)
        ExitProcess(15);
    if (!SearchPathA(0, "kernel32", ".dll", sizeof out, out, &part) || !same_a(part, "kernel32.dll"))
        ExitProcess(16);
    if (SearchPathA(0, "does-not-exist-WXE", ".exe", sizeof out, out, 0) || GetLastError() != 2)
        ExitProcess(17);
    if (SearchPathA(list, "", 0, sizeof out, out, 0) || GetLastError() != 87)
        ExitProcess(18);
    if (GetACP() == 65001) {
        static const char path[] = "C:\\Caf\xc3\xa9\\Case.Name";
        check_ansi("C:\\Caf\xc3\xa9", path, sizeof path, 20);
    } else if (GetACP() == 1252) {
        static const char path[] = "C:\\Caf\xe9\\Case.Name";
        check_ansi("C:\\Caf\xe9", path, sizeof path, 20);
    } else ExitProcess(19);
}

void mainCRTStartup(void) {
    static const W list[] = L"C:\\Missing;C:\\;";
    static const W full[] = L"C:\\Case.Name";
    W out[512], *part = 0;
    unsigned required = sizeof(full) / sizeof(W);
    if (SearchPathW(list, L"Case", L".Name", 0, 0, &part) != required)
        ExitProcess(1);
    out[0] = 'Z';
    if (SearchPathW(list, L"Case", L".Name", required - 1, out, &part) != required || out[0] != 'Z')
        ExitProcess(2);
    if (SearchPathW(list, L"Case", L".Name", required, out, &part) != required - 1 ||
        !same(out, full) || part != out + 3 || !same(part, L"Case.Name"))
        ExitProcess(3);
    if (!SearchPathW(L"C:\\Windows", full, L".exe", 512, out, 0) || !same(out, full))
        ExitProcess(4);
    if (SearchPathW(list, L"Windows", 0, 512, out, 0) || GetLastError() != 2)
        ExitProcess(5);
    if (!SearchPathW(0, L"kernel32", L".dll", 512, out, &part) || !same(part, L"kernel32.dll"))
        ExitProcess(6);
    if (SearchPathW(0, L"does-not-exist-WXE", L".exe", 512, out, 0) || GetLastError() != 2)
        ExitProcess(7);
    ansi();
    volumes();
    ExitProcess(0);
}
