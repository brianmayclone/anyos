// Win64 process information and pointer encoding in the native guest.
IMPORT int ProcessIdToSessionId(unsigned, unsigned *);
IMPORT unsigned GetModuleFileNameW(uintptr_t, Unit *, unsigned);
IMPORT uintptr_t GetModuleHandleA(const char *);
IMPORT unsigned K32GetModuleFileNameExA(uintptr_t, uintptr_t, char *, unsigned);
IMPORT unsigned K32GetModuleFileNameExW(uintptr_t, uintptr_t, Unit *, unsigned);
IMPORT unsigned K32GetProcessImageFileNameA(uintptr_t, char *, unsigned);
IMPORT unsigned K32GetProcessImageFileNameW(uintptr_t, Unit *, unsigned);
IMPORT int QueryFullProcessImageNameA(uintptr_t, unsigned, char *, unsigned *);
IMPORT int QueryFullProcessImageNameW(uintptr_t, unsigned, Unit *, unsigned *);
IMPORT int GetProcessAffinityMask(uintptr_t, uintptr_t *, uintptr_t *);
IMPORT int SetProcessAffinityMask(uintptr_t, uintptr_t);
IMPORT uintptr_t SetThreadAffinityMask(uintptr_t, uintptr_t);
IMPORT void GetSystemInfo(void *);
IMPORT uintptr_t EncodePointer(uintptr_t);
IMPORT uintptr_t DecodePointer(uintptr_t);
IMPORT int GetComputerNameA(char *, unsigned *);
IMPORT int GetUserNameA(char *, unsigned *);
IMPORT int GetComputerNameW(Unit *, unsigned *);
IMPORT int GetUserNameW(Unit *, unsigned *);
IMPORT unsigned char GetUserNameExW(int, Unit *, unsigned *);

static void test_process_memory(uintptr_t kernel, uintptr_t self, uintptr_t query) {
    typedef struct {
        unsigned cb, faults;
        uintptr_t peak, resident, quotas[4], charge, high, bytes;
    } Counters;
    _Static_assert(sizeof(Counters) == 80, "PROCESS_MEMORY_COUNTERS_EX");
    int (*memory)(uintptr_t, Counters *, unsigned) =
        GetProcAddress(kernel, "K32GetProcessMemoryInfo");
    uintptr_t psapi = LoadLibraryA("psapi.dll");
    int (*legacy)(uintptr_t, Counters *, unsigned) =
        psapi ? GetProcAddress(psapi, "GetProcessMemoryInfo") : NULL;
    void *(*alloc_page)(void *, uintptr_t, unsigned, unsigned) =
        GetProcAddress(kernel, "VirtualAlloc");
    int (*release)(void *, uintptr_t, unsigned) = GetProcAddress(kernel, "VirtualFree");
    Counters before, now;
    now.cb = 0;
    now.bytes = 47;
    if (!memory || !legacy || !alloc_page || !release ||
        memory(0, &now, 80) || GetLastError() != 6 ||
        memory(self, NULL, 80) || GetLastError() != 87 ||
        memory(self, &now, 71) || GetLastError() != 87 || now.cb ||
        !legacy(query, &now, 72) || now.cb != 72 || now.bytes != 47 ||
        !memory(self, &before, 80) || before.cb != 80 ||
        !before.resident || before.peak < before.resident)
        ExitProcess(2831);
    unsigned char *p = alloc_page(NULL, 65536, 0x2000, 4);
    if (!p || !memory(query, &now, 80) || now.bytes != before.bytes ||
        alloc_page(p, 8192, 0x1000, 4) != p ||
        alloc_page(p + 4096, 8192, 0x1000, 4) != p + 4096)
        ExitProcess(2832);
    *(volatile unsigned char *)p = 1;
    if (!memory(self, &now, 80) || now.bytes != before.bytes + 12288 ||
        now.charge != now.bytes || now.high < now.bytes || now.faults <= before.faults ||
        !release(p, 8192, 0x4000) || !memory(self, &now, 80) ||
        now.bytes != before.bytes + 4096 || now.high < before.bytes + 12288 ||
        !release(p, 0, 0x8000) || !memory(self, &now, 80) ||
        now.bytes != before.bytes)
        ExitProcess(2833);
}

