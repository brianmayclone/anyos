// SPDX-License-Identifier: MIT
// PE64 probe of the ATL 3 interface map and legacy module layouts.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t P;
typedef uint8_t Id[16];
#ifdef _WIN32
#define IMPORT __declspec(dllimport)
void *memset(void *dst, int c, size_t n) {
    for (size_t i = 0; i < n; ++i) ((uint8_t *)dst)[i] = (uint8_t)c;
    return dst;
}
IMPORT __declspec(noreturn) void ExitProcess(U);
IMPORT void *GetModuleHandleA(const char *);
IMPORT void *GetProcAddress(void *, const char *);
#else
#define IMPORT
#endif
typedef U (*Handler)(void *, const Id, void **, P);
typedef struct { const uint8_t *id; P data; Handler handler; } Entry;
IMPORT U AtlModuleInit(void *, void *, void *);
IMPORT U AtlModuleTerm(void *);
IMPORT U AtlModuleAddTermFunc(void *, void (*)(P), P);
IMPORT U AtlInternalQueryInterface(void *, const Entry *, const Id, void **);
IMPORT void *AtlComPtrAssign(void **, void *);

static const Id identity = {[8]=0xc0,[15]=0x46};
static const Id first = {1}, second = {2}, third = {3}, denied = {4}, missing = {5};
typedef struct { void **table; U refs; } Face;
typedef struct { P padding; Face left, right; } Host;
static U retain(Face *f) { return ++f->refs; }
static U release(Face *f) { return --f->refs; }
static void *methods[] = { NULL, retain, release };
static Host object = {0, {methods,1}, {methods,1}};
static unsigned calls;
static U handler(void *self, const Id iid, void **out, P data) {
    ++calls;
    if (self != &object || data != UINT64_C(0x100000012)) return 0x80004005;
    if (iid[0] == 4) return 0x80070005;
    if (iid[0] != 3) return 0x80004002;
    *out = &object.right;
    retain(&object.right);
    return 0;
}
static U decline(void *self, const Id iid, void **out, P data) {
    (void)self; (void)iid; (void)out; (void)data;
    return 0x80004002;
}
static const Entry entries[] = {
    {first,offsetof(Host,left),(Handler)1},
    {NULL,0,decline},
    {second,offsetof(Host,right),(Handler)1},
    {third,UINT64_C(0x100000012),handler},
    {denied,UINT64_C(0x100000012),handler},
    {NULL,0,NULL}
};

static U interfaces(void) {
    void *out = NULL;
    if (AtlInternalQueryInterface(&object, entries, identity, &out) ||
        out != &object.left || object.left.refs != 2) return 10;
    if (AtlComPtrAssign(&out, out) != &object.left || object.left.refs != 2) return 11;
    if (AtlComPtrAssign(&out, &object.right) != &object.right ||
        object.left.refs != 1 || object.right.refs != 2) return 12;
    if (AtlComPtrAssign(&out, NULL) || out || object.right.refs != 1) return 13;
    if (AtlInternalQueryInterface(&object, entries, second, &out) ||
        out != &object.right || release(out) != 1) return 14;
    if (AtlInternalQueryInterface(&object, entries, third, &out) ||
        out != &object.right || release(out) != 1 || calls != 1) return 15;
    if (AtlInternalQueryInterface(&object, entries, denied, &out) != 0x80070005 ||
        out || calls != 2) return 16;
    out = &object;
    if (AtlInternalQueryInterface(&object, entries, missing, &out) != 0x80004002 || out) return 17;
    if (AtlInternalQueryInterface(&object, entries, first, NULL) != 0x80004003) return 18;
    return 0;
}

static U started, stopped, count;
static P values[2];
static void object_main(int starting) {
    if (starting) ++started;
    else ++stopped;
}
static void terminate(P tag) {
    if (count < 2) values[count] = tag;
    ++count;
}
static U lifecycle(U size) {
    // Use fixed offsets as an ABI check independent of the DLL's C layout.
    P module[32] = {0}, map[18] = {0};
    P guard = UINT64_C(0xaa55aa55bb66bb66);
    P instance = UINT64_C(0x140000000);
    module[0] = size;
    module[size/8] = guard;
    map[0] = (P)first;
    if (size != 176) {
        module[22] = 0x300;
        module[25] = (P)first;
        map[8] = (P)object_main;
    }
    started = stopped = count = 0;
    if (AtlModuleInit(module, map, (void *)instance)) return 20;
    if (module[1] != instance || module[2] != instance || module[3] != instance ||
        module[4] != (P)map || !module[6] || module[size/8] != guard) return 21;
    if (size != 176 && (module[22] != 0x300 || module[25] != (P)first || started != 1)) return 22;
    map[4] = (P)&object.left;
    retain(&object.left);
    if (AtlModuleAddTermFunc(module, terminate, UINT64_C(0x12345678abcdef00)) ||
        AtlModuleAddTermFunc(module, terminate, 42)) return 23;
    if (AtlModuleTerm(module)) return 24;
    if (module[size/8] != guard || object.left.refs != 1 || map[4]) return 25;
    if (size == 176) return count || started || stopped ? 26 : 0;
    if (stopped != 1 || count != 2 || values[0] != 42 ||
        values[1] != UINT64_C(0x12345678abcdef00)) return 27;
    return 0;
}

static U run(void) {
#ifdef _WIN32
    void *dll = GetModuleHandleA("atl.dll");
    if (!dll) return 1;
    static const struct { const char *name; P ordinal; } exports[] = {
        {"AtlModuleInit",16}, {"AtlModuleTerm",21}, {"AtlComPtrAssign",30},
        {"AtlInternalQueryInterface",32}, {"AtlModuleAddTermFunc",58}
    };
    for (U i = 0; i < sizeof exports / sizeof exports[0]; ++i) {
        void *named = GetProcAddress(dll, exports[i].name);
        if (!named || named != GetProcAddress(dll, (const char *)exports[i].ordinal))
            return 2 + i;
    }
#endif
    U status = interfaces();
    if (!status) status = lifecycle(248);
    if (!status) status = lifecycle(240);
    if (!status) status = lifecycle(176);
    P invalid = 175;
    if (!status && AtlModuleInit(&invalid, NULL, NULL) != 0x80070057) return 28;
    return status;
}
#ifdef _WIN32
void mainCRTStartup(void) { ExitProcess(run()); }
#else
int main(void) { return (int)run(); }
#endif
