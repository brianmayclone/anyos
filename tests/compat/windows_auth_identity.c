// SPDX-License-Identifier: MIT
// Name, domain and password in one block, and the device list of a computer
// that names no devices. Exit code 0, or the number of the failed check.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef struct { W *user; U user_units; W *domain; U domain_units; W *password; U password_units, flags; } Identity;
#define API __declspec(dllimport)
API void ExitProcess(U);
API U GetLastError(void);
API U SspiEncodeStringsAsAuthIdentity(const W *, const W *, const W *, Identity **);
API U SspiEncodeAuthIdentityAsStrings(const Identity *, W **, W **, W **);
API U SspiCopyAuthIdentity(const Identity *, Identity **);
API U SspiPrepareForCredWrite(const Identity *, const W *, U *, W **, W **, void **, U *);
API void SspiZeroAuthIdentity(Identity *);
API void SspiFreeAuthIdentity(void *);
API void SspiLocalFree(void *);
API uint8_t GetUserNameExA(int, char *, U *);
API uintptr_t SetupDiGetClassDevsW(const void *, const W *, uintptr_t, U);
API int SetupDiGetDeviceRegistryPropertyW(uintptr_t, void *, U, U *, void *, U, U *);
API int SetupDiDestroyDeviceInfoList(uintptr_t);
#define CHECK(code, what) do { if (!(what)) ExitProcess(code); } while (0)
static int equal(const W *a, const W *b) {
    while (a && *a && *a == *b) ++a, ++b;
    return a && *a == *b;
}
void mainCRTStartup(void) {
    Identity *id, *twin;
    W *user, *domain, *password, *name;
    void *blob;
    U kind, bytes, size = 2;
    CHECK(1, !SspiEncodeStringsAsAuthIdentity(L"anna", L"HOME", L"secret", &id) && id->user_units == 4 && id->flags == 2);
    CHECK(2, equal(id->user, L"anna") && equal(id->domain, L"HOME") && equal(id->password, L"secret") && id->password_units == 6);
    CHECK(3, !SspiEncodeAuthIdentityAsStrings(id, &user, &domain, &password) && equal(user, L"anna") && equal(password, L"secret"));
    SspiLocalFree(user), SspiLocalFree(domain), SspiLocalFree(password);
    CHECK(4, !SspiCopyAuthIdentity(id, &twin) && twin != id && equal(twin->domain, L"HOME"));
    CHECK(5, !SspiPrepareForCredWrite(id, L"server", &kind, &name, &user, &blob, &bytes) && kind == 2 && bytes == 12);
    CHECK(6, equal(name, L"server") && equal(user, L"HOME\\anna") && ((W *)blob)[5] == 't');
    SspiLocalFree(name), SspiLocalFree(user), SspiLocalFree(blob);
    SspiZeroAuthIdentity(id);
    CHECK(7, !id->password[0] && !id->password[5] && equal(twin->password, L"secret"));
    SspiFreeAuthIdentity(id), SspiFreeAuthIdentity(twin), SspiFreeAuthIdentity(0);
    CHECK(8, SspiEncodeStringsAsAuthIdentity(0, 0, 0, &id) == 0x80070057 && !id && SspiCopyAuthIdentity(0, &id) == 0x80070057);
    CHECK(9, !SspiEncodeStringsAsAuthIdentity(L"anna", 0, 0, &id) && !id->domain && !id->password);
    SspiFreeAuthIdentity(id);

    char text[300];
    CHECK(20, !GetUserNameExA(2, text, &size) && GetLastError() == 234 && size > 2);
    size = sizeof text;
    CHECK(21, GetUserNameExA(2, text, &size) && size && !text[size]);

#ifdef _WIN64 // 32-bit programs get no list of devices yet
    uintptr_t set = SetupDiGetClassDevsW(0, 0, 0, 4); // all classes
    bytes = 9;
    CHECK(30, set != UINTPTR_MAX && !SetupDiGetDeviceRegistryPropertyW(set, text, 0, 0, 0, 0, &bytes) && GetLastError() && !bytes);
    CHECK(31, SetupDiDestroyDeviceInfoList(set));
#endif
    ExitProcess(0);
}
