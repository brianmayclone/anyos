// SPDX-License-Identifier: MIT
// Walks type libraries through ITypeLib and ITypeInfo as a browser of them
// would. Each line of the file named by the argument is a path, or
// {GUID}/MAJOR.MINOR for a registered library.
// Exit code 0: every library opened and no description was refused.
// Free of system headers, so the layouts below also check those of the DLL.
#include <stddef.h>
#include <stdint.h>
typedef int32_t HRESULT;
typedef uint32_t UINT, DWORD, HREFTYPE;
typedef uint16_t WORD, *BSTR;
typedef struct { UINT a; WORD b, c; uint8_t d[8]; } GUID;
typedef struct ITypeInfo { void **vt; } ITypeInfo;
typedef struct ITypeLib { void **vt; } ITypeLib;
typedef struct TYPEDESC {
    union { struct TYPEDESC *lptdesc; struct ARRAYDESC *lpadesc; HREFTYPE hreftype; };
    WORD vt;
} TYPEDESC;
typedef struct ARRAYDESC { TYPEDESC tdescElem; WORD dims; struct { UINT count; int lower; } bounds[1]; } ARRAYDESC;
typedef struct { TYPEDESC tdesc; void *initial; WORD flags; } ELEMDESC;
typedef struct {
    int memid; void *codes; ELEMDESC *lprgelemdescParam; UINT funckind, invkind, callconv;
    int16_t cParams, cParamsOpt, oVft, cScodes; ELEMDESC elemdescFunc; WORD wFuncFlags;
} FUNCDESC;
typedef struct { int memid; BSTR schema; void *value; ELEMDESC elemdescVar; WORD flags; UINT varkind; } VARDESC;
typedef struct {
    GUID guid; UINT lcid, reserved; int ctor, dtor; BSTR schema; UINT size, typekind;
    WORD cFuncs, cVars, cImplTypes, cbSizeVft, cbAlignment, wTypeFlags, major, minor;
    TYPEDESC tdescAlias; uintptr_t idl; WORD idlflags;
} TYPEATTR;
typedef struct { GUID guid; UINT lcid, syskind; WORD wMajorVerNum, wMinorVerNum, wLibFlags; } TLIBATTR;
enum { VT_PTR = 26, VT_SAFEARRAY, VT_CARRAY, VT_USERDEFINED, TKIND_ALIAS = 6, REGKIND_NONE = 2 };
#define SUCCEEDED(hr) ((HRESULT)(hr) >= 0)
#define FAILED(hr) ((HRESULT)(hr) < 0)
#define E_FAIL ((HRESULT)0x80004005)
#define M(o, n, ...) (((HRESULT (*)(__VA_ARGS__))(o)->vt[n])
#define ITypeInfo_Release(o) M(o, 2, void *)(o))
#define ITypeInfo_GetTypeAttr(o, a) M(o, 3, void *, TYPEATTR **)(o, a))
#define ITypeInfo_GetFuncDesc(o, n, d) M(o, 5, void *, UINT, FUNCDESC **)(o, n, d))
#define ITypeInfo_GetVarDesc(o, n, d) M(o, 6, void *, UINT, VARDESC **)(o, n, d))
#define ITypeInfo_GetNames(o, id, a, n, c) M(o, 7, void *, int, BSTR *, UINT, UINT *)(o, id, a, n, c))
#define ITypeInfo_GetRefTypeOfImplType(o, n, r) M(o, 8, void *, UINT, HREFTYPE *)(o, n, r))
#define ITypeInfo_GetIDsOfNames(o, a, n, r) M(o, 10, void *, BSTR *, UINT, int *)(o, a, n, r))
#define ITypeInfo_GetDocumentation(o, id, a, b, c, d) \
    M(o, 12, void *, int, BSTR *, BSTR *, UINT *, BSTR *)(o, id, a, b, c, d))
#define ITypeInfo_GetRefTypeInfo(o, r, i) M(o, 14, void *, HREFTYPE, ITypeInfo **)(o, r, i))
#define ITypeInfo_ReleaseTypeAttr(o, a) M(o, 19, void *, void *)(o, a))
#define ITypeInfo_ReleaseFuncDesc(o, a) M(o, 20, void *, void *)(o, a))
#define ITypeInfo_ReleaseVarDesc(o, a) M(o, 21, void *, void *)(o, a))
#define ITypeLib_Release(o) M(o, 2, void *)(o))
#define ITypeLib_GetTypeInfoCount(o) M(o, 3, void *)(o))
#define ITypeLib_GetTypeInfo(o, n, i) M(o, 4, void *, UINT, ITypeInfo **)(o, n, i))
#define ITypeLib_GetLibAttr(o, a) M(o, 7, void *, TLIBATTR **)(o, a))
#define ITypeLib_GetDocumentation(o, id, a, b, c, d) \
    M(o, 9, void *, int, BSTR *, BSTR *, UINT *, BSTR *)(o, id, a, b, c, d))