static void test_identity(void) {
    char buf[1024];
    unsigned bytes = 0;
    if (GetComputerNameA(NULL, &bytes) || GetLastError() != 111 || bytes < 2 || bytes > sizeof buf)
        ExitProcess(189);
    unsigned required = bytes;
    if (!GetComputerNameA(buf, &bytes) || bytes + 1 != required || !buf[0] || buf[bytes])
        ExitProcess(189);
    bytes = 1;
    buf[0] = '!';
    if (GetUserNameA(buf, &bytes) || GetLastError() != 122 || bytes < 2 ||
        bytes > sizeof buf || buf[0] != '!')
        ExitProcess(189);
    required = bytes;
    if (!GetUserNameA(buf, &bytes) || bytes != required || !buf[0] || buf[bytes - 1])
        ExitProcess(189);
    {
        int (*name)(unsigned, Unit *, unsigned *) =
            GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetComputerNameExW");
        unsigned count = 0;
        if (!name || name(8, NULL, &count) || GetLastError() != 87) ExitProcess(3370);
        for (unsigned kind = 0; kind < 4; ++kind) {
            static Unit normal[257], physical[257];
            unsigned n = 0, m = 257;
            if (name(kind, NULL, &n) || GetLastError() != 234 || !n || n > 257 ||
                !name(kind, normal, &n) || normal[n] ||
                !name(kind + 4, physical, &m) || n != m || physical[m]) ExitProcess(3371);
            for (unsigned i = 0; i < n; ++i)
                if (normal[i] != physical[i]) ExitProcess(3372);
        }
    }
    // Check the relationship between the names without logging them.
    Unit computer[257], user[257], qualified[515];
    unsigned a = 257, b = 257, n = 0;
    if (!GetComputerNameW(computer, &a) || !a || a >= 257 || computer[a] ||
        !GetUserNameW(user, &b) || b < 2 || b > 257 || user[b - 1] ||
        GetUserNameExW(2, NULL, &n) || GetLastError() != 234 || n != a + b + 1 ||
        !GetUserNameExW(2, qualified, &n) || n != a + b || qualified[a] != '\\')
        ExitProcess(189);
    for (unsigned i = 0; i < a; ++i)
        if (qualified[i] != computer[i]) ExitProcess(190);
    for (unsigned i = 0; i < b; ++i)
        if (qualified[a + 1 + i] != user[i]) ExitProcess(190);
    if (GetUserNameExW(8, qualified, &n) || GetLastError() != 1332 ||
        GetUserNameW(user, NULL) || GetLastError() != 87)
        ExitProcess(191);
}

static unsigned pointer_worker(void *arg) {
    uintptr_t *values = arg;
    return DecodePointer(values[1]) != values[0] || EncodePointer(values[0]) != values[1];
}

static int test_device_name(uintptr_t self, const Unit *path, unsigned n) {
    Unit wide[320];
    char ansi[320];
    const Unit *prefix = path[0] == '/' ? L"\\Device\\AnyOSRoot" : L"\\Device\\HarddiskVolume1";
    unsigned skip = path[0] == '/' ? 0 : 2;
    unsigned p = (unsigned)wcsnlen(prefix, 64), len = p + n - skip;
    if (len >= 320 || K32GetProcessImageFileNameW(self, wide, len + 1) != len ||
        K32GetProcessImageFileNameA(self, ansi, len + 1) != len)
        return 0;
    for (unsigned i = 0; i <= len; ++i) {
        Unit c = i < p ? prefix[i] : path[i - p + skip];
        if (wide[i] != (c == '/' ? '\\' : c) || wide[i] != (unsigned char)ansi[i])
            return 0;
    }
    unsigned size = len + 1;
    if (!QueryFullProcessImageNameW(self, 1, wide, &size) || size != len ||
        wcsncmp(wide, prefix, p) || wide[len])
        return 0;
    wide[len] = '?';
    return !K32GetProcessImageFileNameW(self, wide, len) && GetLastError() == 122 &&
           wide[len] == '?' && !K32GetProcessImageFileNameA(self, ansi, 1) &&
           GetLastError() == 122 && !K32GetProcessImageFileNameW(0, wide, 320) &&
           GetLastError() == 6 && !K32GetProcessImageFileNameA(self, NULL, 320) &&
           GetLastError() == 87;
}

#include "windows_station.h"
#include "windows_loader_lock.h"
#include "windows_address_wait.h"
#include "windows_ansi_queries.h"
#include "windows_thread_power.h"

