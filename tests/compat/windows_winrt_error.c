// SPDX-License-Identifier: MIT
// The errors that C++/WinRT code keeps beside its result, in both widths.
// Exit 0 or the number of the failed check.
#include <stdint.h>
#include <stddef.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport)
API void __stdcall ExitProcess(U);
API void __stdcall SysFreeString(W *);
API U __stdcall RoInitialize(U);
API U __stdcall WindowsCreateString(const W *, U, void **);
API U __stdcall WindowsDeleteString(void *);
API int __stdcall RoOriginateError(U, void *);
API int __stdcall RoOriginateErrorW(U, U, const W *);
API U __stdcall GetRestrictedErrorInfo(void **);
API U __stdcall RoRegisterActivationFactories(void **, void **, U, void **);
#define CHECK(code, what) do { if (!(what)) ExitProcess(code); } while (0)
typedef struct Info Info;
struct Info { struct {
    U (__stdcall *query)(Info *, const void *, void **), (__stdcall *add)(Info *), (__stdcall *release)(Info *);
    U (__stdcall *details)(Info *, W **, U *, W **, W **);
} *vt; };

static void expect(U first, U code, W letter) {
    W *description, *message, *sid;
    void *object;
    U kept = 0;
    CHECK(first, !GetRestrictedErrorInfo(&object) && object);
    Info *info = object;
    CHECK(first + 1, !info->vt->details(info, &description, &kept, &message, &sid) && kept == code);
    CHECK(first + 2, description && description[0] == letter && message && message[0] == letter && !sid);
    SysFreeString(description);
    SysFreeString(message);
    CHECK(first + 3, !info->vt->release(info) && GetRestrictedErrorInfo(&object) == 1 && !object);
}
void start(void) {
    void *text = 0, *cookie = &text;
    CHECK(1, !RoInitialize(1));
    CHECK(2, !RoOriginateErrorW(0, 4, L"test") && RoOriginateErrorW(0x80004005, 2, L"test"));
    expect(3, 0x80004005, 't');
    CHECK(10, !WindowsCreateString(L"other", 5, &text) && RoOriginateError(0x80070057, text));
    expect(11, 0x80070057, 'o');
    CHECK(20, RoRegisterActivationFactories(&text, &text, 1, &cookie) == 0x80040154 && !cookie);
    CHECK(21, !WindowsDeleteString(text));
    ExitProcess(0);
}