#define ITypeLib_ReleaseTLibAttr(o, a) M(o, 12, void *, void *)(o, a))
int wvsprintfA(char *, const char *, __builtin_va_list);
void *GetStdHandle(UINT);
int WriteFile(void *, const void *, UINT, DWORD *, void *);
int ReadFile(void *, void *, UINT, DWORD *, void *);
void *CreateFileW(const WORD *, UINT, UINT, void *, UINT, UINT, void *);
DWORD GetTickCount(void);
WORD *GetCommandLineW(void);
WORD **CommandLineToArgvW(const WORD *, int *);
__attribute__((noreturn)) void ExitProcess(UINT);
void SysFreeString(BSTR);
HRESULT CoInitialize(void *);
HRESULT CLSIDFromString(const WORD *, GUID *);
HRESULT LoadRegTypeLib(const GUID *, WORD, WORD, UINT, ITypeLib **);
HRESULT LoadTypeLibEx(const WORD *, UINT, ITypeLib **);
int _fltused;

static void print(const char *format, ...) {
    char text[1100];
    DWORD wrote;
    __builtin_va_list args;
    __builtin_va_start(args, format);
    int n = wvsprintfA(text, format, args);
    __builtin_va_end(args);
    WriteFile(GetStdHandle((UINT)-11), text, (UINT)n, &wrote, NULL);
}
static WORD *lines[64], all[16384];
static int read_lines(const WORD *path) {
    static uint8_t bytes[16384];
    DWORD got = 0;
    int count = 0, inside = 0;
    void *file = CreateFileW(path, 0x80000000, 1, NULL, 3, 0, NULL);
    if (file == (void *)-1 || !ReadFile(file, bytes, sizeof bytes - 1, &got, NULL)) return 0;
    for (DWORD i = 0; i < got && count < 64; ++i) {
        all[i] = bytes[i] < 32 ? 0 : bytes[i];
        if (all[i] && !inside) lines[count++] = all + i;
        inside = all[i] != 0;
    }
    return count;
}
static WORD number(const WORD **p) {
    WORD v = 0;
    while (**p && (**p < '0' || **p > '9')) ++*p;
    while (**p >= '0' && **p <= '9') v = (WORD)(v * 10 + *(*p)++ - '0');
    return v;
}