static __declspec(noinline) void test_module_info(uintptr_t kernel, uintptr_t psapi, uintptr_t self,
                                                   uintptr_t main_base, const unsigned *header) {
    struct ModuleInfo { uintptr_t base; unsigned size; uintptr_t entry; } mi;
    int (*module_info)(uintptr_t, uintptr_t, struct ModuleInfo *, unsigned) =
        GetProcAddress(kernel, "K32GetModuleInformation");
    int (*legacy_info)(uintptr_t, uintptr_t, struct ModuleInfo *, unsigned) =
        GetProcAddress(psapi, "GetModuleInformation");
    if (!module_info || !legacy_info || !module_info(self, main_base, &mi, sizeof mi) ||
        mi.base != main_base || mi.size != header[20] || mi.entry != main_base + header[10] ||
        !legacy_info(self, kernel, &mi, sizeof mi) || mi.base != kernel ||
        module_info(self, main_base + 4096, &mi, sizeof mi) || GetLastError() != 6 ||
        module_info(self, kernel, &mi, sizeof mi - 1) || GetLastError() != 122 ||
        module_info(0, kernel, &mi, sizeof mi) || GetLastError() != 6 || mi.base != kernel)
        ExitProcess(1837);
}

__attribute__((noinline)) static void test_key_storage(void) {
    uintptr_t keys = LoadLibraryA("ncrypt.dll"), provider = UINTPTR_MAX;
    unsigned (*enumerate)(unsigned *, void **, unsigned) =
        keys ? GetProcAddress(keys, "NCryptEnumStorageProviders") : NULL;
    unsigned (*open_provider)(uintptr_t *, const Unit *, unsigned) =
        keys ? GetProcAddress(keys, "NCryptOpenStorageProvider") : NULL;
    unsigned (*release)(void *) = keys ? GetProcAddress(keys, "NCryptFreeBuffer") : NULL;
    unsigned (*close_key)(uintptr_t) = keys ? GetProcAddress(keys, "NCryptFreeObject") : NULL;
    unsigned providers = 0;
    void *list = NULL;
    if (!enumerate || !open_provider || !release || !close_key || enumerate(&providers, &list, 0x40) ||
        !list || providers != 1 || release(list) || enumerate(NULL, &list, 0) != 0x80090027 ||
        enumerate(&providers, &list, 1) != 0x80090009 ||
        open_provider(&provider, NULL, 0) || !provider || close_key(provider) ||
        open_provider(&provider, L"unknown", 0) != 0x80090013 ||
        open_provider(&provider, L"unknown", 1) != 0x80090009 ||
        open_provider(NULL, NULL, 0) != 0x80090027)
        ExitProcess(1834);
    unsigned (*finish_key)(uintptr_t, unsigned) = GetProcAddress(keys, "NCryptFinalizeKey");
    unsigned (*export_key)(uintptr_t, uintptr_t, const Unit *, void *, void *, unsigned, unsigned *, unsigned) =
        GetProcAddress(keys, "NCryptExportKey");
    unsigned guard = 123, written = 456;
    if (!finish_key || !export_key || finish_key(1, 0) != 0x80090026 ||
        export_key(1, 0, L"unknown", NULL, &guard, sizeof guard, &written, 0) != 0x80090026 ||
        guard != 123 || written != 456)
        ExitProcess(1835);
}

