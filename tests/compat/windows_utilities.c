// SPDX-License-Identifier: MIT
// #3160. Run without arguments. Only the test's own child is a taskkill
// candidate. All files and the HKCU key are new and private to this run.
#include <stdint.h>
typedef unsigned U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { U size; W *names[3]; U numbers[7], flags; W show, extra; void *data; H streams[3]; } Startup;
typedef struct { H process, thread; U pid, tid; } Process;
#define API __declspec(dllimport) __stdcall
__declspec(noreturn) void API ExitProcess(U);
U API GetCurrentProcessId(void);
U API GetModuleFileNameW(H, W *, U);
__declspec(dllimport) W *__stdcall GetCommandLineW(void);
void API Sleep(U);
int API CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, Startup *, Process *);
U API WaitForSingleObject(H, U);
int API GetExitCodeProcess(H, U *);
int API TerminateProcess(H, U);
U API GetTempPathW(U, W *);
int API CreateDirectoryW(const W *, void *);
int API RemoveDirectoryW(const W *);
U API GetCurrentDirectoryW(U, W *);
int API SetCurrentDirectoryW(const W *);
H API CreateFileW(const W *, U, U, void *, U, U, H);
int API ReadFile(H, void *, U, U *, void *);
int API WriteFile(H, const void *, U, U *, void *);
int API DeleteFileW(const W *);
int API CloseHandle(H);
H API GetStdHandle(U);
void API OutputDebugStringA(const char *);
long API RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
long API RegSetValueExW(H, const W *, U, U, const void *, U);
long API RegCloseKey(H);
long API RegDeleteKeyW(H, const W *);

#ifdef _WIN64
#define SYSTEM L"C:\\Windows\\System32\\"
#define TAG "UTIL64 "
#else
#define SYSTEM L"C:\\Windows\\SysWOW64\\"
#define TAG "UTIL32 "
#endif
#define HKCU 0x80000001u
static U failures;
static W *put(W *s, const W *p) {
    while (*p) *s++ = *p++;
    *s = 0;
    return s;
}
static W *digits(W *s, U n) {
    W tmp[11], *p = tmp + 10;
    *p = 0;
    do { *--p = '0' + n % 10; } while ((n /= 10));
    return put(s, p);
}
static char *append(char *s, const char *p) {
    while (*p) *s++ = *p++;
    *s = 0;
    return s;
}
static void record(const char *test, int ok, U value) {
    char text[128];
    W num[11];
    char *p = append(append(append(text, TAG), test), ok ? " PASS value=" : " FAIL value=");
    digits(num, value);
    for (U i = 0; num[i]; ++i) *p++ = (char)num[i];
    append(p, "\n");
    OutputDebugStringA(text);
    if (!ok) ++failures;
}

static char content[65536];
static int read_text(const W *path) {
    H f = CreateFileW(path, 0x80000000u, 1, 0, 3, 0, 0);
    if (f == (H)-1) return 0;
    U size = 0, got;
    int ok = 0;
    while (size < sizeof content - 1 && ReadFile(f, content + size, sizeof content - 1 - size, &got, 0)) {
        if (!got) { ok = 1; break; }
        size += got;
    }
    CloseHandle(f);
    content[size] = 0;
    for (U i = 0; i < size; ++i) if (!content[i]) return 0;
    return ok;
}
static int contains(const char *needle) {
    if (!*needle) return !content[0];
    for (U i = 0; content[i]; ++i) {
        U j = 0;
        while (needle[j] && needle[j] == content[i+j]) ++j;
        if (!needle[j]) return 1;
    }
    return 0;
}

// Never infer success from the child's exit alone when checking output.
static void run(const char *test, const W *exe, const W *args, U expected, const char *needle) {
    static W line[1024], path[128];
    static Startup si;
    struct { U size; void *sd; int inherit; } share = {sizeof share, 0, 1};
    H file = CreateFileW(L"result.txt", 0x40000000, 3, &share, 1, 0, 0);
    if (file == (H)-1) { record(test, 0, 10001); return; }
    put(put(path, SYSTEM), exe);
    put(put(put(line, exe), L" "), args);
    si.size = sizeof si;
    si.flags = 0x100;
    si.streams[0] = GetStdHandle(-10);
    si.streams[1] = file;
    si.streams[2] = GetStdHandle(-12);
    Process p;
    U rc = UINT32_MAX;
    int ok = CreateProcessW(path, line, 0, 0, 1, 0, 0, 0, &si, &p);
    CloseHandle(file);
    if (ok) {
        CloseHandle(p.thread);
        ok = !WaitForSingleObject(p.process, 15000) && GetExitCodeProcess(p.process, &rc);
        CloseHandle(p.process);
    }
    ok = ok && rc == expected && (!needle || (read_text(L"result.txt") && contains(needle)));
    if (!DeleteFileW(L"result.txt")) ok = 0;
    record(test, ok, rc);
}

