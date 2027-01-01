// SPDX-License-Identifier: MIT
// sfc.dll for both widths. anyOS keeps its system files where Windows programs
// cannot write, so there is no list of protected files or keys to ask.
#ifdef _M_IX86
#include "runtime.h"
typedef u32 Handle;
#else
#include "calls64.h"
typedef uintptr_t Handle;
#define WIN(name, bytes) EXPORT
#endif

enum { NONE = 2, PARAMETER = 87 };
int WIN(SfcIsFileProtected, 8) SfcIsFileProtected(Handle rpc, const u16 *path) {
    SetLastError(rpc || !path || !*path ? PARAMETER : NONE);
    return 0;
}
int WIN(SfcIsKeyProtected, 12) SfcIsKeyProtected(Handle root, const u16 *key, u32 view) {
    (void)view;
    SetLastError(root && key ? NONE : PARAMETER);
    return 0;
}
