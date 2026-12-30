// SPDX-License-Identifier: MIT
// The narrow form of CreateActCtx, as Windows Forms calls it.
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
typedef struct {
    uint32_t size, flags;
    const char *source;
    uint16_t arch, lang;
    const char *dir, *resource, *app;
    uintptr_t module;
} Activation;
API uintptr_t CreateActCtxA(const Activation *);
API void ReleaseActCtx(uintptr_t);
API int ActivateActCtx(uintptr_t, uintptr_t *);
API int DeactivateActCtx(uint32_t, uintptr_t);
API uintptr_t GetModuleHandleW(const uint16_t *);
API uint32_t GetLastError(void);
API void SetLastError(uint32_t);
API void ExitProcess(uint32_t);

static int refused(const Activation *a, uint32_t error) {
    SetLastError(0);
    return CreateActCtxA(a) == UINTPTR_MAX && GetLastError() == error;
}
static int made(const Activation *a) {
    uintptr_t cookie, id = CreateActCtxA(a);
    if (!id || id == UINTPTR_MAX || !ActivateActCtx(id, &cookie) || !DeactivateActCtx(0, cookie)) return 0;
    ReleaseActCtx(id);
    return 1;
}
void mainCRTStartup(void) {
    Activation a = {0};
    a.size = sizeof a, a.flags = 0x88, a.module = GetModuleHandleW(0);
    a.resource = "Narrow";
    if (!made(&a)) ExitProcess(1);
    a.resource = (const char *)7;
    if (!made(&a)) ExitProcess(2);
    a.resource = "Absent";
    if (!refused(&a, 1814)) ExitProcess(3);
    a.resource = 0;
    if (!refused(&a, 87) || !refused(0, 87)) ExitProcess(4);
    a.resource = "Narrow", a.size--;
    if (!refused(&a, 87)) ExitProcess(5);
    // Flags and module are checked before the name is converted.
    static char name[257];
    for (int i = 0; i < 256; ++i) name[i] = 'n';
    a.size++, a.resource = name;
    if (!refused(&a, 122)) ExitProcess(6);
    a.flags = 0x08;
    if (!refused(&a, 50)) ExitProcess(7);
    a.flags = 0x188;
    if (!refused(&a, 87)) ExitProcess(8);
    a.flags = 0x88, a.module = 0;
    if (!refused(&a, 87)) ExitProcess(9);
    ExitProcess(0);
}