static void registry(void) {
    W key[48], args[96];
    digits(put(key, L"WXE3160-"), GetCurrentProcessId());
    H h;
    U mode;
    if (RegCreateKeyExW(HKCU, key, 0, 0, 0, 2, 0, &h, &mode)) {
        record("reg-create", 0, 0);
        return;
    }
    if (mode != 1) {
        RegCloseKey(h);
        record("reg-existing", 0, mode);
        return;
    }
    static const W value[] = L"unique3160";
    long rc = RegSetValueExW(h, L"Present", 0, 1, value, sizeof value);
    RegCloseKey(h);
    record("reg-write", !rc, rc);
    W *end = put(put(args, L"query HKCU\\"), key);
    put(end, L" /v Present");
    run("reg-value", L"reg.exe", args, 0, "REG_SZ    unique3160");
    put(end, L" /v Absent");
    run("reg-missing", L"reg.exe", args, 1, 0);
    rc = RegDeleteKeyW(HKCU, key);
    record("reg-clean", !rc, rc);
}

static void tasks(void) {
    static W own[512], args[80], line[] = L"probe.exe sleeper";
    static Startup si;
    Process p;
    si.size = sizeof si;
    U n = GetModuleFileNameW(0, own, 512);
    if (!n || n >= 512 || !CreateProcessW(own, line, 0, 0, 0, 0, 0, 0, &si, &p)) {
        record("child-start", 0, 0);
        return;
    }
    CloseHandle(p.thread);
    char row[16] = "\t";
    digits(args, p.pid);
    U i = 1;
    while (args[i-1]) { row[i] = (char)args[i-1]; ++i; }
    append(row+i, "\r\n");
    run("tasklist-child", L"tasklist.exe", L"", 0, row);
    W *end = digits(put(args, L"/f /pid "), p.pid);
    put(end, L" /invalid");
    run("taskkill-invalid", L"taskkill.exe", args, 1, 0);
    U waited = WaitForSingleObject(p.process, 0);
    record("child-still-live", waited == 258, waited);
    if (waited == 258) {
        *end = 0;
        run("taskkill-child", L"taskkill.exe", args, 0, "Termination requested");
        U rc = UINT32_MAX;
        int ok = !WaitForSingleObject(p.process, 5000) && GetExitCodeProcess(p.process, &rc);
        record("child-exit", ok && rc == 1, rc);
    }
    if (WaitForSingleObject(p.process, 0) == 258) {
        TerminateProcess(p.process, 95); // Only our own still-running test child.
        WaitForSingleObject(p.process, 5000);
    }
    CloseHandle(p.process);
}

static const char sample[] = "First line\r\nHELLO test\r\n";
static int write_sample(void) {
    H f = CreateFileW(L"source\\file.txt", 0x40000000, 0, 0, 1, 0, 0);
    if (f == (H)-1) return 0;
    U done;
    int ok = WriteFile(f, sample, sizeof sample - 1, &done, 0) && done == sizeof sample - 1;
    return CloseHandle(f) && ok;
}
static int same_file(const W *path) {
    if (!read_text(path)) return 0;
    for (U i = 0; i < sizeof sample; ++i) if (content[i] != sample[i]) return 0;
    return 1;
}
static void parser_cases(void) {
    W many[257];
    for (U i = 0; i < 128; ++i) {
        many[i * 2] = 'x';
        many[i * 2 + 1] = ' ';
    }
    many[256] = 0;
    run("choice-quote", L"choice.exe", L"/c \"yn", 255, 0);
    run("choice-many", L"choice.exe", many, 255, 0);
    run("robocopy-quote", L"robocopy.exe", L"\"source", 16, 0);
    run("robocopy-many", L"robocopy.exe", many, 16, 0);
    H h = CreateFileW(L"foo.exe", 0x40000000, 0, 0, 1, 0, 0);
    if (h == (H)-1) { record("where-fixture", 0, 0); return; }
    CloseHandle(h);
    run("where-glob", L"where.exe", L".\\foo*", 0, "foo.exe\r\n");
    U lines = 0;
    for (U i = 0; content[i]; ++i) if (content[i] == '\n') ++lines;
    record("where-single", lines == 1, lines);
    run("where-extension", L"where.exe", L".\\fo?", 0, "foo.exe\r\n");
    DeleteFileW(L"foo.exe");
}

