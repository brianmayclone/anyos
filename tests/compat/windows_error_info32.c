// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct Face { void **vt; } Face;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API uintptr_t LoadLibraryA(const char *);
API void *GetProcAddress(uintptr_t, const char *);
API void SysFreeString(W *);
API U SysStringLen(const W *);
API U LoadRegTypeLib(const U *, W, W, U, Face **);
API U CreateErrorInfo(Face **);
API U SetErrorInfo(U, Face *);
API U GetErrorInfo(U, Face **);
typedef U (__stdcall *Query)(Face *, const U *, Face **);
typedef U (__stdcall *Drop)(Face *);
typedef U (__stdcall *Field)(Face *, void *);
typedef U (__stdcall *Context)(Face *, U);
#define CALL(f,n,type,...) ((type)(f)->vt[n])(f, __VA_ARGS__)
#define DROP(f) ((Drop)(f)->vt[2])(f)
void mainCRTStartup(void) {
    const U iid[] = {0x1cf2b120, 0x101b547d, 0x0008658e, 0x19d12b2b};
    const U writer[] = {0x22f03340, 0x101b547d, 0x0008658e, 0x19d12b2b};
    U guid[] = {1,2,3,4}, copy[4], context;
    Face *w, *r, *other;
    uintptr_t dll = LoadLibraryA("oleaut32.dll");
    if (!dll || GetProcAddress(dll, "CreateErrorInfo") != CreateErrorInfo ||
        GetProcAddress(dll, (const char *)202) != CreateErrorInfo) ExitProcess(1);
    if (GetProcAddress(dll, "LoadRegTypeLib") != LoadRegTypeLib ||
        GetProcAddress(dll, (const char *)162) != LoadRegTypeLib) ExitProcess(30);
    Face *lib = (Face *)1;
    if (LoadRegTypeLib(guid, 1, 0, 0, &lib) != 0x8002801du || lib) ExitProcess(31);
    if (LoadRegTypeLib(0, 1, 0, 0, &lib) != 0x80070057u || lib ||
        LoadRegTypeLib(guid, 1, 0, 0, 0) != 0x80070057u) ExitProcess(32);
    if (!CreateErrorInfo(0) || CreateErrorInfo(&w) || !w ||
        CALL(w,0,Query,iid,&r) || !r || CALL(r,0,Query,writer,&other) || other != w) ExitProcess(2);
    DROP(other);
    if (!CALL(w,0,Query,guid,&other) || other || CALL(w,3,Field,guid) ||
        CALL(w,7,Context,123) || CALL(r,7,Field,&context) || context != 123 ||
        CALL(r,3,Field,copy)) ExitProcess(3);
    for (U i = 0; i < 4; ++i) if (copy[i] != guid[i]) ExitProcess(4);
    for (U i = 4; i <= 6; ++i) {
        W text[] = {(W)i, 123, 0}, *out;
        if (CALL(w,i,Field,text)) ExitProcess(5);
        text[0] = 0;
        if (CALL(r,i,Field,&out) || !out || SysStringLen(out) != 2 || out[0] != i)
            ExitProcess(6);
        SysFreeString(out);
    }
    if (SetErrorInfo(0,r) || DROP(w) != 2 || DROP(r) != 1 ||
        GetErrorInfo(0,&other) || other != r) ExitProcess(7);
    W *desc;
    if (CALL(other,5,Field,&desc) || !desc || desc[0] != 5 || DROP(other)) ExitProcess(8);
    SysFreeString(desc);
    if (GetErrorInfo(0,&other) != 1 || other) ExitProcess(9);
    ExitProcess(0);
}