static unsigned refused, unresolved;
static void check(HRESULT hr, const char *what, UINT type, UINT member) {
    if (SUCCEEDED(hr)) return;
    if (refused++ < 12) print("  %s type %u member %u: %08x\n", what, type, member, hr);
}
static void reference(ITypeInfo *info, HREFTYPE to, UINT type) {
    ITypeInfo *other = NULL;
    HRESULT hr = ITypeInfo_GetRefTypeInfo(info, to, &other);
    if (SUCCEEDED(hr)) ITypeInfo_Release(other);
    else if (unresolved++ < 6) print("  reference %08x of type %u: %08x\n", to, type, hr);
}
static void described(ITypeInfo *info, const TYPEDESC *d, UINT type) {
    while (d->vt == VT_PTR || d->vt == VT_SAFEARRAY) d = d->lptdesc;
    if (d->vt == VT_CARRAY) described(info, &d->lpadesc->tdescElem, type);
    if (d->vt == VT_USERDEFINED) reference(info, d->hreftype, type);
}
static void walk_type(ITypeInfo *info, UINT number, unsigned *functions, unsigned *variables) {
    TYPEATTR *a;
    HRESULT hr = ITypeInfo_GetTypeAttr(info, &a);
    check(hr, "attributes", number, 0);
    if (FAILED(hr)) return;
    if (a->typekind == TKIND_ALIAS) described(info, &a->tdescAlias, number);
    for (UINT n = 0; n < a->cImplTypes; ++n) {
        HREFTYPE to;
        hr = ITypeInfo_GetRefTypeOfImplType(info, n, &to);
        check(hr, "base", number, n);
        if (SUCCEEDED(hr)) reference(info, to, number);
    }
    for (UINT n = 0; n < a->cFuncs; ++n) {
        FUNCDESC *f;
        BSTR names[32], name = NULL, text = NULL;
        UINT count = 0;
        hr = ITypeInfo_GetFuncDesc(info, n, &f);
        check(hr, "function", number, n);
        if (FAILED(hr)) continue;
        ++*functions;
        for (int p = 0; p < f->cParams; ++p) described(info, &f->lprgelemdescParam[p].tdesc, number);
        described(info, &f->elemdescFunc.tdesc, number);
        check(ITypeInfo_GetNames(info, f->memid, names, 32, &count), "names", number, n);
        for (UINT k = 0; k < count; ++k) SysFreeString(names[k]);
        check(ITypeInfo_GetDocumentation(info, f->memid, &name, &text, NULL, NULL), "documentation", number, n);
        if (!name) check(E_FAIL, "no name", number, n);
        else {
            int id;
            check(ITypeInfo_GetIDsOfNames(info, &name, 1, &id), "identifier", number, n);
        }
        SysFreeString(name);
        SysFreeString(text);
        ITypeInfo_ReleaseFuncDesc(info, f);
    }
    for (UINT n = 0; n < a->cVars; ++n) {
        VARDESC *v;
        hr = ITypeInfo_GetVarDesc(info, n, &v);
        check(hr, "variable", number, n);
        if (FAILED(hr)) continue;
        ++*variables;
        described(info, &v->elemdescVar.tdesc, number);
        ITypeInfo_ReleaseVarDesc(info, v);
    }
    ITypeInfo_ReleaseTypeAttr(info, a);
}
void start(void) {
    int missing = 0, argc;
    WORD **argv = CommandLineToArgvW(GetCommandLineW(), &argc);
    CoInitialize(NULL);
    argc = argc > 1 ? read_lines(argv[1]) : 0;
    argv = lines;
    if (!argc) missing = 1;
    for (int i = 0; i < argc; ++i) {
        ITypeLib *lib = NULL;
        HRESULT hr;
        DWORD start = GetTickCount();
        if (argv[i][0] == '{') {
            GUID id;
            WORD text[39] = {0};
            for (int k = 0; k < 38 && argv[i][k]; ++k) text[k] = argv[i][k];
            const WORD *rest = argv[i] + 38;
            WORD major = number(&rest), minor = number(&rest);
            hr = CLSIDFromString(text, &id);
            if (SUCCEEDED(hr)) hr = LoadRegTypeLib(&id, major, minor, 0, &lib);
        } else hr = LoadTypeLibEx(argv[i], REGKIND_NONE, &lib);
        print("TL %S: %08x\n", argv[i], hr);
        if (FAILED(hr)) {
            ++missing;
            continue;
        }
        BSTR name = NULL;
        TLIBATTR *a;
        unsigned functions = 0, variables = 0;
        UINT count = ITypeLib_GetTypeInfoCount(lib);
        ITypeLib_GetDocumentation(lib, -1, &name, NULL, NULL, NULL);
        if (SUCCEEDED(ITypeLib_GetLibAttr(lib, &a))) {
            print("  %S %u.%u system %d\n", name, a->wMajorVerNum, a->wMinorVerNum, a->syskind);
            ITypeLib_ReleaseTLibAttr(lib, a);
        }
        SysFreeString(name);
        for (UINT n = 0; n < count; ++n) {
            ITypeInfo *info = NULL, *other = NULL;
            HREFTYPE to;
            hr = ITypeLib_GetTypeInfo(lib, n, &info);
            check(hr, "type", n, 0);
            if (FAILED(hr)) continue;
            walk_type(info, n, &functions, &variables);
            if (SUCCEEDED(ITypeInfo_GetRefTypeOfImplType(info, (UINT)-1, &to)) &&
                SUCCEEDED(ITypeInfo_GetRefTypeInfo(info, to, &other))) {
                walk_type(other, n, &functions, &variables);
                ITypeInfo_Release(other);
            }
            ITypeInfo_Release(info);
        }
        DWORD left = ITypeLib_Release(lib);
        print("  types %u functions %u variables %u refused %u unresolved %u left %u, %u ms\n", count, functions,
               variables, refused, unresolved, left, GetTickCount() - start);
    }
    print("TL end: missing %d refused %u unresolved %u\n", missing, refused, unresolved);
    ExitProcess(missing ? 2 : refused ? 1 : 0);
}