static void file_cases(void) {
    int src = CreateDirectoryW(L"source", 0);
    int x = CreateDirectoryW(L"target x", 0);
    int r = CreateDirectoryW(L"target r", 0);
    int ready = src && write_sample();
    record("fixtures", ready && x && r, 0);
    if (ready) {
        run("findstr", L"findstr.exe", L"/i /c:hello source\\file.txt", 0, "HELLO test\r\n");
        run("findstr-absent", L"findstr.exe", L"/i /c:absent source\\file.txt", 1, "");
        run("icacls", L"icacls.exe", L"source\\file.txt", 0, "SDDL: O:");
        if (x) {
            run("xcopy", L"xcopy.exe", L"source\\file.txt \"target x\" /y", 0, 0);
            record("xcopy-bytes", same_file(L"target x\\file.txt"), 0);
            DeleteFileW(L"target x\\file.txt");
        }
        if (r) {
            run("robocopy", L"robocopy.exe", L"source \"target r\" file.txt", 1, 0);
            record("robocopy-bytes", same_file(L"target r\\file.txt"), 0);
            DeleteFileW(L"target r\\file.txt");
        }
    }
    run("icacls-missing", L"icacls.exe", L"missing.txt", 1, 0);
    if (x) run("xcopy-missing", L"xcopy.exe", L"missing.txt \"target x\" /y", 1, 0);
    if (r) run("robocopy-missing", L"robocopy.exe", L"missing \"target r\" file.txt", 8, 0);
    if (src) {
        DeleteFileW(L"source\\file.txt");
        record("clean-source", RemoveDirectoryW(L"source"), 0);
    }
    if (x) record("clean-x", RemoveDirectoryW(L"target x"), 0);
    if (r) record("clean-r", RemoveDirectoryW(L"target r"), 0);
}

void mainCRTStartup(void) {
    const W *line = GetCommandLineW();
    U len = 0;
    while (line[len]) ++len;
    if (len >= 8) {
        U i = 0;
        while (i < 8 && line[len-8+i] == L" sleeper"[i]) ++i;
        if (i == 8) { Sleep(60000); ExitProcess(94); }
    }
    static W previous[512], temp[512];
    U n = GetTempPathW(512, temp), saved = GetCurrentDirectoryW(512, previous);
    if (!n || n > 470 || temp[n-1] != '\\' || !saved || saved >= 512) ExitProcess(90);
    digits(put(temp + n, L"WXE 3160-"), GetCurrentProcessId());
    if (!CreateDirectoryW(temp, 0)) ExitProcess(91);
    if (!SetCurrentDirectoryW(temp)) { RemoveDirectoryW(temp); ExitProcess(92); }
    run("where", L"where.exe", L"/q cmd.exe", 0, "");
    run("where-missing", L"where.exe", L"/q .\\absent3160.exe", 1, "");
    run("choice", L"choice.exe", L"/c yn /t 0 /d n", 2, "n\r\n");
    run("choice-invalid", L"choice.exe", L"/c yn /t 0 /d z", 255, 0);
    run("tasklist", L"tasklist.exe", L"", 0, "Image Name\tPID");
    run("tasklist-invalid", L"tasklist.exe", L"/invalid", 1, 0);
    run("sc", L"sc.exe", L"query", 0, 0);
    run("sc-missing", L"sc.exe", L"query WXE3160NoSuchService", 1, 0);
    registry();
    tasks();
    parser_cases();
    file_cases();
    record("clean-temp", SetCurrentDirectoryW(previous) && RemoveDirectoryW(temp), 0);
    U total = failures;
    record("summary", !total, total);
    ExitProcess(total);
}
