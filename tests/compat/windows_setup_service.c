// SPDX-License-Identifier: MIT
// A service of the machine runs as the account of approved installations. It
// can install programs, but it does not reach the rest of anyOS. Start the
// program as root in a clean test guest. Exit code 0 is success, 1 to 6 is a
// failure of this program, 100 and more name the step of the service.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
H API OpenSCManagerW(const W *, const W *, U);
H API CreateServiceW(H, const W *, const W *, U, U, U, U, const W *, const W *, U *, const W *, const W *, const W *);
H API OpenServiceW(H, const W *, U);
int API QueryServiceStatus(H, U *);
int API StartServiceW(H, U, const W **);
int API DeleteService(H);
int API StartServiceCtrlDispatcherW(const void *);
H API RegisterServiceCtrlHandlerExW(const W *, U(__stdcall *)(U, U, void *, void *), void *);
int API SetServiceStatus(H, const U *);
long API RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
long API RegSetValueExW(H, const W *, U, U, const void *, U);
long API RegCloseKey(H);
int API AllocateAndInitializeSid(const void *, uint8_t, U, U, U, U, U, U, U, U, void **);
int API CheckTokenMembership(H, void *, int *);
long API RegDeleteKeyW(H, const W *);
H API CreateFileW(const W *, U, U, void *, U, U, H);
int API WriteFile(H, const void *, U, U *, void *);
int API CloseHandle(H);
int API CopyFileW(const W *, const W *, int);
int API DeleteFileW(const W *);
int API CreateDirectoryW(const W *, void *);
int API RemoveDirectoryW(const W *);
U API GetModuleFileNameW(H, W *, U);
U API GetLastError(void);
void API Sleep(U);
__declspec(noreturn) void API ExitProcess(U);

static const W name[] = L"WXE.Setup.Account";
static const W folder[] = L"C:\\Program Files\\WXE Setup Test";
static const W image[] = L"C:\\Program Files\\WXE Setup Test\\service.exe";
static const W file[] = L"C:\\Program Files\\WXE Setup Test\\data.txt";
static const W library[] = L"C:\\Windows\\System32\\wxe-setup-test.dll";
enum { MACHINE = 0x80000002u, WRITES = 0x40000000, READS = 0x80000000u, NONE = -1, DONE = 200 };

static int opens(const W *path, U access, U how) {
    H f = CreateFileW(path, access, 7, 0, how, 0, 0);
    if (f == (H)NONE) return 0;
    U done, ok = access != WRITES || WriteFile(f, "x", 1, &done, 0);
    CloseHandle(f);
    return ok;
}
static int refused(const W *path, U access, U how) {
    return !opens(path, access, how) && GetLastError() == 5;
}
// The error of the first call that fails, with 1, 2 or 3 thousands for creating, writing and deleting
static U stores(U options) {
    H key, machine = (H)(intptr_t)(int)MACHINE;
    static const W path[] = L"SOFTWARE\\WXE Setup Test";
    U one = 1, error = (U)RegCreateKeyExW(machine, path, 0, 0, options, 0xf003f, 0, &key, 0);
    if (error) return 1000 + error;
    error = (U)RegSetValueExW(key, L"One", 0, 4, &one, 4);
    RegCloseKey(key);
    if (error) return 2000 + error;
    error = (U)RegDeleteKeyW(machine, path);
    return error ? 3000 + error : 0;
}
static U ends(H service) {
    U status[7], result = 0;
    for (U i = 0; i < 1200; ++i) {
        if (!QueryServiceStatus(service, status)) return 90;
        // A stopped service can be gone before its last status was read.
        if (status[3]) result = status[3];
        if (status[1] == 1) return result;
        Sleep(10);
    }
    return 91;
}
static int is_administrator(void) {
    static const uint8_t nt[6] = {0, 0, 0, 0, 0, 5};
    void *group;
    int member = 0;
    return AllocateAndInitializeSid(nt, 2, 32, 544, 0, 0, 0, 0, 0, 0, &group) && CheckTokenMembership(0, group, &member) && member;
}
static int starts_another(void) {
    H manager = OpenSCManagerW(0, 0, 1), service = OpenServiceW(manager, L"MSIServer", 0x14);
    return service && StartServiceW(service, 0, 0) && !ends(service);
}

// The first step that goes wrong, DONE if there is none.
static U work(void) {
    U step = 100;
#define CHECK(x) do { ++step; if (!(x)) return step; } while (0)
    CHECK(opens(file, WRITES, 2));                                   // 101 a program
    CHECK(DeleteFileW(file));
    CHECK(opens(library, WRITES, 2));                                // 103 a shared library
    CHECK(DeleteFileW(library));
    U error = stores(0);                                             // settings of the machine
    if (error) return error;
    if ((error = stores(1))) return 10000 + error;                   // those until the next start
    step = 106;
    CHECK(refused(L"/System/etc/wxe-setup-test", WRITES, 2));        // 107 system settings
    CHECK(refused(L"/System/bin/wxe", WRITES, 3));                   // 108 a program of anyOS
    CHECK(refused(L"/System/users/passwd", WRITES, 3));              // 109 the accounts
    CHECK(refused(L"/System/users/directory/wxe.secret", READS, 3));      // 110
    CHECK(refused(L"/System/var/wxe/db/wxe-setup-test", WRITES, 2)); // 111 settings of WXE
    CHECK(starts_another());                                         // 112
    CHECK(is_administrator());                                       // 113
    return DONE;
}

static U __stdcall control(U code, U event, void *data, void *context) {
    (void)event, (void)data, (void)context;
    return code == 4 ? 0 : 1052;
}
static void __stdcall service_main(U count, W **args) {
    (void)count;
    H self = RegisterServiceCtrlHandlerExW(args[0], control, 0);
    U status[7] = {16, 4};
    SetServiceStatus(self, status);
    status[3] = work();
    SetServiceStatus(self, status);
    Sleep(1000);
    status[1] = 1;
    SetServiceStatus(self, status);
}

void mainCRTStartup(void) {
    const struct { const W *name; void(__stdcall *run)(U, W **); } table[] = {{name, service_main}, {0, 0}};
    if (StartServiceCtrlDispatcherW(table)) ExitProcess(0);
    // Root can do what the service must not, so a refusal there means something. The file stays.
    if (!opens(L"/System/etc/wxe-setup-root", WRITES, 2) ||
        !opens(L"/System/users/directory/wxe.secret", READS, 3) || !opens(L"/System/bin/wxe", READS, 3)) ExitProcess(6);
    W self[260];
    GetModuleFileNameW(0, self, 260);
    CreateDirectoryW(folder, 0);
    if (!CopyFileW(self, image, 0)) ExitProcess(1);
    H manager = OpenSCManagerW(0, 0, 3);
    if (!manager) ExitProcess(2);
    H service = OpenServiceW(manager, name, 0xf01ff);
    if (!service)
        service = CreateServiceW(manager, name, name, 0xf01ff, 16, 3, 1, L"\"C:\\Program Files\\WXE Setup Test\\service.exe\"",
                                 0, 0, 0, 0, 0);
    if (!service) ExitProcess(3);
    U result = StartServiceW(service, 0, 0) ? ends(service) : 4;
    DeleteService(service);
    DeleteFileW(image);
    RemoveDirectoryW(folder);
    ExitProcess(result == DONE ? 0 : result ? result : 5); // 5: no result arrived
}
