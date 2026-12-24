// SPDX-License-Identifier: MIT
// Program actions of the installation script and services of a product that
// is being removed. Both run with the identity of the installing program.
#ifndef _M_IX86
#define MSI_CALL
#else
#define MSI_CALL __stdcall
#endif

// The program could not be started, a failure like any other exit code.
enum { ACTION_LAUNCH = 1603 };

struct StartupInfo {
    unsigned size;
    void *text[3];
    unsigned numbers[8];
    uint16_t show, extra;
    void *more;
    uintptr_t handles[3];
};
struct ProcessInfo {
    uintptr_t process, thread;
    unsigned pid, tid;
};

// "directory|command line". The installer waits and takes the exit code.
static unsigned run_program(Unit *data) {
    unsigned at = 0;
    while (data[at] && data[at] != '|')
        ++at;
    if (!at || !data[at])
        return 1620;
    data[at] = 0;
    uintptr_t library = LoadLibraryW(L"kernel32.dll");
    if (!library)
        return ACTION_LAUNCH;
    int(MSI_CALL *create)(const Unit *, Unit *, void *, void *, int, unsigned, void *, const Unit *,
                          struct StartupInfo *, struct ProcessInfo *) =
        (void *)GetProcAddress(library, "CreateProcessW");
    unsigned(MSI_CALL *wait)(uintptr_t, unsigned) = (void *)GetProcAddress(library, "WaitForSingleObject");
    int(MSI_CALL *code)(uintptr_t, unsigned *) = (void *)GetProcAddress(library, "GetExitCodeProcess");
    unsigned status = ACTION_LAUNCH;
    struct StartupInfo start = {0};
    struct ProcessInfo info = {0};
    start.size = sizeof start;
    if (create && wait && code && create(NULL, data + at + 1, NULL, NULL, 0, 0, NULL, data, &start, &info)) {
        CloseHandle(info.thread);
        if (wait(info.process, UINT32_MAX) || !code(info.process, &status))
            status = ACTION_LAUNCH;
        CloseHandle(info.process);
    }
    FreeLibrary(library);
    return status;
}

// Returns once the service has ended. One that is gone or does not run needs
// nothing. Windows waits for about as long before it asks the user.
static unsigned stop_service(const Unit *name) {
    uintptr_t library = LoadLibraryW(L"advapi32.dll"), base = LoadLibraryW(L"kernel32.dll");
    unsigned result = 1603;
    uintptr_t(MSI_CALL *manager)(const Unit *, const Unit *, unsigned) =
        library ? (void *)GetProcAddress(library, "OpenSCManagerW") : NULL;
    uintptr_t(MSI_CALL *open)(uintptr_t, const Unit *, unsigned) =
        library ? (void *)GetProcAddress(library, "OpenServiceW") : NULL;
    int(MSI_CALL *control)(uintptr_t, unsigned, unsigned *) =
        library ? (void *)GetProcAddress(library, "ControlService") : NULL;
    int(MSI_CALL *query)(uintptr_t, unsigned *) =
        library ? (void *)GetProcAddress(library, "QueryServiceStatus") : NULL;
    int(MSI_CALL *close)(uintptr_t) = library ? (void *)GetProcAddress(library, "CloseServiceHandle") : NULL;
    void(MSI_CALL *pause)(unsigned) = base ? (void *)GetProcAddress(base, "Sleep") : NULL;
    unsigned(MSI_CALL *last)(void) = base ? (void *)GetProcAddress(base, "GetLastError") : NULL;
    if (manager && open && control && query && close && pause && last) {
        uintptr_t scm = manager(NULL, NULL, 1);
        uintptr_t service = scm ? open(scm, name, 0x20 | 4) : 0; // stop, query status
        if (scm && !service && last() == 1060)
            result = 0;
        unsigned state[7] = {0};
        for (unsigned i = 0; service && i < 300; ++i) {
            if (!query(service, state))
                break;
            if (state[1] == 1) { // SERVICE_STOPPED
                result = 0;
                break;
            }
            // Accepted controls are empty while the service still starts.
            if (state[1] != 3 && (state[2] & 1))
                control(service, 1, state);
            pause(100);
        }
        if (service)
            close(service);
        if (scm)
            close(scm);
    }
    if (library)
        FreeLibrary(library);
    if (base)
        FreeLibrary(base);
    return result;
}

static int stop_request(unsigned input, unsigned output) {
    unsigned length;
    Unit name[257];
    if (!read_bytes(input, &length, sizeof length) || !length || length > 256 ||
        !read_bytes(input, name, length * 2))
        return 0;
    name[length] = 0;
    unsigned status = stop_service(name);
    return send_bytes(output, (const Byte *)&status, sizeof status);
}
