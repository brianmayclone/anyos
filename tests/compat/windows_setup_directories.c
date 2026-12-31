// SPDX-License-Identifier: MIT
// Run as root in a fresh WXE guest. Only the machine service touches the
// test directory at the root of C. Its parent installs it in Common Files.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
H API OpenSCManagerW(const W *, const W *, U);
H API CreateServiceW(H, const W *, const W *, U, U, U, U, const W *, const W *, U *, const W *, const W *, const W *);
int API QueryServiceStatus(H, U *);
int API StartServiceW(H, U, const W **);
int API DeleteService(H);
int API StartServiceCtrlDispatcherW(const void *);
H API RegisterServiceCtrlHandlerExW(const W *, U(__stdcall *)(U, U, void *, void *), void *);
int API SetServiceStatus(H, const U *);
H API CreateFileW(const W *, U, U, void *, U, U, H);
int API WriteFile(H, const void *, U, U *, void *);
int API CloseHandle(H);
int API CopyFileW(const W *, const W *, int);
int API DeleteFileW(const W *);
int API CreateDirectoryW(const W *, void *);
int API RemoveDirectoryW(const W *);
int API ConvertStringSecurityDescriptorToSecurityDescriptorW(const W *, U, void **, U *);
U API GetNamedSecurityInfoW(const W *, U, U, void **, void **, void **, void **, void **);
H API LocalFree(void *);
U API GetModuleFileNameW(H, W *, U);
U API GetLastError(void);
void API Sleep(U);
__declspec(noreturn) void API ExitProcess(U);

#ifdef _WIN64
#define NAME L"WXEDirs64"
#else
#define NAME L"WXEDirs32"
#endif
#define IMAGE L"C:\\Program Files\\Common Files\\" NAME L".exe"
#define FOLDER L"C:\\" NAME
#define FILE_PATH FOLDER L"\\sample.txt"
enum { STOPPED = 1, RUNNING = 4, DONE = 200 };

// WXE maps f00 to two full grants (setup and root). f11 adds read
// grants for the setup group and Everyone. A full public grant must
// never reach the root of C: through the setup exception.
typedef struct { U length; void *descriptor; int inherit; } Attributes;

static U mode(const W *sddl, U grants) {
    Attributes attrs = {sizeof attrs, 0, 0};
    if (sddl && !ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl, 1, &attrs.descriptor, 0))
        return 21;
    int created = CreateDirectoryW(FOLDER, sddl ? &attrs : 0);
    if (attrs.descriptor) LocalFree(attrs.descriptor);
    if (!created) return 22;
    void *descriptor = 0, *list = 0;
    U status = GetNamedSecurityInfoW(FOLDER, 1, 4, 0, 0, &list, 0, &descriptor);
    U *acl = list;
    U result = 0;
    if (status || !acl) result = 23;
    else if ((acl[1] & 0xffff) != grants) result = 24;
    else if ((acl[0] >> 16) != (grants == 2 ? 56u : 100u)) result = 27;
    else {
        U *ace = acl + 2;
        for (U i = 0; i < grants; ++i) {
            U bytes = ace[0] >> 16;
            if ((ace[0] & 255) || bytes != (i == 3 ? 20u : 24u) ||
                ace[1] != (i < 2 ? 0x1f01ffu : 0x1200a9u)) {
                result = 25;
                break;
            }
            // S-1-22-1-900, S-1-22-1-0, S-1-22-2-900, S-1-1-0.
            if (i == 3 ? (ace[2] != 0x101 || ace[3] != (1u << 24) || ace[4]) :
                (ace[2] != 0x201 || ace[3] != (22u << 24) || ace[4] != (i == 2 ? 2u : 1u) ||
                 ace[5] != (i == 1 ? 0u : 900u))) {
                result = 28;
                break;
            }
            ace += bytes / 4;
        }
    }
    if (descriptor) LocalFree(descriptor);
    if (!RemoveDirectoryW(FOLDER)) return 26;
    return result;
}

#ifdef LEAVE_SAMPLES
// On a disposable image only. Keep the samples for a separate account.
static U sample(const W *path, const W *file, int private) {
    Attributes attrs = {sizeof attrs, 0, 0};
    if (private && !ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)", 1, &attrs.descriptor, 0)) return 501;
    int created = CreateDirectoryW(path, &attrs);
    if (attrs.descriptor) LocalFree(attrs.descriptor);
    if (!created) return 502;
    H h = CreateFileW(file, 0x40000000, 0, 0, 1, 0, 0);
    if (h == (H)-1) return 503;
    U written = 0;
    int ok = WriteFile(h, private ? "P" : "R", 1, &written, 0);
    if (!CloseHandle(h) || !ok || written != 1) return 504;
    return 0;
}
#endif

