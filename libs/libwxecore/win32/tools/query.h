// SPDX-License-Identifier: MIT
// Local WXE command queries. Only taskkill can modify state.
API H CALL CreateToolhelp32Snapshot(U, U) NAME(CreateToolhelp32Snapshot);
API int CALL Process32FirstW(H, void *) NAME(Process32FirstW);
API int CALL Process32NextW(H, void *) NAME(Process32NextW);
API U CALL GetCurrentProcessId(void) NAME(GetCurrentProcessId);
API H CALL OpenProcess(U, int, U) NAME(OpenProcess);
API int CALL TerminateProcess(H, U) NAME(TerminateProcess);
API int CALL OpenProcessToken(H, U, H *) NAME(OpenProcessToken);
API int CALL GetTokenInformation(H, U, void *, U, U *) NAME(GetTokenInformation);
API int CALL EqualSid(const void *, const void *) NAME(EqualSid);
API H CALL LocalFree(H) NAME(LocalFree);
API int CALL GetFileSecurityW(const W *, U, void *, U, U *) NAME(GetFileSecurityW);
API int CALL ConvertSecurityDescriptorToStringSecurityDescriptorW(const void *, U, U, W **, U *)
    NAME(ConvertSecurityDescriptorToStringSecurityDescriptorW);
API H CALL OpenSCManagerW(const W *, const W *, U) NAME(OpenSCManagerW);
API H CALL OpenServiceW(H, const W *, U) NAME(OpenServiceW);
API int CALL QueryServiceStatus(H, U *) NAME(QueryServiceStatus);
API int CALL EnumServicesStatusW(H, U, U, void *, U, U *, U *, U *) NAME(EnumServicesStatusW);
API int CALL CloseServiceHandle(H) NAME(CloseServiceHandle);
API long CALL RegOpenKeyExW(H, const W *, U, U, H *) NAME(RegOpenKeyExW);
API long CALL RegCloseKey(H) NAME(RegCloseKey);
API long CALL RegQueryValueExW(H, const W *, U *, U *, void *, U *) NAME(RegQueryValueExW);
API long CALL RegEnumValueW(H, U, W *, U *, U *, U *, void *, U *) NAME(RegEnumValueW);
API long CALL RegEnumKeyExW(H, U, W *, U *, U *, W *, U *, void *) NAME(RegEnumKeyExW);

static U list_tasks(U argc, const W **argv) {
    if (argc && (argc != 1 || !eq(argv[0], L"/nh"))) return error(L"Usage: tasklist [/NH]\r\n");
    struct {
        U size, usage, pid;
        H heap;
        U module, threads, parent, priority, flags;
        W name[260];
    } entry;
    entry.size = sizeof entry;
    H snapshot = CreateToolhelp32Snapshot(2, 0);
    if (snapshot == (H)-1) return error(L"Cannot take a process snapshot.\r\n");
    int ok = argc || out(L"Image Name\tPID\r\n");
    if (ok) {
        for (int more = Process32FirstW(snapshot, &entry); more; more = Process32NextW(snapshot, &entry)) {
            if (!out(entry.name) || !out(L"\t")) { ok = 0; break; }
            decimal(entry.pid);
            if (!out(L"\r\n")) { ok = 0; break; }
        }
        if (ok && GetLastError() != 18) ok = 0; // ERROR_NO_MORE_FILES
    }
    CloseHandle(snapshot);
    return ok ? 0 : error(L"Cannot list processes.\r\n");
}

typedef struct { void *sid; U attributes; U room[20]; } ToolUser;
static int task_owner(H process, ToolUser *user) {
    H token;
    U bytes;
    if (!OpenProcessToken(process, 8, &token)) return 0;
    int ok = GetTokenInformation(token, 1, user, sizeof *user, &bytes);
    CloseHandle(token);
    return ok && user->sid;
}

