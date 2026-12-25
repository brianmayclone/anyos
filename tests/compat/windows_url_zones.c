// SPDX-License-Identifier: MIT
// The class InternetSecurityManager tells the zone of files and addresses.
// Exit 0, or the failing line.
#include <stdint.h>
#define API __declspec(dllimport)
#define CALL __stdcall
typedef unsigned U;
typedef uint16_t W;
typedef struct Object { void *const *v; } Object;
API __declspec(noreturn) void CALL ExitProcess(U);
API U CALL CoInitializeEx(void *, U);
API void CALL CoUninitialize(void);
API U CALL CoCreateInstance(const void *, void *, U, const void *, Object **);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
typedef U(CALL *Map)(Object *, const W *, U *, U);
typedef U(CALL *Release)(Object *);

void CALL start(void) {
    static const U class_id[] = {0x7b8a2d94, 0x11d10ac9, 0xc0006c89, 0xc4bfb64f};
    static const U manager_id[] = {0x79eac9ee, 0x11cebaf9, 0xaa00828c, 0x0ba94b00};
    static const U unknown[] = {0, 0, 0xc0, 0x46000000}, other[] = {1, 2, 3, 4};
    CHECK(!CoInitializeEx(0, 2));
    Object *manager = 0;
    U zone = 9;
    CHECK(CoCreateInstance(class_id, 0, 1, other, &manager) == 0x80004002 && !manager);
    CHECK(CoCreateInstance(class_id, &zone, 1, unknown, &manager) == 0x80040110 && !manager);
    CHECK(!CoCreateInstance(class_id, 0, 1, manager_id, &manager) && manager);
    Map map = (Map)manager->v[5];
    CHECK(!map(manager, L"C:\\Windows\\win.ini", &zone, 0) && zone == 0);
    CHECK(!map(manager, L"C:\\Windows\\win.ini", &zone, 0x400) && zone == 0); // only a saved mark
    CHECK(!map(manager, L"C:\\Windows\\win.ini", &zone, 3) && zone == 0); // a file, without its mark
    CHECK(!map(manager, L"https://example.org/a", &zone, 0) && zone == 3);
    CHECK(((Release)manager->v[2])(manager) == 0);
    CoUninitialize();
    ExitProcess(0);
}
