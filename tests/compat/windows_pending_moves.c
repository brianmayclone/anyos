// SPDX-License-Identifier: MIT
// MOVEFILE_DELAY_UNTIL_REBOOT. Argument 1 leaves orders for the next start,
// 2 checks them after it. windows_pending_moves.py prepares files that
// must stay. The result is in DIR\result1.txt or result2.txt.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define CALL __stdcall
API int CALL MoveFileExW(const W *, const W *, U);
API int CALL MoveFileExA(const char *, const char *, U);
API U CALL GetLastError(void);
API H CALL CreateFileW(const W *, U, U, void *, U, U, H);
API int CALL WriteFile(H, const void *, U, U *, void *);
API int CALL ReadFile(H, void *, U, U *, void *);
API int CALL CloseHandle(H);
API U CALL GetFileAttributesW(const W *);
API int CALL SetFileAttributesW(const W *, U);
API int CALL CreateDirectoryW(const W *, void *);
API const W *CALL GetCommandLineW(void);
API __declspec(noreturn) void CALL ExitProcess(U);
API long CALL RegOpenKeyExW(H, const W *, U, U, H *);
API long CALL RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API long CALL RegCloseKey(H);

#ifdef _M_IX86
#define DIR(x) L"C:\\ProgramData\\Pending32\\" x
#define DIRA(x) "C:\\ProgramData\\Pending32\\" x
#else
#define DIR(x) L"C:\\ProgramData\\Pending64\\" x
#define DIRA(x) "C:\\ProgramData\\Pending64\\" x
#endif
#define NONE ~0u
enum { REPLACE = 1, COPY = 2, DELAY = 4 };

static int put(const W *path, char c) {
    U n = 0;
    H f = CreateFileW(path, 0x40000000, 0, 0, 2, 0, 0);
    if (f == (H)-1) return 0;
    int ok = WriteFile(f, &c, 1, &n, 0);
    return CloseHandle(f) && ok && n == 1;
}
static int get(const W *path) {
    char c = 0;
    U n = 0;
    H f = CreateFileW(path, 0x80000000, 1, 0, 3, 0, 0);
    if (f == (H)-1) return -1;
    int ok = ReadFile(f, &c, 1, &n, 0);
    CloseHandle(f);
    return ok && n == 1 ? c : -2;
}
static int gone(const W *path) { return GetFileAttributesW(path) == NONE; }
static int refused(const W *from, const W *to, U flags, U error) {
    return !MoveFileExW(from, to, flags) && GetLastError() == error;
}
// Whether the value exists. *units gets its length.
static int listed(U *units) {
    H key;
    U type = 0, bytes = 0;
    if (RegOpenKeyExW((H)0x80000002u, L"SYSTEM\\CurrentControlSet\\Control\\Session Manager", 0, 1, &key)) return 0;
    long error = RegQueryValueExW(key, L"PendingFileRenameOperations", 0, &type, 0, &bytes);
    RegCloseKey(key);
    *units = bytes / 2;
    return !error && type == 7;
}
#define CHECK(x) do { if (!(x)) return __LINE__; } while (0)