static void test_process(void) {
    test_address_wait64();
    test_loader_lock();
    test_identity();
    unsigned pid = GetCurrentProcessId(), session = UINT32_MAX;
    if (!ProcessIdToSessionId(pid, &session) || session == UINT32_MAX ||
        ProcessIdToSessionId(0x7ffffffc, &session) || GetLastError() != 87 ||
        ProcessIdToSessionId(0, &session) || GetLastError() != 87 ||
        ProcessIdToSessionId(pid, NULL) || GetLastError() != 87)
        ExitProcess(210);
    if (!test_station(session) || !test_ansi_queries()) ExitProcess(210);
    if (!test_thread_yield() || !test_thread_power()) ExitProcess(245);
    uintptr_t self = GetCurrentProcess(), allowed, active, info[6];
    uintptr_t module = GetModuleHandleA("kernel32.dll");
    int (*get_policy)(uintptr_t, unsigned, unsigned *, size_t) =
        GetProcAddress(module, "GetProcessMitigationPolicy");
    int (*set_policy)(unsigned, const unsigned *, size_t) =
        GetProcAddress(module, "SetProcessMitigationPolicy");
    unsigned image = 0, unsupported = 7, clear = 0;
    if (!get_policy || !set_policy || !get_policy(self, 10, &image, 4) || image != 4 ||
        !set_policy(10, &image, 4) || set_policy(10, &clear, 4) || GetLastError() != 5 ||
        set_policy(10, &unsupported, 4) || GetLastError() != 50 ||
        get_policy(self, 10, &image, (1ull << 32) + 4) || GetLastError() != 87 ||
        get_policy(0, 10, &image, 4) || GetLastError() != 87 ||
        !get_policy(self, 8, &image, 4) || image ||
        get_policy(self, 4, &image, 4) || GetLastError() != 50 ||
        !get_policy(self, 10, &image, 4) || image != 4)
        ExitProcess(1837);
    uintptr_t (*open_process)(unsigned, int, unsigned) = GetProcAddress(module, "OpenProcess");
    unsigned (*process_id)(uintptr_t) = GetProcAddress(module, "GetProcessId");
    if (!open_process || !process_id || process_id(self) != pid ||
        open_process(0x400, 0, 0) || GetLastError() != 87 ||
        open_process(0x400, 0, 0x7ffffffc) || GetLastError() != 87 ||
        open_process(0x00800000, 0, pid)) // No such right
        ExitProcess(211);
    // Reading memory and inheriting are rights of their own on Win64.
    for (unsigned i = 0; i < 2; ++i) {
        uintptr_t own = open_process(i ? 0x400 : 0x410, (int)i, pid);
        if (!own || process_id(own) != pid || !CloseHandle(own)) ExitProcess(211);
    }
    uintptr_t handle = open_process(0x1000, 0, pid);
    test_process_memory(module, self, handle);
    if (!handle || process_id(handle) != pid || !CloseHandle(handle) ||
        process_id(handle) || GetLastError() != 6)
        ExitProcess(212);
    handle = open_process(0x100000, 0, pid);
    if (!handle || process_id(handle) || GetLastError() != 5 ||
        WaitForSingleObject(handle, 0) != 258 || !CloseHandle(handle))
        ExitProcess(213);
    Unit path[260], wide[260];
    char ansi[260];
    unsigned size = 260;
    unsigned n = GetModuleFileNameW(0, path, size);
    if (!n || n >= size || K32GetModuleFileNameExW(self, 0, wide, size) != n ||
        !QueryFullProcessImageNameA(self, 0, ansi, &size) || size != n)
        ExitProcess(180);
    for (unsigned i = 0; i <= n; ++i)
        if (wide[i] != path[i] || (unsigned char)ansi[i] != path[i])
            ExitProcess(181);
    uintptr_t helper = LoadLibraryA("imagehlp.dll"), main_base = GetModuleHandleA(NULL);
    const unsigned *(*nt_header)(uintptr_t) = helper ? GetProcAddress(helper, "ImageNtHeader") : NULL;
    const void *(*directory)(uintptr_t, unsigned char, unsigned short, unsigned *) =
        helper ? GetProcAddress(helper, "ImageDirectoryEntryToData") : NULL;
    const unsigned *header = nt_header ? nt_header(main_base) : NULL;
    unsigned dir_bytes = 99;
    if (!header || *header != 0x4550 || nt_header(1) || nt_header(main_base + 4096) ||
        !directory || !directory(main_base, 1, 1, &dir_bytes) || dir_bytes < 20 ||
        directory(main_base, 1, 4, &dir_bytes) || dir_bytes ||
        directory(main_base, 1, 65535, &dir_bytes) || directory(main_base, 0, 1, &dir_bytes))
        ExitProcess(1836);
    test_key_storage();
    uintptr_t hid = LoadLibraryA("hid.dll");
    void (*hid_guid)(void *) = hid ? GetProcAddress(hid, "HidD_GetHidGuid") : NULL;
    unsigned guid[5] = {0, 0, 0, 0, 42};
    if (!hid_guid) ExitProcess(1832);
    hid_guid(guid);
    if (guid[0] != 0x4d1e55b2 || guid[1] != 0x11cff16f ||
        guid[2] != 0x1100cb88 || guid[3] != 0x30000011 || guid[4] != 42)
        ExitProcess(1833);
    uintptr_t psapi = LoadLibraryA("psapi.dll");
    unsigned (*module_name)(uintptr_t, uintptr_t, Unit *, unsigned) =
        psapi ? GetProcAddress(psapi, "GetModuleFileNameExW") : NULL;
    if (!module_name || module_name(self, 0, wide, 260) != n ||
        module_name(0xffffffff, 0, wide, 260) || GetLastError() != 6 ||
        !GetProcAddress(psapi, "GetModuleFileNameExA") ||
        !GetProcAddress(psapi, "GetProcessImageFileNameA") ||
        !GetProcAddress(psapi, "GetProcessImageFileNameW"))
        ExitProcess(1831);
    uintptr_t kernel = GetModuleHandleA("kernel32.dll");
    test_module_info(kernel, psapi, self, main_base, header);
    size = 260;
    if (!kernel || !K32GetModuleFileNameExA(self, kernel, ansi, size) ||
        !QueryFullProcessImageNameW(self, 0, wide, &size) || size != n)
        ExitProcess(182);
    size = 2;
    if (QueryFullProcessImageNameW(self, 0, wide, &size) || size != 2 || GetLastError() != 122 ||
        K32GetModuleFileNameExW(0xffffffff, 0, wide, 260) || GetLastError() != 6 ||
        K32GetModuleFileNameExW(self, 1, wide, 260) || GetLastError() != 6 ||
        K32GetModuleFileNameExA(self, 0, NULL, 260) || GetLastError() != 87 ||
        QueryFullProcessImageNameW(self, 2, wide, &size) || GetLastError() != 87 ||
        !test_device_name(self, path, n))
        ExitProcess(183);
    GetSystemInfo(info);
    if (!GetProcessAffinityMask(self, &allowed, &active) || !active || active != info[3] ||
        allowed != active || GetProcessAffinityMask(0, &allowed, &active) || GetLastError() != 6 ||
        !SetProcessAffinityMask(self, allowed) || SetProcessAffinityMask(self, 0) || GetLastError() != 87 ||
        SetProcessAffinityMask(0, active) || GetLastError() != 6 ||
        SetThreadAffinityMask(UINTPTR_MAX - 1, allowed) != allowed ||
        SetThreadAffinityMask(UINTPTR_MAX - 1, 0) || GetLastError() != 87 ||
        SetThreadAffinityMask(0, active) || GetLastError() != 6 ||
        SetThreadAffinityMask(UINTPTR_MAX - 1, 1) != active ||
        SetThreadAffinityMask(UINTPTR_MAX - 1, active) != 1 ||
        !SetProcessAffinityMask(self, 1) || !GetProcessAffinityMask(self, &allowed, &active) ||
        allowed != 1 || active != info[3] || !SetProcessAffinityMask(self, active) ||
        GetProcessAffinityMask(self, NULL, &active) || GetLastError() != 87)
        ExitProcess(184);

    // pthreads-win32 duplicates the current thread and probes affinity
    // before recording its identity in TLS.
    uintptr_t affinity_thread = 0, query_only = 0;
    if (!DuplicateHandle(self, UINTPTR_MAX - 1, self, &affinity_thread, 0, 0, 2) ||
        SetThreadAffinityMask(affinity_thread, 1) != active ||
        SetThreadAffinityMask(affinity_thread, active) != 1 ||
        SetThreadAffinityMask(affinity_thread, 0) || GetLastError() != 87 ||
        !DuplicateHandle(self, affinity_thread, self, &query_only, 0x800, 0, 0) ||
        SetThreadAffinityMask(query_only, 1) || GetLastError() != 5 ||
        !CloseHandle(query_only) || !CloseHandle(affinity_thread) ||
        SetThreadAffinityMask(affinity_thread, active) || GetLastError() != 6)
        ExitProcess(184);

    int (*topology)(void *, unsigned *) = GetProcAddress(kernel, "GetLogicalProcessorInformation");
    static struct { uintptr_t mask; unsigned relation, pad; uint64_t data[2]; } rows[66 + 8 * 64];
    unsigned bytes = 0;
    if (!topology || topology(NULL, &bytes) || GetLastError() != 122 ||
        bytes < ((unsigned)info[4] + 2) * sizeof(rows[0]) || bytes % sizeof(rows[0]) || bytes > sizeof rows)
        ExitProcess(184);
    unsigned short_size = bytes - 1;
    rows[0].mask = 0;
    if (topology(rows, &short_size) || GetLastError() != 122 || short_size != bytes ||
        rows[0].mask || !topology(rows, &bytes) || bytes != short_size)
        ExitProcess(184);
    uintptr_t cores = 0;
    unsigned count = (unsigned)info[4], caches = bytes / sizeof(rows[0]) - count - 2; // see windows_caches.c
    for (unsigned i = 0; i < count; ++i) {
        if (rows[i].relation || !rows[i].mask || (cores & rows[i].mask))
            ExitProcess(184);
        cores |= rows[i].mask;
    }
    if (cores != active || rows[count].relation != 1 || rows[count].mask != active ||
        rows[count+1].relation != 3 || rows[count+1].mask != active)
        ExitProcess(184);

    int (*extended)(unsigned, void *, unsigned *) =
        GetProcAddress(kernel, "GetLogicalProcessorInformationEx");
    static uint64_t ext[66 * 6 + 8 * 64 * 7 + 10];
    unsigned total = 0;
    if (!extended || extended(0xffff, NULL, &total) || GetLastError() != 122 ||
        total != (count + 2) * 48 + caches * 56 + 80 || total > sizeof ext)
        ExitProcess(2415);
    unsigned capacity = total - 1;
    ext[0] = UINT64_MAX;
    if (extended(0xffff, ext, &capacity) || GetLastError() != 122 ||
        capacity != total || ext[0] != UINT64_MAX ||
        !extended(0xffff, ext, &capacity) || capacity != total)
        ExitProcess(2416);
    for (unsigned i = 0; i < count + 2; ++i) {
        const uint64_t *row = ext + 6 * i;
        if (row[0] != ((48ull << 32) | rows[i].relation) ||
            row[3] >> 48 != 1 || row[4] != rows[i].mask || row[5])
            ExitProcess(2417);
    }
    const uint64_t *group = ext + 6 * (count + 2) + 7 * caches;
    if (group[0] != ((80ull << 32) | 4) || group[1] != 0x10001 ||
        (group[4] & 0xffff) != count * 257 || group[9] != active)
        ExitProcess(2418);
    for (unsigned filter = 0; filter <= 4; ++filter) {
        capacity = sizeof ext;
        if (filter == 2 && caches) {
            if (!extended(filter, ext, &capacity) || (unsigned)ext[0] != 2 || capacity != caches * 56)
                ExitProcess(2419);
        } else if (filter == 2) {
            if (extended(filter, ext, &capacity) || GetLastError() != 50)
                ExitProcess(2419);
        } else if (!extended(filter, ext, &capacity) || (unsigned)ext[0] != filter ||
                   capacity != (filter == 0 ? 48 * count : filter == 4 ? 80 : 48))
            ExitProcess(2420);
    }
    if (extended(0, ext, NULL) || GetLastError() != 87 ||
        extended(1234, ext, &capacity) || GetLastError() != 87)
        ExitProcess(2421);

    unsigned (*get_mode)(void) = GetProcAddress(kernel, "GetErrorMode");
    unsigned (*set_mode)(unsigned) = GetProcAddress(kernel, "SetErrorMode");
    if (!get_mode || !set_mode)
        ExitProcess(184);
    unsigned original = get_mode();
    if (set_mode(0x8003) != original || get_mode() != 0x8003 ||
        set_mode(1) != 0x8003 || set_mode(original) != 1 || get_mode() != original)
        ExitProcess(184);

    uintptr_t values[] = {0x1234567887654321, EncodePointer(0x1234567887654321)};
    unsigned id, code;
    uintptr_t thread = CreateThread(NULL, 0, pointer_worker, values, 0, &id);
    if (!thread || WaitForSingleObject(thread, 5000) || !GetExitCodeThread(thread, &code) ||
        code || !CloseHandle(thread) || !EncodePointer(0) || DecodePointer(EncodePointer(0)) ||
        DecodePointer(EncodePointer(UINTPTR_MAX)) != UINTPTR_MAX)
        ExitProcess(185);
}

