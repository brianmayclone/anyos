// SPDX-License-Identifier: MIT
// ARM64 UCRT FILE, varargs (including stack slots), initializer and exit order.
typedef unsigned long long SIZE_T;
typedef unsigned short WCHAR;
typedef struct File FILE;
typedef void (*Init)(void);

#define IMPORT __declspec(dllimport)
IMPORT unsigned GetCurrentProcessId(void);
IMPORT int DeleteFileW(const WCHAR *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
IMPORT FILE *fopen(const char *, const char *);
IMPORT int fprintf(FILE *, const char *, ...);
IMPORT int printf(const char *, ...);
IMPORT SIZE_T fwrite(const void *, SIZE_T, SIZE_T, FILE *);
IMPORT SIZE_T fread(void *, SIZE_T, SIZE_T, FILE *);
IMPORT long ftell(FILE *);
IMPORT int fseek(FILE *, long, int);
IMPORT int fflush(FILE *);
IMPORT int fclose(FILE *);
IMPORT int feof(FILE *);
IMPORT int ferror(FILE *);
IMPORT void _initterm(Init *, Init *);
IMPORT int atexit(Init);
IMPORT __declspec(noreturn) void exit(int);

static int phase;

static void first(void) { phase = 1; }
static void second(void) { phase = phase == 1 ? 2 : -1; }
static void before_finish(void) { phase = phase == 2 ? 3 : -1; }
static void finish(void) {
    if (phase != 3 || printf("wxe-stdio OK atexit=%d\n", phase) <= 0) ExitProcess(119);
}

static int roundtrip(FILE *f) {
    static const char expected[] = "ARM64 -17 4000000000 12345678abc 2.50 Z 001f tail";
    static const unsigned char bytes[] = {0, 0xff, 13, 10, 0x1a, 0};
    unsigned char buf[sizeof(expected) - 1 + sizeof(bytes)];
    // Last two variadic arguments start at the incoming SP on Windows ARM64.
    int n = fprintf(f, "%s %d %u %llx %.2f %c %04x %s", "ARM64", -17, 4000000000u,
                    0x12345678abcULL, 2.5, 'Z', 31u, "tail");
    if (n != (int)sizeof(expected) - 1) return 111;
    if (fwrite(bytes, 2, 3, f) != 3 || fflush(f)) return 112;
    if (ftell(f) != (long)sizeof(buf) || fseek(f, 0, 0) || ftell(f)) return 113;
    if (fread(buf, 1, sizeof(buf), f) != sizeof(buf)) return 114;
    for (int i = 0; i < n; i++) if (buf[i] != expected[i]) return 115;
    for (unsigned i = 0; i < sizeof(bytes); i++) if (buf[n + i] != bytes[i]) return 116;
    if (fread(buf, 1, 1, f) || !feof(f) || ferror(f)) return 117;
    return 42;
}

void mainCRTStartup(void) {
    Init init[] = {first, 0, second};
    _initterm(init, init + 3);
    if (phase != 2 || atexit(finish) || atexit(before_finish)) ExitProcess(109);

    static char path[] = "C:\\test\\stdio-00000000.tmp";
    WCHAR wide[sizeof(path)];
    unsigned pid = GetCurrentProcessId();
    for (int i = 0; i < 8; i++) {
        path[sizeof("C:\\test\\stdio-") - 1 + i] = "0123456789abcdef"[pid & 15];
        pid >>= 4;
    }
    for (unsigned i = 0; i < sizeof(path); i++) wide[i] = path[i];
    FILE *f = fopen(path, "w+bx");
    if (!f) ExitProcess(110);
    int status = roundtrip(f);
    int closed = fclose(f);
    if (!DeleteFileW(wide) || closed) ExitProcess(118);
    if (status != 42) ExitProcess(status);
    exit(42);
}