static U kill_task(U argc, const W **argv) {
    // No implicit force, process names, lists, trees or remote machines.
    const W *text = 0;
    if (argc == 3) {
        if (eq(argv[0], L"/f") && eq(argv[1], L"/pid")) text = argv[2];
        else if (eq(argv[0], L"/pid") && eq(argv[2], L"/f")) text = argv[1];
    }
    U pid;
    if (!text || !number(text, UINT32_MAX, &pid) || !pid || pid == GetCurrentProcessId())
        return error(L"Usage: taskkill /F /PID <one other process of your account>\r\n");
    // Bind both the identity check and the action to the same process, even
    // when an administrator could request a handle for another account.
    H process = OpenProcess(0x1001, 0, pid); // limited query + terminate
    if (!process) return error(L"Cannot open this process.\r\n");
    ToolUser self, other;
    int ok = task_owner((H)-1, &self) && task_owner(process, &other) &&
             EqualSid(self.sid, other.sid) && TerminateProcess(process, 1);
    CloseHandle(process);
    if (!ok) return error(L"Cannot terminate this process.\r\n");
    if (!out(L"Termination requested for PID ")) return 1;
    decimal(pid);
    return out(L".\r\n") ? 0 : 1;
}

static U list_acl(U argc, const W **argv) {
    if (argc != 1 || !*argv[0] || *argv[0] == '/') return error(L"Usage: icacls <one path>\r\n");
    U sd[64], bytes;
    W *sddl;
    // WXE derives these three fields from the actual owner, group and mode.
    if (!GetFileSecurityW(argv[0], 7, sd, sizeof sd, &bytes) ||
        !ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, 1, 7, &sddl, 0))
        return error(L"Cannot read the file security descriptor.\r\n");
    int ok = out(argv[0]) && out(L"  SDDL: ") && out(sddl) && out(L"\r\n");
    LocalFree((H)sddl);
    return ok ? 0 : 1;
}

static int show_service(H manager, const W *name, int active_only) {
    static const W *const states[] = {
        L"", L"STOPPED", L"START_PENDING", L"STOP_PENDING", L"RUNNING",
        L"CONTINUE_PENDING", L"PAUSE_PENDING", L"PAUSED"
    };
    U status[7];
    H service = OpenServiceW(manager, name, 4);
    if (!service) return 0;
    int ok = QueryServiceStatus(service, status);
    CloseServiceHandle(service);
    if (!ok || status[1] < 1 || status[1] > 7) return 0;
    if (active_only && status[1] == 1) return 1;
    if (!out(L"SERVICE_NAME: ") || !out(name) || !out(L"\r\n        STATE : ")) return 0;
    decimal(status[1]);
    return out(L"  ") && out(states[status[1]]) && out(L"\r\n");
}

static int active_services(H manager) {
    typedef struct { W *name, *display; U status[7]; } Service;
    static union { H align; unsigned char data[16384]; } block;
    U resume = 0;
    for (;;) {
        U count, needed, old = resume;
        // Enumerate both states, then require a successful query for each
        // live status. Enumeration alone may report STOPPED on query errors.
        int done = EnumServicesStatusW(manager, 0x30, 3, block.data, sizeof block.data, &needed, &count, &resume);
        if (!done && (GetLastError() != 234 || resume <= old)) return 0;
        const Service *entries = (const Service *)block.data;
        for (U i = 0; i < count; ++i)
            if (!show_service(manager, entries[i].name, 1)) return 0;
        if (done) return 1;
    }
}

static U list_services(U argc, const W **argv) {
    if ((argc != 1 && argc != 2) || !eq(argv[0], L"query")) return error(L"Usage: sc query [service]\r\n");
    H manager = OpenSCManagerW(0, 0, argc == 1 ? 5 : 1);
    if (!manager) return error(L"Cannot open the local service manager.\r\n");
    int ok = argc == 1 ? active_services(manager) : show_service(manager, argv[1], 0);
    CloseServiceHandle(manager);
    return ok ? 0 : error(L"Cannot query the service status.\r\n");
}

static H query_root(const W **path) {
    W root[24];
    U n = 0;
    while ((*path)[n] && (*path)[n] != '\\') {
        if (n + 1 >= sizeof root / sizeof *root) return 0;
        root[n] = (*path)[n];
        ++n;
    }
    root[n] = 0;
    *path += n + ((*path)[n] != 0);
    if (eq(root, L"HKCR") || eq(root, L"HKEY_CLASSES_ROOT")) return 0x80000000u;
    if (eq(root, L"HKCU") || eq(root, L"HKEY_CURRENT_USER")) return 0x80000001u;
    if (eq(root, L"HKLM") || eq(root, L"HKEY_LOCAL_MACHINE")) return 0x80000002u;
    if (eq(root, L"HKU") || eq(root, L"HKEY_USERS")) return 0x80000003u;
    if (eq(root, L"HKCC") || eq(root, L"HKEY_CURRENT_CONFIG")) return 0x80000005u;
    return 0;
}