IMPORT int OpenProcessToken(uintptr_t, unsigned, uintptr_t *);
IMPORT int OpenThreadToken(uintptr_t, unsigned, int, uintptr_t *);
IMPORT int GetTokenInformation(uintptr_t, unsigned, void *, unsigned, unsigned *);
IMPORT int DuplicateToken(uintptr_t, unsigned, uintptr_t *);
IMPORT int IsUserAnAdmin(void);
IMPORT int CheckTokenMembership(uintptr_t, const void *, int *);
IMPORT unsigned GetLengthSid(const void *);
IMPORT int IsValidSid(const void *);

#include "windows_nt_registry.h"

static void test_user_path(unsigned uid) {
    typedef struct { uint16_t length, maximum; Unit *buffer; } NativeString;
    uintptr_t ntdll = GetModuleHandleA("ntdll.dll");
    unsigned (*format)(NativeString *) = GetProcAddress(ntdll, "RtlFormatCurrentUserKeyPath");
    void (*release)(NativeString *) = GetProcAddress(ntdll, "RtlFreeUnicodeString");
    NativeString path;
    static const Unit prefix[] = L"\\Registry\\User\\S-1-22-1-";
    if (!format || !release || format(NULL) != 0xc000000d || format(&path) || !path.buffer ||
        path.length < sizeof prefix || path.length > sizeof prefix + 8 || path.length % 2 ||
        path.maximum != path.length + 2 || path.buffer[path.length / 2])
        ExitProcess(204);
    unsigned i = 0, value = 0;
    for (; prefix[i]; ++i)
        if (path.buffer[i] != prefix[i]) ExitProcess(204);
    for (; i < path.length / 2; ++i) {
        if (path.buffer[i] < '0' || path.buffer[i] > '9') ExitProcess(204);
        value = value * 10 + path.buffer[i] - '0';
    }
    test_nt_registry(path.buffer, path.length / 2);
    release(&path);
    if (value != uid || path.buffer || path.length || path.maximum) ExitProcess(204);
}