static U leave(void) {
    U before = 0, after = 0;
    listed(&before);
    CHECK(put(DIR(L"gone.txt"), 'a') && put(DIR(L"locked.txt"), 'b') && put(DIR(L"new.txt"), 'c'));
    CHECK(put(DIR(L"old.txt"), 'd') && put(DIR(L"other.txt"), 'e') && put(DIR(L"kept.txt"), 'f'));
    CHECK(put(DIR(L"narrow.txt"), 'g') && put(DIR(L"moved.txt"), 'h'));
    CHECK(CreateDirectoryW(DIR(L"work"), 0) && put(DIR(L"work\\Un.exe"), 'i'));
    CHECK(CreateDirectoryW(DIR(L"full"), 0) && put(DIR(L"full\\file"), 'j'));
    CHECK(SetFileAttributesW(DIR(L"locked.txt"), 1));
    // Refused, and nothing gets into the list
    CHECK(refused(DIR(L"missing.txt"), 0, DELAY, 2));
    CHECK(refused(DIR(L"gone.txt"), DIR(L"x"), DELAY | COPY, 87));
    CHECK(refused(0, 0, DELAY, 87));
    CHECK(refused(DIR(L"gone.txt"), L"\\\\server\\share\\x", DELAY, 5));
    CHECK(listed(&after) ? after == before : !before);
    // An uninstaller: its own file, then its folder
    CHECK(MoveFileExW(DIR(L"work\\Un.exe"), 0, DELAY | REPLACE));
    CHECK(listed(&after) && after > before);
    CHECK(MoveFileExW(DIR(L"work\\"), 0, DELAY | REPLACE));
    CHECK(MoveFileExW(DIR(L"gone.txt"), 0, DELAY) && MoveFileExW(DIR(L"locked.txt"), 0, DELAY));
    CHECK(MoveFileExW(DIR(L"full"), 0, DELAY)); // stays: it is not empty
    CHECK(MoveFileExW(DIR(L"new.txt"), DIR(L"old.txt"), DELAY | REPLACE));
    CHECK(MoveFileExW(DIR(L"other.txt"), DIR(L"kept.txt"), DELAY)); // stays: no replacing
    CHECK(MoveFileExW(DIR(L"moved.txt"), DIR(L"target.txt"), DELAY));
    CHECK(MoveFileExA(DIRA("narrow.txt"), 0, DELAY));
    // The cases of windows_pending_moves.py
    CHECK(MoveFileExW(DIR(L"open.txt"), DIR(L"planted.txt"), DELAY));
    CHECK(MoveFileExW(DIR(L"link\\safe.txt"), 0, DELAY));
    CHECK(MoveFileExW(DIR(L"foreign.txt"), DIR(L"planted.txt"), DELAY));
    // Nothing happens before the start
    CHECK(get(DIR(L"gone.txt")) == 'a' && get(DIR(L"work\\Un.exe")) == 'i' && get(DIR(L"old.txt")) == 'd');
    CHECK(gone(DIR(L"target.txt")));
    return 0;
}

static U check(void) {
    U units;
    CHECK(gone(DIR(L"work\\Un.exe")));
    CHECK(gone(DIR(L"work")));
    CHECK(gone(DIR(L"gone.txt")));
    CHECK(gone(DIR(L"locked.txt")));
    CHECK(gone(DIR(L"narrow.txt")));
    CHECK(get(DIR(L"full\\file")) == 'j');
    CHECK(gone(DIR(L"new.txt")) && get(DIR(L"old.txt")) == 'c');
    CHECK(get(DIR(L"other.txt")) == 'e' && get(DIR(L"kept.txt")) == 'f');
    CHECK(gone(DIR(L"moved.txt")) && get(DIR(L"target.txt")) == 'h');
    CHECK(!gone(DIR(L"link\\safe.txt")));
    CHECK(!gone(DIR(L"open.txt")));
    CHECK(!gone(DIR(L"foreign.txt")) && gone(DIR(L"planted.txt")));
    CHECK(!listed(&units));
    return 0;
}

void mainCRTStartup(void) {
    const W *end = GetCommandLineW();
    while (*end) ++end;
    int phase = end[-1];
    U line = phase == '1' ? leave() : phase == '2' ? check() : 1;
    char text[5];
    for (int i = 3; i >= 0; --i, line /= 10) text[i] = (char)('0' + line % 10);
    text[4] = '\n';
    U n;
    H f = CreateFileW(phase == '1' ? DIR(L"result1.txt") : DIR(L"result2.txt"), 0x40000000, 0, 0, 2, 0, 0);
    if (f == (H)-1 || !WriteFile(f, text, 5, &n, 0) || !CloseHandle(f)) ExitProcess(2);
    ExitProcess(0);
}