// Keep unexpanded strings intact. Never print a truncated value as complete.
// A value with no implemented representation fails the query.
static int query_value(const W *name, U type, W *data, U size) {
    static const W digits[] = L"0123456789abcdef";
    if (!out(L"    ") || !out(*name ? name : L"(Default)") || !out(L"    ")) return 0;
    if ((type == 1 || type == 2) && !(size & 1)) {
        U n = size / 2;
        if (n && !data[n - 1]) --n;
        for (U i = 0; i < n; ++i) if (!data[i]) return 0;
        data[n] = 0;
        if (!out(type == 1 ? L"REG_SZ    " : L"REG_EXPAND_SZ    ") || !out(data)) return 0;
    } else if (type == 4 && size == 4) {
        U value = data[0] | ((U)data[1] << 16);
        W hex[9], *p = hex + 8;
        *p = 0;
        do { *--p = digits[value & 15]; } while ((value >>= 4));
        if (!out(L"REG_DWORD    0x") || !out(p)) return 0;
    } else if (type == 3) {
        const unsigned char *p = (const unsigned char *)data;
        if (!out(L"REG_BINARY    ")) return 0;
        for (U i = 0; i < size;) {
            W buf[257];
            U n = 0;
            while (i < size && n < 256) {
                buf[n++] = digits[p[i] >> 4];
                buf[n++] = digits[p[i++] & 15];
            }
            buf[n] = 0;
            if (!out(buf)) return 0;
        }
    } else return 0;
    return out(L"\r\n");
}

static int read_key(H key, const W *path, const W *value) {
    static W label[16384], data[32769];
    U size = sizeof data - sizeof(W), type;
    if (value) {
        if (RegQueryValueExW(key, value, 0, &type, data, &size)) return 0;
        return out(path) && out(L"\r\n") && query_value(value, type, data, size);
    }
    if (!out(path) || !out(L"\r\n")) return 0;
    for (U i = 0;; ++i) {
        U count = sizeof label / sizeof *label;
        size = sizeof data - sizeof(W);
        long rc = RegEnumValueW(key, i, label, &count, 0, &type, data, &size);
        if (rc == 259) break;
        if (rc || !query_value(label, type, data, size)) return 0;
    }
    for (U i = 0;; ++i) {
        U count = sizeof label / sizeof *label;
        long rc = RegEnumKeyExW(key, i, label, &count, 0, 0, 0, 0);
        if (rc == 259) return 1;
        if (rc || !out(path) || !out(L"\\") || !out(label) || !out(L"\r\n")) return 0;
    }
}

static U list_registry(U argc, const W **argv) {
    const W *usage = L"Usage: reg query <local key> [/v name | /ve]\r\n", *value = 0;
    if (argc < 2 || !eq(argv[0], L"query")) return error(usage);
    if (argc == 3 && eq(argv[2], L"/ve")) value = L"";
    else if (argc == 4 && eq(argv[2], L"/v") && *argv[3]) value = argv[3];
    else if (argc != 2) return error(usage);
    const W *path = argv[1];
    H root = query_root(&path), key;
    if (!root) return error(usage);
    if (RegOpenKeyExW(root, path, 0, value ? 1 : 9, &key)) return error(L"Cannot open this key.\r\n");
    int ok = read_key(key, argv[1], value);
    RegCloseKey(key);
    return ok ? 0 : error(L"Cannot read the requested registry data or format.\r\n");
}

static U query(const W *exe, U argc, const W **argv) {
    if (eq(exe, L"tasklist.exe")) return list_tasks(argc, argv);
    if (eq(exe, L"taskkill.exe")) return kill_task(argc, argv);
    if (eq(exe, L"reg.exe")) return list_registry(argc, argv);
    if (eq(exe, L"sc.exe")) return list_services(argc, argv);
    if (eq(exe, L"icacls.exe")) return list_acl(argc, argv);
    return error(L"Unknown command.\r\n");
}