static U directories(void) {
    if (!CreateDirectoryW(FOLDER, 0)) return 1000 + GetLastError();
    if (CreateDirectoryW(FOLDER, 0) || GetLastError() != 183) return 11;
    H file = CreateFileW(FILE_PATH, 0x40000000, 0, 0, 1, 0, 0);
    if (file == (H)-1) return 2000 + GetLastError();
    U written = 0;
    int ok = WriteFile(file, "x", 1, &written, 0);
    if (!CloseHandle(file) || !ok || written != 1) return 13;
    if (RemoveDirectoryW(FOLDER) || GetLastError() != 145) return 14;
    if (!DeleteFileW(FILE_PATH)) return 3000 + GetLastError();
    if (!RemoveDirectoryW(FOLDER)) return 4000 + GetLastError();
    U result = mode(0, 4);
    if (result) return 100 + result;
    result = mode(L"D:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;FA;;;WD)", 4);
    if (result) return 200 + result;
    result = mode(L"D:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)", 2);
    if (result) return 300 + result;
    // The folder for plug-ins of NSIS. A list with one other right is no mode.
    result = mode(L"O:BAG:BAD:(A;OICI;GA;;;BA)(A;OICI;0x1200c1;;;WD)", 4);
    if (result) return 500 + result;
    result = mode(L"O:BAG:BAD:(A;OICI;GA;;;BA)(A;OICI;0x130041;;;WD)", 4); // Up to NSIS 3.08
    if (result) return 600 + result;
    if (mode(L"D:(A;OICI;GA;;;BA)(A;OICI;0x1200c3;;;WD)", 4) != 22) return 599;
    if (mode(L"D:(A;OICI;GA;;;BA)(A;OICI;0x130043;;;WD)", 4) != 22) return 597;
    if (mode(L"O:BAG:BUD:(A;OICI;GA;;;BA)(A;OICI;0x1200c1;;;WD)", 4) != 22) return 598;

    // Windows does not look at the length.
    Attributes attrs = {sizeof attrs - 1, 0, 0};
    if (!CreateDirectoryW(FOLDER, &attrs) || !RemoveDirectoryW(FOLDER)) return 401;
    attrs.length = sizeof attrs;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:P(A;;FA;;;BA)(A;;FA;;;SY)(A;;0x1200a9;;;WD)", 1, &attrs.descriptor, 0)) return 402;
    // Others may read the folder but nothing in it. No directory mode says that.
    int created = CreateDirectoryW(FOLDER, &attrs);
    U code = GetLastError();
    LocalFree(attrs.descriptor);
    if (created || code != 50) return 403;
    attrs.descriptor = 0;
    if (!CreateDirectoryW(FOLDER, &attrs) || !RemoveDirectoryW(FOLDER)) return 404;
#ifdef LEAVE_SAMPLES
    result = sample(FOLDER L"Read", FOLDER L"Read\\sample.txt", 0);
    if (result) return result;
    result = sample(FOLDER L"Private", FOLDER L"Private\\sample.txt", 1);
    if (result) return 100 + result;
#endif
    return DONE;
}

static U __stdcall control(U code, U event, void *data, void *context) {
    (void)event; (void)data; (void)context;
    return code == 4 ? 0 : 1052;
}

static void __stdcall service_main(U count, W **args) {
    if (!count) return;
    H self = RegisterServiceCtrlHandlerExW(args[0], control, 0);
    U status[7] = {16, RUNNING};
    if (!self || !SetServiceStatus(self, status)) return;
    status[3] = directories();
    if (!SetServiceStatus(self, status)) return;
    Sleep(1000); // Keep the result visible until the installer has read it.
    status[1] = STOPPED;
    SetServiceStatus(self, status);
}

static U run(H service) {
    if (!StartServiceW(service, 0, 0)) return 4;
    U status[7], result = 0;
    for (U i = 0; i < 1200; ++i) {
        if (!QueryServiceStatus(service, status)) return 5;
        if (status[3]) result = status[3];
        if (status[1] == STOPPED) return result == DONE ? 0 : result ? result : 6;
        Sleep(10);
    }
    return 7;
}

void mainCRTStartup(void) {
    const struct { const W *name; void(__stdcall *run)(U, W **); } table[] = {{NAME, service_main}, {0, 0}};
    if (StartServiceCtrlDispatcherW(table)) ExitProcess(0);
    W self[260];
    U n = GetModuleFileNameW(0, self, 260);
    if (!n || n >= 260 || !CopyFileW(self, IMAGE, 1)) ExitProcess(1);
    H manager = OpenSCManagerW(0, 0, 3);
    H service = manager ? CreateServiceW(manager, NAME, NAME, 0xf01ff, 16, 3, 1,
                                         L"\"" IMAGE L"\"", 0, 0, 0, 0, 0) : 0;
    U result = service ? run(service) : manager ? 3 : 2;
    if (service && !DeleteService(service) && !result) result = 8;
    if (!DeleteFileW(IMAGE) && !result) result = 9;
    ExitProcess(result);
}