static void test_process_owner(unsigned uid) {
    unsigned (*query)(uintptr_t, unsigned, unsigned, void **, void **, void **, void **, void **) =
        GetProcAddress(GetModuleHandleA("advapi32.dll"), "GetSecurityInfo");
    void *owner, *group, *sd, *field;
    int inferred;
    if (!query || query(UINTPTR_MAX, 6, 3, &owner, &group, NULL, NULL, &sd) || !sd ||
        !GetSecurityDescriptorOwner(sd, &field, &inferred) || field != owner || inferred ||
        !IsValidSid(owner) || ((unsigned *)owner)[2] != 1 || ((unsigned *)owner)[3] != uid ||
        !GetSecurityDescriptorGroup(sd, &field, &inferred) || field != group || inferred ||
        !IsValidSid(group) || ((unsigned *)group)[2] != 2 || LocalFree(sd))
        ExitProcess(204);
    // The user and the administrators may open the process, nobody else.
    if (query(UINTPTR_MAX, 6, 4, NULL, NULL, &field, NULL, &sd) || !field || !sd ||
        ((unsigned short *)field)[2] != 2 || ((unsigned *)field)[3] != 0x1fffff || LocalFree(sd) ||
        query(UINTPTR_MAX, 6, 8, NULL, NULL, NULL, &field, &sd) != 50 || field || sd ||
        query(UINTPTR_MAX, 1, 1, &owner, NULL, NULL, NULL, &sd) != 50 || owner || sd ||
        query(0, 6, 1, &owner, NULL, NULL, NULL, &sd) != 6 || owner || sd)
        ExitProcess(204);
    unsigned (*named)(const Unit *, unsigned, unsigned, void **, void **, void **, void **, void **) =
        GetProcAddress(GetModuleHandleA("advapi32.dll"), "GetNamedSecurityInfoW");
    const Unit *path = L"C:\\Windows\\System32\\kernel32.dll";
    if (!named || named(path, 1, 3, &owner, &group, NULL, NULL, &sd) || !sd ||
        !GetSecurityDescriptorOwner(sd, &field, &inferred) || field != owner || inferred ||
        !IsValidSid(owner) || ((unsigned *)owner)[2] != 1 ||
        !GetSecurityDescriptorGroup(sd, &field, &inferred) || field != group || inferred ||
        !IsValidSid(group) || ((unsigned *)group)[2] != 2 || LocalFree(sd))
        ExitProcess(1791);
    int (*valid_acl)(void *) = GetProcAddress(GetModuleHandleA("advapi32.dll"), "IsValidAcl");
    // The access list follows the owner, group and mode of the file. The
    // auditing list needs a privilege.
    if (named(path, 1, 4, NULL, NULL, &field, NULL, &sd) || !field || !sd || !valid_acl || !valid_acl(field) ||
        !((unsigned short *)field)[2] || LocalFree(sd) ||
        named(path, 1, 8, NULL, NULL, NULL, &field, &sd) != 1314 || field || sd ||
        named(path, 4, 1, &owner, NULL, NULL, NULL, &sd) != 87 || owner || sd || // no key of that name
        named(L"MACHINE\\Software", 4, 1, &owner, NULL, NULL, NULL, &sd) || !IsValidSid(owner) || LocalFree(sd) ||
        named(L"C:\\Windows\\System32\\wxe-no-such-file-1791", 1, 1, &owner, NULL,
              NULL, NULL, &sd) != 2 || owner || sd)
        ExitProcess(1791);
}

