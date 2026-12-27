// SPDX-License-Identifier: MIT
// avrt.dll and avicap32.dll. The exit code is the first step that failed, 0 means all is well.
#include <stdint.h>
typedef uint32_t u32;
typedef uint16_t u16;
#define API __declspec(dllimport)
API void __stdcall ExitProcess(u32);
API u32 __stdcall GetLastError(void);
API uintptr_t __stdcall GetCurrentThread(void);
API int __stdcall GetThreadPriority(uintptr_t);
API uintptr_t __stdcall AvSetMmThreadCharacteristicsA(const char *, u32 *);
API uintptr_t __stdcall AvSetMmThreadCharacteristicsW(const u16 *, u32 *);
API int __stdcall AvSetMmThreadPriority(uintptr_t, int);
API int __stdcall AvRevertMmThreadCharacteristics(uintptr_t);
API uintptr_t __stdcall capCreateCaptureWindowA(const char *, u32, int, int, int, int, uintptr_t, int);
API int __stdcall capGetDriverDescriptionA(u32, char *, int, char *, int);

#define STEP(number, ok) do { if (!(ok)) ExitProcess(number); } while (0)
static int priority(void) { return GetThreadPriority(GetCurrentThread()); }

void __cdecl mainCRTStartup(void) {
    static const u16 pro[] = {'P', 'r', 'o', ' ', 'A', 'u', 'd', 'i', 'o', 0};
    u32 index = 0, unused = 0;
    const int before = priority();
    STEP(1, !AvSetMmThreadCharacteristicsA("No such task", &unused) && GetLastError() == 1550);
    uintptr_t task = AvSetMmThreadCharacteristicsW(pro, &index);
    STEP(2, task && index);
    STEP(3, priority() > before);
    STEP(4, !AvSetMmThreadCharacteristicsA("audio", &unused) && GetLastError() == 1552);
    STEP(5, AvSetMmThreadPriority(task, -1) && priority() == 0);
    STEP(6, !AvSetMmThreadPriority(task, 3) && GetLastError() == 87);
    STEP(7, AvSetMmThreadPriority(task, 2) && priority() > 0);
    STEP(8, AvRevertMmThreadCharacteristics(task) && priority() == before);
    STEP(9, !AvRevertMmThreadCharacteristics(task) && GetLastError() == 6);
    task = AvSetMmThreadCharacteristicsA("audio", &index);
    STEP(10, task && AvRevertMmThreadCharacteristics(task));
    char name[8] = "x", version[8] = "x";
    STEP(11, !capGetDriverDescriptionA(0, name, 8, version, 8) && !name[0] && !version[0]);
    STEP(12, !capCreateCaptureWindowA("camera", 0, 0, 0, 16, 16, 0, 0));
    ExitProcess(0);
}
