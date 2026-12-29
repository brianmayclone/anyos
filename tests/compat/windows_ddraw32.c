// SPDX-License-Identifier: MIT
// Check PE32 DirectDraw7 discovery and software surface accounting.
#include <stdint.h>
typedef uint32_t U;
typedef struct {
    void **vt;
} Object;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U LoadLibraryA(const char *);
API void *GetProcAddress(U, const char *);
API int FreeLibrary(U);
typedef int(__stdcall *Callback)(const U *, char *, char *, void *, U);
API U DirectDrawEnumerateExA(Callback, void *, U);
API U DirectDrawCreate(const U *, Object **, void *);
API U DirectDrawCreateEx(const U *, Object **, const U *, void *);
static const U iid[] = {0x15e65ec0, 0x11d23b9c, 0x60002fb9, 0x5bea9797};
static const U invalid[] = {0, 0, 0, 0};
#define METHOD(o, n, ...) ((U(__stdcall *)(Object *, ##__VA_ARGS__))((o)->vt[n]))
#define DROP(o) METHOD(o, 2)(o)
#define MEMORY(o) METHOD(o, 23, U *, U *, U *)
#define LOCK(o) METHOD(o, 25, U, U *, U, U)
// The primary display has neither a GUID nor a monitor, an adapter has both.
static U found[4];
static int __stdcall adapter(const U *guid, char *desc, char *name, void *context, U monitor) {
    if (!guid != !monitor || !desc || !desc[0] || !name || !name[0] || !context)
        ExitProcess(1);
    for (U i = 0; guid && i < 4; ++i)
        found[i] = guid[i];
    ++*(U *)context;
    return 1;
}
static int __stdcall first_only(const U *guid, char *desc, char *name, void *context, U monitor) {
    if (guid || monitor || !desc || !name)
        ExitProcess(19);
    ++*(U *)context;
    return 0;
}
static int __stdcall mode(U *desc, void *context) {
    U *current = context;
    if (desc[0] != 124 || desc[2] != current[2] || desc[3] != current[3])
        ExitProcess(2);
    ++current[31];
    return 0;
}
// Programs that only want to know the display and its memory still use the
// first versions.
static void old_versions(void) {
    static const U second[] = {0xb3a6f3e0, 0x11cf2b43, 0xaa00dea2, 0x5633b900};
    static const U fourth[] = {0x9c59509a, 0x11d139bd, 0xc0004a8c, 0xc530d94f};
    Object *first = 0, *d = 0, *same = 0;
    if (DirectDrawCreate(0, &first, 0) || !first || !DirectDrawCreate(0, 0, 0))
        ExitProcess(14);
    static U mode[32] = {108}, caps[96] = {380}, identity[269];
    mode[27] = caps[95] = identity[266] = 123;
    if (METHOD(first, 12, U *)(first, mode) || !mode[2] || !mode[3] || mode[18] != 32 || mode[21] != 32 ||
        mode[0] != 108 || mode[27] != 123 || METHOD(first, 11, U *, U *)(first, 0, caps) || !caps[15] || caps[95] != 123)
        ExitProcess(15);
    U kind = 0x4040, total = 0, left = 0;
    if (METHOD(first, 0, const U *, Object **)(first, second, &d) || !d || d == first ||
        METHOD(d, 23, U *, U *, U *)(d, &kind, &total, &left) || total != caps[15] || left > total || DROP(d))
        ExitProcess(16);
    if (METHOD(first, 0, const U *, Object **)(first, fourth, &d) || METHOD(d, 27, U *, U)(d, identity, 0) ||
        !identity[0] || identity[266] != 123 || DROP(d))
        ExitProcess(17);
    if (METHOD(first, 0, const U *, Object **)(first, iid, &d) || METHOD(d, 0, const U *, Object **)(d, iid, &same) ||
        same != d || DROP(d) != 1 || DROP(same) || !METHOD(first, 0, const U *, Object **)(first, invalid, &d) || d || DROP(first))
        ExitProcess(18);
}
void mainCRTStartup(void) {
    U dll = LoadLibraryA("ddraw.dll"), count = 0;
    U(__stdcall * enumerate)(Callback, void *, U) = GetProcAddress(dll, "DirectDrawEnumerateExA");
    U(__stdcall * create)(const U *, Object **, const U *, void *) =
        GetProcAddress(dll, "DirectDrawCreateEx");
    if (!dll || !enumerate || !create || enumerate(adapter, &count, 0) || count != 1 ||
        enumerate(first_only, &count, 1) || count != 2 || enumerate(adapter, &count, 1) || count != 4 ||
        !DirectDrawEnumerateExA(adapter, &count, 8) || count != 4)
        ExitProcess(3);
    Object *named = 0;
    if (create(found, &named, iid, 0) || !named || DROP(named) || !create(invalid, &named, iid, 0) || named)
        ExitProcess(20);
    Object *d = 0, *s = 0, *other = 0;
    if (!DirectDrawCreateEx(0, &d, invalid, 0) || d || create(0, &d, iid, 0) || !d ||
        METHOD(d, 0, const U *, Object **)(d, iid, &other) || other != d || DROP(other) != 1)
        ExitProcess(4);
    if (METHOD(d, 20, U, U)(d, 0, 8) || METHOD(d, 26)(d))
        ExitProcess(5);
    static U current[32] = {124};
    if (METHOD(d, 12, U *)(d, current) || !current[2] || !current[3] ||
        current[4] != 4 * current[3] || current[18] != 32 || current[21] != 32 ||
        current[22] != 0xff0000 || METHOD(d, 8, U, U, U *, void *)(d, 0, 0, current, mode) ||
        current[31] != 1)
        ExitProcess(6);
    static U identity[269], hw[96] = {380}, sw[96] = {380};
    identity[268] = hw[95] = sw[95] = 123;
    if (METHOD(d, 27, U *, U)(d, identity, 0) || !identity[0] || !identity[128] ||
        identity[268] != 123 || METHOD(d, 11, U *, U *)(d, hw, sw) || hw[95] != 123 ||
        sw[95] != 123 || !(hw[1] & 0x02000000) || hw[15] || !sw[15] || sw[16] > sw[15])
        ExitProcess(7);
    U caps[4] = {0}, total = 0, left = 0;
    static const U classes[] = {0x4200, 0x10007000, 0x10005000, 0x10004040};
    for (U i = 0; i < 4; i++) {
        caps[0] = classes[i];
        if (MEMORY(d)(d, caps, &total, &left) || left > total || (i < 3 && total))
            ExitProcess(8);
    }
    if (!total || total != sw[15] || left < 16384 || !MEMORY(d)(d, caps, 0, 0))
        ExitProcess(9);
    static U desc[31] = {124, 7, 64, 64, [26] = 0x10004040}, locked[31] = {124};
    if (METHOD(d, 6, U *, Object **, U)(d, desc, &s, 0) || !s || LOCK(s)(s, 0, locked, 1, 0) ||
        !locked[9] || locked[4] != 256 || !LOCK(s)(s, 0, locked, 1, 0))
        ExitProcess(10);
    ((U *)locked[9])[4095] = 0x112233;
    if (METHOD(s, 32, U)(s, 0) || LOCK(s)(s, 0, locked, 16, 0) ||
        ((U *)locked[9])[4095] != 0x112233 || METHOD(s, 32, U)(s, 0))
        ExitProcess(11);
    if (DirectDrawCreateEx(0, &other, iid, 0) || MEMORY(other)(other, caps, 0, &left) ||
        left > total - 16384 || DROP(d) != 1 || DROP(s))
        ExitProcess(12);
    if (MEMORY(other)(other, caps, 0, &left) || left != total || DROP(other) || !FreeLibrary(dll))
        ExitProcess(13);
    old_versions();
    ExitProcess(0);
}
