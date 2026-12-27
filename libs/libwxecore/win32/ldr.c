// SPDX-License-Identifier: MIT
// The loader's services of ntdll. Programs that once ran on Windows 98 as well
// take a system with LdrUnloadDll for Windows NT, others need unicows.dll.
#ifdef _M_IX86
#include "runtime.h"
#define IMPORT
#else
#include <stdint.h>
#include <stddef.h>
typedef uint16_t u16;
typedef uint32_t u32;
#define WIN(name, bytes) __declspec(dllexport)
#define IMPORT __declspec(dllimport)
#endif
IMPORT uintptr_t __stdcall LoadLibraryW(const u16 *);
IMPORT uintptr_t __stdcall GetModuleHandleW(const u16 *);
IMPORT int __stdcall FreeLibrary(uintptr_t);
IMPORT void *__stdcall GetProcAddress(uintptr_t, const char *);
IMPORT u32 __stdcall GetLastError(void);

typedef struct { u16 bytes, room; u16 *text; } WideName;
typedef struct { u16 bytes, room; char *text; } ByteName;
enum {
    LDR_FAULT = 0xc0000005u,
    LDR_BAD_ARG = 0xc000000du,
    LDR_BAD_IMAGE = 0xc000007bu,
    LDR_NAME_TOO_LONG = 0xc0000106u,
    LDR_NO_DLL = 0xc0000135u,
    LDR_NO_ORDINAL = 0xc0000138u,
    LDR_NO_ENTRY = 0xc0000139u,
    LDR_START_FAILED = 0xc0000142u,
    PATH_UNITS = 1024,
    NAME_BYTES = 3072,
};

// Counted names need no zero at their end, the functions below want one.
static u32 path_of(const WideName *name, u16 out[PATH_UNITS]) {
    if (!name || !name->text) return LDR_BAD_ARG;
    const u32 units = name->bytes / 2;
    if (!units) return LDR_NO_DLL;
    if (units >= PATH_UNITS) return LDR_NAME_TOO_LONG;
    for (u32 i = 0; i < units; ++i) out[i] = name->text[i];
    out[units] = 0;
    return 0;
}
u32 WIN(LdrLoadDll, 16) LdrLoadDll(const u16 *search, const u32 *traits, const WideName *name, uintptr_t *module) {
    u16 path[PATH_UNITS];
    (void)search, (void)traits;
    if (!module) return LDR_FAULT;
    u32 status = path_of(name, path);
    if (status) return status;
    *module = LoadLibraryW(path);
    if (*module) return 0;
    switch (GetLastError()) {
    case 193: return LDR_BAD_IMAGE;     // ERROR_BAD_EXE_FORMAT
    case 1114: return LDR_START_FAILED; // ERROR_DLL_INIT_FAILED
    default: return LDR_NO_DLL;
    }
}
u32 WIN(LdrGetDllHandle, 16) LdrGetDllHandle(const u16 *search, const u32 *traits, const WideName *name, uintptr_t *module) {
    u16 path[PATH_UNITS];
    (void)search, (void)traits;
    if (!module) return LDR_FAULT;
    u32 status = path_of(name, path);
    if (status) return status;
    *module = GetModuleHandleW(path);
    return *module ? 0 : LDR_NO_DLL;
}
u32 WIN(LdrUnloadDll, 4) LdrUnloadDll(uintptr_t module) { return module && FreeLibrary(module) ? 0 : LDR_NO_DLL; }

u32 WIN(LdrGetProcedureAddress, 16) LdrGetProcedureAddress(uintptr_t module, const ByteName *name, u32 ordinal, void **out) {
    char text[NAME_BYTES];
    if (!out) return LDR_FAULT;
    const int named = name && name->text && name->bytes;
    if (named) {
        if (name->bytes >= NAME_BYTES) return LDR_NO_ENTRY;
        for (u32 i = 0; i < name->bytes; ++i) text[i] = name->text[i];
        text[name->bytes] = 0;
    } else if (!ordinal || ordinal > 65535) {
        return LDR_BAD_ARG;
    }
    *out = GetProcAddress(module, named ? text : (const char *)(uintptr_t)ordinal);
    return *out ? 0 : named ? LDR_NO_ENTRY : LDR_NO_ORDINAL;
}
