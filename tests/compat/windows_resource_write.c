// SPDX-License-Identifier: MIT
// A program may write into its own resources, but not into other constants.
// Exits with 0.
#include <stdint.h>
typedef uintptr_t H;
typedef struct { uint32_t code, flags; void *nested, *address; uint32_t count; uintptr_t args[15]; } Record;
#ifdef _WIN64
#define CALL
#else
#define CALL __stdcall
#endif
#define API __declspec(dllimport)
API __declspec(noreturn) void CALL ExitProcess(unsigned);
API H CALL FindResourceA(H, const char *, const char *);
API H CALL LoadResource(H, H);
API void *CALL LockResource(H);
API void *CALL SetUnhandledExceptionFilter(int(CALL *)(void **));
API int CALL VirtualProtect(void *, H, uint32_t, uint32_t *);

static const char constant[] = "constant";
static int seen;
static int CALL filter(void **info) {
    const Record *r = info[0];
    uint32_t old;
    // Only the write to the constant may arrive here.
    if (r->code != 0xc0000005 || r->count != 2 || r->args[0] != 1 || r->args[1] != (H)constant || ++seen != 1) ExitProcess(3);
    return VirtualProtect((void *)constant, 1, 4, &old) ? -1 : 1;
}
void mainCRTStartup(void) {
    SetUnhandledExceptionFilter(filter);
    volatile char *text = LockResource(LoadResource(0, FindResourceA(0, (const char *)5, (const char *)10)));
    if (!text || text[0] != 'a' || text[4999] != 'z') ExitProcess(1);
    text[0] = 'B';
    text[4999] = 'Y'; // on another page
    if (text[0] != 'B' || text[4999] != 'Y' || seen) ExitProcess(2);
    *(volatile char *)constant = 'C';
    ExitProcess(seen == 1 && *(volatile const char *)constant == 'C' ? 0 : 4);
}
