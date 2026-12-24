// SPDX-License-Identifier: MIT
// CM_Register_Notification: argument checks, registration and removal.
// With an argument it then waits 20 s for a USB device to come and go.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
#define API(type) __declspec(dllimport) type __stdcall
typedef struct { U size, flags, type, reserved; union { unsigned char guid[16]; uintptr_t handle; uint16_t device[200]; } u; } Filter;
typedef U (__stdcall *Notify)(void *, void *, U, const U *, U);
API(U) CM_Register_Notification(const Filter *, void *, Notify, void **);
API(U) CM_Unregister_Notification(void *);
API(void) Sleep(U);
API(void) ExitProcess(U);
API(const uint16_t *) GetCommandLineW(void);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static volatile U arrived, removed;
static void *volatile handle;
static U __stdcall notify(void *h, void *context, U action, const U *event, U size) {
    const uint16_t *link = (const uint16_t *)(event + 6);
    CHECK(h == handle && context == &arrived && event[0] == 0 && size > 24 && link[0] == '\\' && link[1] == '\\');
    if (action == 0) arrived++;
    if (action == 1) removed++;
    return 0;
}
void mainCRTStartup(void) {
    static const unsigned char usb[16] = {0x10, 0xbf, 0xdc, 0xa5, 0x30, 0x65, 0xd2, 0x11, 0x90, 0x1f, 0x00, 0xc0, 0x4f, 0xb9, 0x51, 0xed};
    static Filter f;
    void *h = &f;
    f.size = sizeof f;
    for (int i = 0; i < 16; ++i) f.u.guid[i] = usb[i];
    CHECK(CM_Register_Notification(0, 0, notify, &h) == 3 && !h);
    CHECK(CM_Register_Notification(&f, 0, 0, &h) == 3);
    f.size = 8;
    CHECK(CM_Register_Notification(&f, 0, notify, &h) == 0x1f);
    f.size = sizeof f;
    f.flags = 4;
    CHECK(CM_Register_Notification(&f, 0, notify, &h) == 4);
    f.flags = 0;
    CHECK(CM_Register_Notification(&f, (void *)&arrived, notify, (void **)&handle) == 0 && handle);
    int wait = 0;
    for (const uint16_t *p = GetCommandLineW(); *p; ++p) wait |= p[0] == '-' && p[1] == 'w';
    for (int i = 0; wait && i < 200 && !(arrived && removed); ++i) Sleep(100);
    CHECK(!wait || (arrived && removed));
    CHECK(CM_Unregister_Notification(handle) == 0 && CM_Unregister_Notification(0) != 0);
    f.flags = 1; // every interface class
    CHECK(CM_Register_Notification(&f, 0, notify, &h) == 0 && CM_Unregister_Notification(h) == 0);
    f.u.guid[0] = 1; // a class without events here
    f.flags = 0;
    CHECK(CM_Register_Notification(&f, 0, notify, &h) == 0 && h && CM_Unregister_Notification(h) == 0);
    ExitProcess(0);
}
