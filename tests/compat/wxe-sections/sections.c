// SPDX-License-Identifier: MIT
// Code in a section with two views: one to write it, one to execute it.
// A program that generates code needs this if no page may be both.
// Built for x86, x64 and ARM64. Each line names the error of the system.
#include <stddef.h>
#include <stdint.h>

#define API __declspec(dllimport)
#define CALL __stdcall
typedef struct {
    void *base, *allocation;
    uint32_t allocated;
    uint16_t partition;
    size_t size;
    uint32_t state, protect, type;
} Region;
API void *CALL CreateFileMappingW(void *, void *, uint32_t, uint32_t, uint32_t, const uint16_t *);
API void *CALL MapViewOfFileEx(void *, uint32_t, uint32_t, uint32_t, size_t, void *);
API int CALL UnmapViewOfFile(const void *);
API int CALL CloseHandle(void *);
API void *CALL VirtualAlloc(void *, size_t, uint32_t, uint32_t);
API int CALL VirtualFree(void *, size_t, uint32_t);
API int CALL VirtualProtect(void *, size_t, uint32_t, uint32_t *);
API size_t CALL VirtualQuery(const void *, Region *, size_t);
API int CALL FlushInstructionCache(void *, const void *, size_t);
API void *CALL GetCurrentProcess(void);
API uint32_t CALL GetLastError(void);
API void CALL SetLastError(uint32_t);
API int __cdecl printf(const char *, ...);
API __declspec(noreturn) void __cdecl exit(int);

enum { NOACCESS = 1, READONLY = 2, READWRITE = 4, EXECUTE_READ = 0x20, EXECUTE_READWRITE = 0x40 };
enum { MAP_WRITE = 2, MAP_READ = 4, MAP_EXECUTE = 0x20 };
enum { COMMIT = 0x1000, RESERVE = 0x2000, RELEASE = 0x8000 };
#define SEC_RESERVE 0x04000000u
#define ANY_FILE ((void *)(intptr_t)-1)
#define MIB (1u << 20)
enum { SIZE = 16 * MIB, DISTANCE = 128 * MIB, PAGE = 4096, TRIES = 16 };

static int failed;

static void check(const char *what, int good) {
    uint32_t error = GetLastError();
    printf("%s %s: %s (error %u)\n", good ? "PASS" : "FAIL", NAME, what, good ? 0 : error);
    failed |= !good;
}

// For calls that Windows refuses. The number is what others compare with.
static void refused(const char *what, int done) {
    uint32_t error = GetLastError();
    printf("%s %s: refused, %s (error %u)\n", done ? "FAIL" : "PASS", NAME, what, error);
    failed |= done;
}

// A function that returns a number below 65536.
static size_t returns(uint8_t *code, uint32_t number) {
#if defined(__aarch64__)
    uint32_t words[] = {0x52800000u | number << 5, 0xd65f03c0u}; // mov w0, #number; ret
    __builtin_memcpy(code, words, sizeof words);
    return sizeof words;
#else
    code[0] = 0xb8; // mov eax, number; ret
    __builtin_memcpy(code + 1, &number, 4);
    code[5] = 0xc3;
    return 6;
#endif
}

static int run(uint8_t *code, uint8_t *writable, uint32_t number) {
    size_t size = returns(writable, number);
    FlushInstructionCache(GetCurrentProcess(), code, size);
    return ((int(__cdecl *)(void))code)() == (int)number;
}

static uint32_t state(const void *address) {
    Region region;
    return VirtualQuery(address, &region, sizeof region) ? region.state : 0;
}

static uint32_t protection(const void *address) {
    Region region;
    return VirtualQuery(address, &region, sizeof region) ? region.protect : 0;
}

// Both views at a fixed distance. Another thread may take the free range
// between the two steps, so this is tried again a few times.
static int map_pair(void *section, uint8_t **code, uint8_t **writable) {
    for (int i = 0; i < TRIES; i++) {
        uint8_t *place = VirtualAlloc(NULL, DISTANCE + SIZE, RESERVE, NOACCESS);
        if (!place) return 0;
        VirtualFree(place, 0, RELEASE);
        *code = MapViewOfFileEx(section, MAP_READ | MAP_EXECUTE, 0, 0, SIZE, place);
        if (!*code) {
            if (GetLastError() == 487) continue; // the place is taken
            return 0;
        }
        *writable = MapViewOfFileEx(section, MAP_WRITE, 0, 0, SIZE, place + DISTANCE);
        if (*writable) return 1;
        uint32_t error = GetLastError();
        UnmapViewOfFile(*code);
        SetLastError(error);
        if (error != 487) return 0;
    }
    return 0;
}