static void test_tokens(void) {
    uintptr_t token, duplicate;
    unsigned needed;
    union {
        uintptr_t pointers[32];
        unsigned dwords[64];
    } info;
    unsigned *d = info.dwords;
    uintptr_t (*open_process)(unsigned, int, unsigned) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "OpenProcess");
    uintptr_t query = open_process(0x400, 0, GetCurrentProcessId());
    uintptr_t sync = open_process(0x100000, 0, GetCurrentProcessId());
    if (!query || !sync || !OpenProcessToken(query, 8, &token) || !token ||
        !CloseHandle(token) || !CloseHandle(query) ||
        OpenProcessToken(query, 8, &token) || token || GetLastError() != 6 ||
        OpenProcessToken(sync, 8, &token) || token || GetLastError() != 5 || !CloseHandle(sync))
        ExitProcess(203);
    // The WXE principal can be queried but cannot be changed through these handles.
    if (OpenProcessToken(0xffffffff, 8, &token) || token || GetLastError() != 6 ||
        OpenProcessToken(UINTPTR_MAX, 0x200, &token) || token || GetLastError() != 5 ||
        OpenThreadToken(UINTPTR_MAX - 1, 8, 1, &token) || token || GetLastError() != 1008 ||
        !OpenProcessToken(UINTPTR_MAX, 10, &token) || !token)
        ExitProcess(203);
    d[0] = 1234;
    if (GetTokenInformation(token, 1, &info, 31, &needed) || needed != 32 ||
        GetLastError() != 122 || d[0] != 1234 || !GetTokenInformation(token, 1, &info, 32, &needed) ||
        info.pointers[0] != (uintptr_t)(d + 4) || d[2] || !IsValidSid(d + 4) ||
        GetLengthSid(d + 4) != 16 || d[6] != 1)
        ExitProcess(204);
    unsigned uid = d[7];
    test_user_path(uid);
    test_process_owner(uid);
    if (IsUserAnAdmin() != (uid == 0)) ExitProcess(204);
    if (GetTokenInformation(UINTPTR_MAX - 3, 25, NULL, 0, &needed) || needed != 28 ||
        GetLastError() != 122 || !GetTokenInformation(token, 25, &info, 28, &needed) ||
        info.pointers[0] != (uintptr_t)(d + 4) || d[2] != 0x60 ||
        GetLengthSid(d + 4) != 12 || d[5] != 16u << 24 || d[6] != (uid ? 0x2000u : 0x3000u))
        ExitProcess(205);
    // A token of a logon session also names that session, S-1-5-5-0-id
    unsigned logon = GetTokenInformation(token, 28, &info, sizeof info, &needed);
    if (logon ? d[0] != 1 || needed != 44 || d[4] != 0xc0000007u || d[6] != 0x301 || d[7] != 5u << 24 || d[8] != 5
              : GetLastError() != 1168)
        ExitProcess(206);
    if (!GetTokenInformation(token, 2, &info, sizeof info, &needed) ||
        d[0] != (uid ? 3u : 4u) + 2 * logon || needed != d[0] * 32 ||
        d[needed / 4 - 6] != 0x101 || d[needed / 4 - 5] != 5u << 24 ||
        d[needed / 4 - 4] != 11 ||
        // Whoever logs on at the screen is INTERACTIVE, S-1-5-4, as on Windows
        (logon && (d[needed / 4 - 9] != 0x101 || d[needed / 4 - 8] != 5u << 24 || d[needed / 4 - 7] != 4)) ||
        info.pointers[1] != (uintptr_t)(d + 2 + 4 * d[0]) ||
        info.pointers[2 * d[0] - 1] != (uintptr_t)((uint8_t *)d + needed - 12))
        ExitProcess(206);
    int member;
    void *everyone = (uint8_t *)d + needed - 12;
    if (!CheckTokenMembership(0, (uint8_t *)d + needed - 24, &member) || !member)
        ExitProcess(206);
    uintptr_t denied = 1;
    if (DuplicateToken(token, 3, &duplicate) || GetLastError() != 1346 || duplicate ||
        !DuplicateToken(token, 2, &duplicate) ||
        !GetTokenInformation(duplicate, 9, d, 4, &needed) || d[0] != 2 ||
        !GetTokenInformation(duplicate, 1, &info, 32, &needed) || d[7] != uid ||
        DuplicateToken(duplicate, 2, &denied) || GetLastError() != 5 || denied ||
        !CloseHandle(duplicate) ||
        !DuplicateToken(token, 1, &duplicate) || !CloseHandle(token) ||
        !GetTokenInformation(duplicate, 9, d, 4, &needed) || d[0] != 1 ||
        !CheckTokenMembership(duplicate, everyone, &member) || !member ||
        GetTokenInformation(token, 8, d, 4, &needed) || GetLastError() != 6 ||
        !GetTokenInformation(duplicate, 8, d, 4, &needed) || d[0] != 2 || !CloseHandle(duplicate))
        ExitProcess(207);
}