static void pair(const char *kind, uint32_t flags) {
    uint32_t old;
    uint8_t *code = NULL, *writable = NULL;
    printf("-- %s\n", kind);
    void *section = CreateFileMappingW(ANY_FILE, NULL, EXECUTE_READWRITE | flags, 0, SIZE, NULL);
    check("section that allows to execute", section != NULL);
    if (!section) return;
    int mapped = map_pair(section, &code, &writable);
    check("two views 128 MiB apart", mapped);
    check("close the section, keep the views", CloseHandle(section));
    if (!mapped) return;

    if (flags & SEC_RESERVE) {
        check("nothing is committed at first", state(code) == RESERVE && state(writable) == RESERVE);
        check("commit 1 MiB in the view to write", VirtualAlloc(writable, MIB, COMMIT, READWRITE) == writable);
        printf("     state: code %x, writable %x, next piece %x\n", state(code), state(writable), state(code + MIB));
        check("the other view shows it", state(code) == COMMIT);
        check("the next piece stays reserved", state(code + MIB) == RESERVE && state(writable + MIB) == RESERVE);
    }
    printf("     protection: code %x, writable %x\n", protection(code), protection(writable));
    check("one view executes, the other writes",
          protection(code) == EXECUTE_READ && protection(writable) == READWRITE);
    if (protection(code) != EXECUTE_READ || protection(writable) != READWRITE) return;

    check("write in one view, execute in the other", run(code, writable, 1234));
    check("change it and execute again", run(code, writable, 4321));
    if (flags & SEC_RESERVE) {
        check("commit the next piece", VirtualAlloc(writable + MIB, MIB, COMMIT, READWRITE) == writable + MIB);
        check("execute there", run(code + MIB, writable + MIB, 77));
        check("the first piece is still there", ((int(__cdecl *)(void))code)() == 4321);
        refused("commit pages to write in the view to execute",
                VirtualAlloc(code + 2 * MIB, MIB, COMMIT, READWRITE) != NULL && protection(code + 2 * MIB) == READWRITE);
    } else {
        check("last page without access", VirtualProtect(writable + SIZE - PAGE, PAGE, NOACCESS, &old));
        check("the other view keeps its last page",
              protection(code + SIZE - PAGE) == EXECUTE_READ && protection(writable + SIZE - PAGE) == NOACCESS);
    }
    refused("make the view to execute writable", VirtualProtect(code, PAGE, READWRITE, &old));
    refused("make the view to write executable", VirtualProtect(writable, PAGE, EXECUTE_READ, &old));
    check("unmap both", UnmapViewOfFile(writable) && UnmapViewOfFile(code));
}

// A section made for data never gets a view that executes.
static void data_only(void) {
    printf("-- section for data\n");
    uint32_t old;
    void *section = CreateFileMappingW(ANY_FILE, NULL, READWRITE, 0, MIB, NULL);
    check("section for data", section != NULL);
    if (!section) return;
    uint8_t *view = MapViewOfFileEx(section, MAP_READ | MAP_EXECUTE, 0, 0, MIB, NULL);
    refused("view to execute", view != NULL);
    view = MapViewOfFileEx(section, MAP_WRITE, 0, 0, MIB, NULL);
    check("view to write", view != NULL);
    if (view) {
        refused("make it executable later", VirtualProtect(view, PAGE, EXECUTE_READ, &old));
        UnmapViewOfFile(view);
    }
    CloseHandle(section);
}

// The usual way for code that is written only once.
static void private_memory(void) {
    printf("-- private memory\n");
    uint32_t old = 0;
    uint8_t *code = VirtualAlloc(NULL, 4 * PAGE, RESERVE | COMMIT, READWRITE);
    check("private memory", code != NULL);
    if (!code) return;
    size_t size = returns(code, 555);
    check("make it executable", VirtualProtect(code, 4 * PAGE, EXECUTE_READ, &old) && old == READWRITE);
    FlushInstructionCache(GetCurrentProcess(), code, size);
    if (protection(code) == EXECUTE_READ) check("execute it", ((int(__cdecl *)(void))code)() == 555);
    VirtualFree(code, 0, RELEASE);
}

void __cdecl mainCRTStartup(void) {
    private_memory();
    data_only();
    pair("section committed at once", 0);
    pair("section committed in pieces", SEC_RESERVE);
    printf("%s %s: all\n", failed ? "FAIL" : "PASS", NAME);
    exit(failed ? 1 : 42);
}
