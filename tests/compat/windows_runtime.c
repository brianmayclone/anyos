// Win64 startup, bounded writes and MSVC type metadata in a real WXE PE.
#include <stddef.h>
#include <stdint.h>
#include "windows_com.h"
#include "windows_registry.h"
#define IMPORT __declspec(dllimport)
typedef uint16_t Unit;
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
IMPORT uintptr_t GetCurrentProcess(void);
IMPORT int IsProcessorFeaturePresent(unsigned);
IMPORT int IsWow64Process(uintptr_t, int *);
IMPORT unsigned GetVersion(void);
IMPORT int GetVersionExA(unsigned *);
IMPORT int GetVersionExW(unsigned *);
IMPORT unsigned ExpandEnvironmentStringsW(const Unit *, Unit *, unsigned);
IMPORT unsigned GetLastError(void);
IMPORT void SetLastError(unsigned);
IMPORT unsigned GetErrorInfo(unsigned, void **);
IMPORT unsigned SetErrorInfo(unsigned, void *);
IMPORT int SetEnvironmentVariableW(const Unit *, const Unit *);
#define API IMPORT
#define u32 uint32_t
#include "windows_events.h"
#undef u32
#undef API
#include "windows_services.h"
IMPORT uintptr_t FindFirstFileExW(const Unit *, unsigned, void *, unsigned, const void *, unsigned);
IMPORT int FindClose(uintptr_t);
IMPORT unsigned GetSystemDirectoryA(char *, unsigned);
IMPORT unsigned GetSystemDirectoryW(Unit *, unsigned);
IMPORT unsigned GetWindowsDirectoryA(char *, unsigned);
IMPORT unsigned GetSystemWindowsDirectoryA(char *, unsigned);
IMPORT unsigned GetSystemWow64DirectoryA(char *, unsigned);
IMPORT unsigned SHGetFolderPathW(uintptr_t, unsigned, uintptr_t, unsigned, Unit *);
IMPORT unsigned SHGetFolderPathA(uintptr_t, unsigned, uintptr_t, unsigned, char *);
IMPORT int SHGetSpecialFolderPathW(uintptr_t, Unit *, unsigned, int);
IMPORT int SHGetSpecialFolderPathA(uintptr_t, char *, unsigned, int);
IMPORT uintptr_t CreateEventExW(const void *, const Unit *, unsigned, unsigned);
IMPORT uintptr_t CreateMutexExA(const void *, const char *, unsigned, unsigned);
IMPORT uintptr_t CreateMutexExW(const void *, const Unit *, unsigned, unsigned);
IMPORT uintptr_t OpenMutexA(unsigned, int, const char *);
IMPORT uintptr_t OpenMutexW(unsigned, int, const Unit *);
IMPORT int ReleaseMutex(uintptr_t);
IMPORT int DuplicateHandle(uintptr_t, uintptr_t, uintptr_t, uintptr_t *, unsigned, int, unsigned);
IMPORT int ResetEvent(uintptr_t);
IMPORT int SetEvent(uintptr_t);
IMPORT unsigned WaitForSingleObject(uintptr_t, unsigned);
IMPORT int CloseHandle(uintptr_t);
#include "windows_timer_queue.h"
IMPORT uintptr_t CreateThread(void *, size_t, unsigned (*)(void *), void *, unsigned, unsigned *);
IMPORT int GetExitCodeThread(uintptr_t, unsigned *);
#include "windows_nested_worker.h"
#include "windows_wcsftime.h"
#include "windows_copyfile.h"
#include "windows_thread_files.h"
#include "windows_actctx.h"
#include "windows_ucrt_strings.h"
#include "windows_ucrt_format.h"
#include "windows_msvcrt_files.h"
#include "windows_ucrt_util.h"
#include "windows_ucrt_numbers.h"
#include "windows_winrt.h"
#include "windows_icons64.h"
#include "windows_dos_paths.h"
#include "windows_parameters.h"
#include "windows_atoms.h"
#include "windows_ime.h"
#include "windows_sddl.h"
#include "windows_format_message.h"
#include "windows_attribute_errors.h"
IMPORT uintptr_t GetProcessHeap(void);
IMPORT void *HeapAlloc(uintptr_t, unsigned, size_t);
IMPORT int HeapFree(uintptr_t, unsigned, void *);
#include "windows_cabinet.h"
#include "windows_named_events.h"
#include "windows_heap_size.h"
#include "windows_rpc.h"
IMPORT unsigned CoInitializeEx(void *, unsigned);
IMPORT unsigned CoInitialize(void *);
IMPORT unsigned CoGetApartmentType(int *, int *);
IMPORT void CoUninitialize(void);
IMPORT unsigned CoEnableCallCancellation(void *);
IMPORT unsigned CoDisableCallCancellation(void *);
IMPORT unsigned CoCancelCall(unsigned, unsigned);
IMPORT unsigned GetTickCount(void);
IMPORT uintptr_t GetKeyboardLayout(unsigned);
IMPORT int GetKeyboardLayoutList(int, uintptr_t *);
IMPORT short VkKeyScanExW(Unit, uintptr_t);
IMPORT short VkKeyScanW(Unit);
IMPORT long RegGetValueW(uintptr_t, const Unit *, const Unit *, unsigned, unsigned *, void *, unsigned *);
#include "windows_regdelete.h"
#include "windows_regstrings.h"
#include "windows_device_inventory.h"
IMPORT long CoCreateGuid(uint8_t *);
IMPORT int StringFromGUID2(const uint8_t *, Unit *, int);
IMPORT unsigned StringFromCLSID(const uint8_t *, Unit **);
IMPORT unsigned IIDFromString(const Unit *, uint8_t *);
IMPORT unsigned StringFromIID(const uint8_t *, Unit **);
IMPORT void CoTaskMemFree(void *);
#include "windows_folders.h"
IMPORT int tolower(int);
IMPORT int strncpy_s(char *, size_t, const char *, size_t);
IMPORT int _ui64toa_s(uint64_t, char *, size_t, int);
IMPORT size_t strnlen(const char *, size_t);
IMPORT const char *__std_type_info_name(void *, void *);
IMPORT int __std_type_info_compare(const void *, const void *);
IMPORT void __std_type_info_destroy_list(void *);

#include "windows_dispatch.h"
#include "windows_d2d.h"

IMPORT int _setmbcp(int);
IMPORT int __initialize_lconv_for_unsigned_char(void);
IMPORT int _getmbcp(void);
IMPORT int _configthreadlocale(int);
IMPORT void *_create_locale(unsigned, const char *);
IMPORT void *_wcreate_locale(unsigned, const Unit *);
IMPORT void *_get_current_locale(void);
IMPORT void _free_locale(void *);
IMPORT void _lock_locales(void);
IMPORT void _unlock_locales(void);
IMPORT const char *setlocale(unsigned, const char *);

static unsigned private_locale(void *unused) {
    (void)unused;
    if (_configthreadlocale(0) != 2 || _configthreadlocale(1) != 2 ||
        _configthreadlocale(0) != 1 || setlocale(0, NULL)[0] != 'C' ||
        !setlocale(0, ".utf8") || setlocale(0, NULL)[0] != 'e' ||
        _setmbcp(-4) || _getmbcp() != 65001 || _setmbcp(99999) != -1 || _getmbcp() != 65001)
        return 1;
    // Leave the private state for the thread-exit callback.
    return 0;
}

// A German number is read and written with a comma, unless a handle says otherwise.
static void test_regional_numbers(void) {
    uintptr_t crt = LoadLibraryA("msvcrt.dll");
    const char *(*select)(unsigned, const char *) = GetProcAddress(crt, "setlocale");
    double (*read)(const char *, char **) = GetProcAddress(crt, "strtod");
    int (*print)(char *, size_t, const char *, ...) = GetProcAddress(crt, "_snprintf");
    static char text[16];
    char *end;
    if (!select || !read || !print || !select(0, "de-DE") || read("1,5", &end) != 1.5 || *end)
        ExitProcess(2830);
    if (print(text, sizeof text, "%.2f", 2.25) != 4 || text[1] != ',' || !select(0, "C") ||
        read("1.5", &end) != 1.5 || *end)
        ExitProcess(2831);
}

static unsigned change_locale(void *ready) {
    if (!SetEvent((uintptr_t)ready))
        return 1;
    return !setlocale(0, ".utf8");
}

static void test_legacy_locale(void) {
    uintptr_t crt = LoadLibraryA("msvcrt.dll");
    const char *(*select)(unsigned, const char *) = GetProcAddress(crt, "setlocale");
    const Unit *(*wide)(unsigned, const Unit *) = GetProcAddress(crt, "_wsetlocale");
    int (*width)(void) = GetProcAddress(crt, "___mb_cur_max_func");
    size_t (*format)(char *, size_t, const char *, const int *) = GetProcAddress(crt, "strftime");
    if (!select || !wide || !width || !format || !select(0, ".utf8") || width() != 4 ||
        !wide(0, L"C") || width() != 1 || select(6, NULL))
        ExitProcess(2810);
    int (*decode)(Unit *, const char *, size_t) = GetProcAddress(crt, "mbtowc");
    size_t (*encode)(char *, const Unit *, size_t) = GetProcAddress(crt, "wcstombs");
    Unit ch = 0;
    char bytes[8];
    bytes[0] = 0;
    static const Unit pair[] = {0xd83d, 0xde00, 0};
    if (!decode || !encode || decode(&ch, "Q", 1) != 1 || ch != 'Q' ||
        decode(&ch, "", 1) || ch || decode(&ch, "\xff", 1) != 1 || ch != 255 ||
        encode(bytes, L"\u20ac", sizeof bytes) != SIZE_MAX || !select(0, ".utf8"))
        ExitProcess(2813);
    if (decode(&ch, "\xe2\x82\xac", 3) != 3 || ch != 0x20ac ||
        decode(NULL, "\xc3\xa4", 2) != 2 || decode(&ch, "\xc3", 1) != -1 ||
        decode(&ch, "\xe0\x80\x80", 3) != -1 || decode(&ch, "\xed\xa0\x80", 3) != -1 ||
        encode(NULL, pair, 0) != 4 || encode(bytes, pair, 3) || bytes[0] ||
        encode(bytes, pair, 5) != 4 || (unsigned char)bytes[0] != 0xf0 ||
        (unsigned char)bytes[1] != 0x9f || (unsigned char)bytes[2] != 0x98 ||
        (unsigned char)bytes[3] != 0x80 || bytes[4] || !select(0, "C"))
        ExitProcess(2814);
    const char *name = select(0, NULL);
    static const int leap[] = {5, 6, 0, 29, 1, 124, 4, 59, 0};
    char date[11];
    if (!name || name[0] != 'C' || name[1] || format(date, sizeof date, "%Y-%m-%d", leap) != 10)
        ExitProcess(2811);
    for (unsigned i = 0; i < sizeof date; ++i)
        if (date[i] != "2024-02-29"[i])
            ExitProcess(2812);
}

static void test_locale_lock(void) {
    unsigned id, code;
    uintptr_t ready = CreateEventExW(NULL, NULL, 0, 0x100002);
    _lock_locales();
    _lock_locales();
    if (!ready || __initialize_lconv_for_unsigned_char() || !setlocale(0, "C") || setlocale(6, ".utf8"))
        ExitProcess(235);
    uintptr_t thread = CreateThread(NULL, 0, change_locale, (void *)ready, 0, &id);
    if (!thread || WaitForSingleObject(ready, 5000))
        ExitProcess(236);
    _unlock_locales();
    if (WaitForSingleObject(thread, 25) != 258 || setlocale(0, NULL)[0] != 'C')
        ExitProcess(237);
    _unlock_locales();
    if (WaitForSingleObject(thread, 5000) || !GetExitCodeThread(thread, &code) || code ||
        setlocale(0, NULL)[0] != 'e' || !setlocale(0, "C") ||
        !CloseHandle(thread) || !CloseHandle(ready))
        ExitProcess(238);
    thread = CreateThread(NULL, 0, private_locale, NULL, 0, &id);
    if (!thread || WaitForSingleObject(thread, 5000) || !GetExitCodeThread(thread, &code) ||
        code || !CloseHandle(thread) || _getmbcp() || setlocale(0, NULL)[0] != 'C')
        ExitProcess(239);
    void *first = _create_locale(0, ".utf8");
    void *second = _wcreate_locale(2, L"C");
    void *current = _get_current_locale();
    if (!first || !second || !current || first == second || first == current ||
        _create_locale(6, "C") || _create_locale(0, NULL) || _wcreate_locale(0, L"invalid") ||
        _configthreadlocale(3) != -1 || _configthreadlocale(1) != 2 ||
        setlocale(0, NULL)[0] != 'C' || !setlocale(0, ".utf8") ||
        _configthreadlocale(2) != 1 || setlocale(0, NULL)[0] != 'C')
        ExitProcess(240);
    _free_locale(current);
    _free_locale(second);
    _free_locale(first);
    _free_locale(NULL);
}

static int test_mutex_access(void) {
    const unsigned sync = 0x100000, all = 0x1f0001;
    const Unit *name = L"Local\\WxeRuntimeMutex";
    if (OpenMutexW(sync, 0, name) || GetLastError() != 2 ||
        CreateMutexExA(NULL, NULL, 2, all) || GetLastError() != 87 ||
        CreateMutexExW(NULL, name, 0, 2) || GetLastError() != 87)
        return 231;
    uintptr_t owner = CreateMutexExW(NULL, name, 1, sync);
    uintptr_t other = CreateMutexExA(NULL, "WxeRuntimeMutex", 1, all);
    if (!owner || !other || owner == other || GetLastError() != 183 ||
        !ReleaseMutex(other) || ReleaseMutex(owner) || GetLastError() != 288)
        return 232;
    uintptr_t allowed = OpenMutexA(sync, 0, "WxeRuntimeMutex");
    uintptr_t denied = OpenMutexW(1, 0, name);
    if (!allowed || !denied || WaitForSingleObject(denied, 0) != UINT32_MAX ||
        GetLastError() != 5 || WaitForSingleObject(allowed, 0) || WaitForSingleObject(owner, 0) ||
        !ReleaseMutex(owner) || !ReleaseMutex(allowed))
        return 233;
    uintptr_t self = GetCurrentProcess(), reduced = 0, same = 0, out = 0;
    if (!DuplicateHandle(self, other, self, &reduced, 1, 0, 0) ||
        !DuplicateHandle(self, reduced, self, &same, sync, 0, 2) ||
        WaitForSingleObject(same, 0) != UINT32_MAX || GetLastError() != 5 ||
        DuplicateHandle(self, reduced, self, &out, sync, 0, 0) || GetLastError() != 5 ||
        !CloseHandle(same) || !CloseHandle(reduced))
        return 234;
    if (!CloseHandle(owner) || !CloseHandle(other) || !CloseHandle(denied) ||
        WaitForSingleObject(allowed, 0) || !ReleaseMutex(allowed) || !CloseHandle(allowed) ||
        OpenMutexA(sync, 0, "WxeRuntimeMutex") || GetLastError() != 2)
        return 235;
    return 0;
}
#include "windows_process.h"
#include "windows_resources64.h"
#include "windows_version.h"
#include "windows_children.h"
#include "windows_crt_exit.h"
#include "windows_nls.h"

static int equal(const char *a, const char *b) {
    if (!a || !b) return 0;
    while (*a && *a == *b) { a++; b++; }
    return *a == *b;
}

static void *qi_ref;
static unsigned qi_add_ref(void *self) {
    qi_ref = self;
    return 2;
}

static void test_shell_paths(void) {
    uintptr_t shlwapi = LoadLibraryA("shlwapi.dll");
    unsigned (*search_iid)(void *, const void *, const unsigned *, void **) =
        GetProcAddress(shlwapi, "QISearch");
    if (!search_iid || (void *)search_iid != GetProcAddress(shlwapi, (const char *)219))
        ExitProcess(3520);
    static const unsigned first[] = {7,1,2,3}, second[] = {7,1,2,4};
    static const unsigned unknown[] = {0,0,0xc0,0x46000000}, other[] = {5,1,2,3};
    static const struct { const unsigned *id; int offset; } table[] = {
        {first,8},{second,16},{NULL,0}
    };
    void *vt[] = {NULL,qi_add_ref};
    void *object[] = {NULL,vt,vt};
    void *iface;
    if (search_iid(object,table,second,&iface) || iface != object+2 || qi_ref != iface ||
        search_iid(object,table,unknown,&iface) || iface != object+1 || qi_ref != iface ||
        search_iid(object,table,other,&iface) != 0x80004002 || iface)
        ExitProcess(3521);
    unsigned (*hints)(int *) = GetProcAddress(LoadLibraryA("shell32.dll"), "SHQueryUserNotificationState");
    int state = 0;
    if (!hints || hints(NULL) != 0x80070057 || hints(&state) || state != 5) ExitProcess(3522);
    Unit wide[260];
    unsigned record[148];
    const Unit *kernel = L"C:\\Windows\\System32\\kernel32.dll";
    uintptr_t search = FindFirstFileExW(kernel, 1, record, 0, NULL, 2);
    if (search == UINTPTR_MAX || search <= UINT32_MAX || (record[0] & 16) ||
        !record[8] || !FindClose(search) ||
        FindFirstFileExW(kernel, 2, record, 0, NULL, 0) != UINTPTR_MAX || GetLastError() != 87 ||
        FindFirstFileExW(kernel, 0, record, 2, NULL, 0) != UINTPTR_MAX || GetLastError() != 50)
        ExitProcess(209);
    uintptr_t msv = LoadLibraryA("msvcrt.dll");
    intptr_t (*first_file)(const Unit *, void *) = GetProcAddress(msv, "_wfindfirst");
    int (*next_file)(intptr_t, void *) = GetProcAddress(msv, "_wfindnext");
    int (*close_files)(intptr_t) = GetProcAddress(msv, "_findclose");
    if (!first_file || !next_file || !close_files) ExitProcess(2700);
    intptr_t cur = first_file(kernel, record);
    Unit *filename = (Unit *)record + 18;
    if (cur == -1 || record[8] == 0 || filename[0] != 'k' || filename[11] != 'l' ||
        filename[12] || next_file(cur, record) != -1 || close_files(cur)) ExitProcess(2701);
    cur = first_file(L"C:\\Windows\\System32\\*.dll", record);
    if (cur == -1 || !filename[0] || next_file(cur, record) || !filename[0] ||
        close_files(cur) || next_file(cur, record) != -1) ExitProcess(2702);
    char path[260];
    wide[0] = 123;
    if (GetSystemDirectoryW(NULL, 0) != 20 || GetSystemDirectoryW(wide, 19) != 20 ||
        wide[0] != 123 || GetSystemDirectoryW(wide, 20) != 19 || wide[19] ||
        GetSystemDirectoryA(path, 20) != 19 || !equal(path, "C:\\Windows\\System32"))
        ExitProcess(187);
    for (unsigned i = 0; i < 20; ++i)
        if ((unsigned char)path[i] != wide[i])
            ExitProcess(187);
    if (GetWindowsDirectoryA(path, 260) != 10 || !equal(path, "C:\\Windows") ||
        GetSystemWindowsDirectoryA(path, 260) != 10 || !equal(path, "C:\\Windows") ||
        GetSystemWow64DirectoryA(path, 260) != 19 || !equal(path, "C:\\Windows\\SysWOW64") ||
        GetSystemDirectoryW(NULL, 20) || GetLastError() != 87)
        ExitProcess(188);
    if (SHGetFolderPathA(0, 37, 0, 0, path) || !equal(path, "C:\\Windows\\System32") ||
        SHGetFolderPathA(0, 41, 0, 0, path) || !equal(path, "C:\\Windows\\SysWOW64") ||
        SHGetFolderPathA(0, 38, 0, 0, path) || !equal(path, "C:\\Program Files") ||
        SHGetFolderPathA(0, 42, 0, 0, path) || !equal(path, "C:\\Program Files (x86)") ||
        SHGetFolderPathA(0, 43, 0, 0, path) || !equal(path, "C:\\Program Files\\Common Files") ||
        !SHGetSpecialFolderPathA(0, path, 44, 0) || !equal(path, "C:\\Program Files (x86)\\Common Files"))
        ExitProcess(177);
    if (!SHGetSpecialFolderPathW(0, wide, 23, 1) ||
        SHGetFolderPathA(0, 23, UINTPTR_MAX, 1, path) ||
        !equal(path, "C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs"))
        ExitProcess(178);
    if (SHGetFolderPathW(0, 35, 0xffffffff, 0, wide) != 0x80070057 || wide[0] ||
        SHGetFolderPathW(0, 35, 0, 2, wide) != 0x80070057 || wide[0] ||
        SHGetFolderPathA(0, 0xff, 0, 0, path) != 0x80070057 || path[0] ||
        SHGetFolderPathA(0, 0xc023, 0, 0, path) != 0x80070057 || path[0])
        ExitProcess(179);
}

static unsigned ole_flags(void) {
    const unsigned *ole;
    __asm__ volatile ("movq %%gs:0x1758, %0" : "=r"(ole) :: "memory");
    return ole ? ole[5] : 0;
}

static unsigned apartment_worker(void *arg) {
    (void)arg;
    int type, qualifier;
    if (ole_flags() || CoGetApartmentType(&type, &qualifier) || type != 1 || qualifier != 1 ||
        CoInitialize(NULL) || CoGetApartmentType(&type, &qualifier) || type != 3 || qualifier ||
        CoInitializeEx(NULL, 0) != 0x80010106 || ole_flags() != 0x80)
        return 1;
    void *object = NULL;
    if (CoInitializeSecurity(NULL, -1, NULL, NULL, 0, 3, NULL, 0, NULL) != 0x80010119 ||
        CoCreateInstance(test_class, NULL, 1, test_iid, &object) != 0x8001010e || object ||
        CoRevokeClassObject(active_class) != 0x8001010e)
        return 2;
    if (CoCancelCall(0, 0) != 0x80010140 || CoDisableCallCancellation(NULL) != 0x80010140 ||
        CoEnableCallCancellation(NULL) || CoCancelCall(0, 0) != 0x80004002)
        return 3;
    // Let the thread's FLS destructors release both the main STA and cancellation state.
    return 0;
}

typedef struct { unsigned dispid, reserved; unsigned *count; } ContextData;
static unsigned context_probe(ContextData *data) {
    ++*data->count;
    return 0x8000000b;
}
static void test_com_context(void) {
    static const unsigned callback[] = {0x1da, 0, 0xc0, 0x46000000};
    static const unsigned unknown[] = {0, 0, 0xc0, 0x46000000};
    unsigned (*context)(const void *, void **) =
        GetProcAddress(LoadLibraryA("api-ms-win-core-com-l1-1-0.dll"), "CoGetObjectContext");
    typedef unsigned (*Invoke)(void *, unsigned (*)(ContextData *), ContextData *, const void *, int, void *);
    typedef unsigned (*Release)(void *);
    void *obj, *identity;
    unsigned calls = 0;
    ContextData data = {0, 0, &calls};
    if (!context || context(callback, &obj) != 0x800401f0 || obj || CoInitialize(NULL) ||
        context(callback, &obj) || context(unknown, &identity) || obj != identity)
        ExitProcess(3350);
    Invoke invoke = (*(Invoke **)obj)[3];
    (*(Release **)identity)[2](identity);
    if (invoke(obj, context_probe, &data, unknown, 3, NULL) != 0x80070057 ||
        invoke(obj, context_probe, &data, callback, 3, NULL) != 0x8000000b || calls != 1)
        ExitProcess(3351);
    CoUninitialize();
    if (CoInitialize(NULL) || invoke(obj, context_probe, &data, callback, 3, NULL) != 0x80010108 ||
        calls != 1 || (*(Release **)obj)[2](obj)) ExitProcess(3352);
    CoUninitialize();
}

static void test_apartments(void) {
    unsigned tick = GetTickCount();
    int type, qualifier;
    if (!tick || CoGetApartmentType(&type, &qualifier) != 0x800401f0 ||
        CoGetApartmentType(&type, NULL) != 0x80070057 ||
        CoInitializeEx(NULL, 1) != 0x80070057 || CoInitialize((void *)1) != 0x80070057 ||
        CoInitializeEx(NULL, 0) || CoInitializeEx(NULL, 4) != 1 ||
        CoInitialize(NULL) != 0x80010106)
        ExitProcess(83);
    if (ole_flags() != 0x140) ExitProcess(3510);
    int com = test_com();
    if (com) ExitProcess(com);
    if (CoEnableCallCancellation(NULL) || CoEnableCallCancellation(NULL) ||
        CoDisableCallCancellation((void *)1) != 0x80070057 || CoDisableCallCancellation(NULL))
        ExitProcess(194);
    CoUninitialize();
    unsigned id, code;
    if (ole_flags() != 0x140) ExitProcess(3511);
    uintptr_t thread = CreateThread(NULL, 0, apartment_worker, NULL, 0, &id);
    if (!thread || WaitForSingleObject(thread, 5000) || !GetExitCodeThread(thread, &code) ||
        code || !CloseHandle(thread) || CoGetApartmentType(&type, &qualifier) ||
        type != 1 || qualifier)
        ExitProcess(84);
    if (CoCancelCall(id, 0) != 0x80010140 || CoCancelCall(0, 0) != 0x80004002)
        ExitProcess(195);
    CoUninitialize();
    if (ole_flags()) ExitProcess(3512);
    if (refs != 1 || CoGetApartmentType(&type, &qualifier) != 0x800401f0 || CoInitialize(NULL) ||
        CoGetApartmentType(&type, &qualifier) || type != 3 || qualifier)
        ExitProcess(85);
    if (CoDisableCallCancellation(NULL) != 0x80010140)
        ExitProcess(196);
    if (ole_flags() != 0x80) ExitProcess(3513);
    CoUninitialize();
    if (ole_flags()) ExitProcess(3514);
}

#include "windows_threadpool.h"
static unsigned release_worker(void *arg) {
    void (*release_exit)(uintptr_t, unsigned) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "FreeLibraryAndExitThread");
    if (release_exit) release_exit((uintptr_t)arg, 0x1234);
    return 0;
}

IMPORT uintptr_t GetCurrentThread(void);
IMPORT int GetProcessTimes(uintptr_t, uint64_t *, uint64_t *, uint64_t *, uint64_t *);
IMPORT int GetThreadTimes(uintptr_t, uint64_t *, uint64_t *, uint64_t *, uint64_t *);

static unsigned time_worker(void *arg) {
    uint64_t *snapshot = arg;
    uint64_t start, other, end, kernel, user;
    if (!GetThreadTimes(GetCurrentThread(), &other, &end, &kernel, &user) ||
        other < snapshot[0] || end ||
        !GetProcessTimes(GetCurrentProcess(), &start, &end, &kernel, &user) ||
        start != snapshot[0] || end)
        return 1;
    snapshot[1] = kernel;
    snapshot[2] = user;
    return 0;
}

static void test_cpu_times(void) {
    unsigned (*delay)(unsigned, const int64_t *) =
        GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtDelayExecution");
    int64_t yield = 0, relative = -10000;
    if (!delay || delay(0, &yield) || delay(0, &relative) ||
        delay(0, NULL) != 0xc0000005u)
        ExitProcess(2339);
    uint64_t start, other, end = 1, kernel, user, k2, u2;
    uintptr_t process = GetCurrentProcess(), thread = GetCurrentThread();
    uintptr_t real, private_copy;
    unsigned flags;
    if (!DuplicateHandle(process, thread, process, &real, 0, 1, 2) ||
        !real || real > INT32_MAX || real == thread ||
        !GetHandleInformation(real, &flags) || flags != 1 ||
        !DuplicateHandle(process, real, process, &private_copy, 0, 0, 2) ||
        !GetHandleInformation(private_copy, &flags) || flags ||
        !SetHandleInformation(real, 1, 0) || !GetHandleInformation(real, &flags) || flags ||
        !CloseHandle(real) || GetHandleInformation(real, &flags) || GetLastError() != 6 ||
        !CloseHandle(private_copy))
        ExitProcess(2338);
    if (!GetProcessTimes(process, &start, &end, &kernel, &user) || !start || end)
        ExitProcess(2331);
    end = 1;
    if (!GetThreadTimes(thread, &other, &end, &k2, &u2) || other != start || end)
        ExitProcess(2332);
    if (!GetProcessTimes(process, &other, &end, &k2, &u2) || other != start ||
        k2 < kernel || u2 < user)
        ExitProcess(2333);
    if (GetProcessTimes(thread, &start, &end, &kernel, &user) || GetLastError() != 6 ||
        GetThreadTimes(process, &start, &end, &kernel, &user) || GetLastError() != 6 ||
        GetThreadTimes(thread, &start, &end, &kernel, NULL) || GetLastError() != 87)
        ExitProcess(2334);

    uintptr_t (*open_process)(unsigned, int, unsigned) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "OpenProcess");
    uintptr_t h = open_process ? open_process(0x400, 0, GetCurrentProcessId()) : 0, copy;
    if (!h || !GetProcessTimes(h, &other, &end, &kernel, &user) || other != start || end ||
        !DuplicateHandle(process, h, process, &copy, 0x1000, 0, 0) || !CloseHandle(h) ||
        GetProcessTimes(h, &other, &end, &kernel, &user) || GetLastError() != 6 ||
        !GetProcessTimes(copy, &other, &end, &kernel, &user) || other != start || !CloseHandle(copy))
        ExitProcess(2336);
    h = open_process(0x100000, 0, GetCurrentProcessId());
    if (!h || GetProcessTimes(h, &other, &end, &kernel, &user) ||
        GetLastError() != 5 || !CloseHandle(h))
        ExitProcess(2337);

    uint64_t snapshot[3];
    snapshot[0] = other;
    unsigned id, code;
    uintptr_t worker = CreateThread(NULL, 0, time_worker, snapshot, 0, &id);
    if (!worker || WaitForSingleObject(worker, 5000) ||
        !GetExitCodeThread(worker, &code) || code || !CloseHandle(worker) ||
        !GetProcessTimes(process, &start, &end, &kernel, &user) ||
        kernel < snapshot[1] || user < snapshot[2])
        ExitProcess(2335);
}

static int test_profile_integers(void) {
    uintptr_t base = GetModuleHandleA("kernel32.dll");
    unsigned (*ansi)(const char *,const char *,unsigned) = GetProcAddress(base, "GetProfileIntA");
    unsigned (*wide)(const Unit *,const Unit *,unsigned) = GetProcAddress(base, "GetProfileIntW");
    unsigned (*read)(const char *,const char *,unsigned,const char *) = GetProcAddress(base, "GetPrivateProfileIntA");
    uintptr_t (*create)(const Unit *,unsigned,unsigned,void *,unsigned,unsigned,uintptr_t) = GetProcAddress(base, "CreateFileW");
    int (*write)(uintptr_t,const void *,unsigned,unsigned *,void *) = GetProcAddress(base, "WriteFile");
    int (*remove)(const Unit *) = GetProcAddress(base, "DeleteFileW");
    if (!ansi || !wide || !read || !create || !write || !remove ||
        ansi("wxe-test","missing",17) != 17 || wide(L"wxe-test",L"missing",19) != 19)
        return 0;
    static const Unit path[] = L"C:\\Windows\\Temp\\wxe-profile-test.ini";
    static const char ini[] = "[WXE]\r\n Count = 0x2a\r\nNegative=-5";
    uintptr_t h = create(path,0x40000000u,0,NULL,1,0,0);
    if (!h || h == UINTPTR_MAX) return 0;
    unsigned n = 0;
    int ok = write(h,ini,sizeof ini - 1,&n,NULL) && n == sizeof ini - 1;
    ok = CloseHandle(h) && ok &&
         read("wxe","Count",33,"Temp\\wxe-profile-test.ini") == 42 &&
         read("wxe","negative",34,"C:\\Windows\\Temp\\wxe-profile-test.ini") == (unsigned)-5;
    return remove(path) && ok;
}

static __declspec(noinline) void test_obsolete_heap(void) {
    uintptr_t heap = LoadLibraryA("api-ms-win-core-heap-obsolete-l1-1-0.dll");
    if (!heap) ExitProcess(3420);
    uintptr_t kernel = GetModuleHandleA("kernel32.dll");
    void *(*alloc)(unsigned, size_t) = GetProcAddress(kernel, "GlobalAlloc");
    void *(*drop)(void *) = GetProcAddress(kernel, "GlobalFree");
    void *(*lock)(void *) = GetProcAddress(heap, "GlobalLock");
    int (*unlock)(void *) = GetProcAddress(heap, "GlobalUnlock");
    size_t (*size)(void *) = GetProcAddress(heap, "GlobalSize");
    if (!alloc || !drop || !lock || !unlock || !size) ExitProcess(3421);
    void *handle = alloc(0x42, 27);
    if (!handle || !lock(handle) || size(handle) != 27 ||
        unlock(handle) || GetLastError() || drop(handle)) ExitProcess(3422);
}

static __declspec(noinline) void test_error_table(void) {
    uintptr_t crt = LoadLibraryA("api-ms-win-crt-runtime-l1-1-0.dll");
    const int *(*nerr)(void) = GetProcAddress(crt, "__sys_nerr");
    const char *const *(*errlist)(void) = GetProcAddress(crt, "__sys_errlist");
    if (!nerr || !errlist || !nerr() || *nerr() != 81 || !errlist() ||
        nerr() != nerr() || errlist() != errlist()) ExitProcess(588);
    for (int i = 0; i < *nerr(); ++i)
        if (!errlist()[i] || !errlist()[i][0]) ExitProcess(589);
    if (errlist()[2][0] != 'N' || errlist()[80][0] != 'R') ExitProcess(590);
    uintptr_t legacy = LoadLibraryA("msvcrt.dll");
    const int *count = GetProcAddress(legacy, "_sys_nerr");
    const char *const *table = GetProcAddress(legacy, "_sys_errlist");
    if (!count || !table || *count != *nerr() || !table[2] ||
        table[2][0] != 'N' || !table[80] || table[80][0] != 'R') ExitProcess(2699);
}

static __declspec(noinline) void test_path_root(uintptr_t paths) {
    long (*skip_root)(const Unit *, const Unit **) = GetProcAddress(paths, "PathCchSkipRoot");
    const Unit *root_end, *drive = L"C:\\folder", *unc = L"\\\\host\\share\\leaf";
    const Unit *extended = L"\\\\?\\UNC\\host\\share\\", *volume = L"\\\\?\\C:\\folder";
    if (!skip_root || skip_root(drive, &root_end) || root_end != drive + 3 ||
        skip_root(unc, &root_end) || root_end != unc + 13 ||
        skip_root(extended, &root_end) || root_end != extended + 19 ||
        skip_root(volume, &root_end) || root_end != volume + 7 ||
        skip_root(L"relative", &root_end) >= 0 || root_end ||
        skip_root(0, &root_end) >= 0 || skip_root(drive, 0) >= 0)
        ExitProcess(585);
    long (*combine)(Unit *, size_t, const Unit *, const Unit *, unsigned) =
        GetProcAddress(paths, "PathCchCombineEx");
    static Unit buf[32] = L"C:\\dir";
    if (!combine || combine(buf, 32, buf, L"..\\lib", 1) ||
        buf[3] != 'l' || buf[4] != 'i' || buf[5] != 'b' || buf[6] ||
        combine(buf, 32, buf, L"\\root", 0) || buf[3] != 'r' || buf[7] ||
        combine(buf, 32, L"D:\\dir", buf, 0) || buf[0] != 'C' ||
        combine(buf, 3, 0, L"abc", 1) >= 0 || buf[0])
        ExitProcess(586);
    static Unit deep[384];
    for (unsigned i = 0; i < 300; ++i) deep[i] = i % 2 ? '\\' : 'a';
    if (combine(deep, 384, L"C:\\", deep, 1) || deep[301] != 'a' || deep[302])
        ExitProcess(587);
}

static void test_local_memory(void) {
    void *(*local_alloc)(unsigned, uintptr_t) = GetProcAddress(GetModuleHandleA("kernel32.dll"), "LocalAlloc");
    void *(*local_realloc)(void *, uintptr_t, unsigned) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "LocalReAlloc");
    if (!local_alloc || !local_realloc)
        ExitProcess(254);
    void *movable = local_alloc(2, 16);
    if (!movable || LocalFree(movable))
        ExitProcess(254);
    for (unsigned i = 0; i < 2; ++i) {
        unsigned n = i ? 8193 : 31;
        unsigned char *block = local_alloc(0x40, n);
        if (!block || block[0] || block[n - 1])
            ExitProcess(254);
        block[n - 1] = 77;
        if (local_realloc(block, n + 4096, 0) || GetLastError() != 8 || block[n - 1] != 77)
            ExitProcess(254);
        block = local_realloc(block, n + 4096, 0x42);
        if (!block || block[n - 1] != 77 || block[n] || block[n + 4095])
            ExitProcess(254);
        if (LocalFree(block))
            ExitProcess(254);
    }
}

void test_runtime(void) {
    if (!test_profile_integers()) ExitProcess(2336);
    test_cpu_times();
    if (!test_threadpool()) ExitProcess(585);
    uintptr_t userenv = LoadLibraryA("userenv.dll");
    SetLastError(3);
    if (GetProcAddress(userenv, "MissingProfileExport") || GetLastError() != 127)
        ExitProcess(588);
    SetLastError(3);
    if (GetProcAddress(userenv, (const char *)65535) || GetLastError() != 127)
        ExitProcess(589);
    SetLastError(3);
    if (!GetProcAddress(userenv, "GetProfileType") || GetLastError() != 3)
        ExitProcess(590);
    int (*profile_type)(unsigned *) = GetProcAddress(userenv, "GetProfileType");
    unsigned flags_out = ~0u;
    if (!userenv || !profile_type || profile_type(NULL) || GetLastError() != 87 ||
        !profile_type(&flags_out) || flags_out != 0)
        ExitProcess(586);
    int (*profile_dir)(uintptr_t, Unit *, unsigned *) = GetProcAddress(userenv, "GetUserProfileDirectoryW");
    uintptr_t profile_token;
    static Unit user_dir[48], own_dir[48];
    unsigned user_chars = 0;
    // Each account has its own profile.
    unsigned own_chars = ExpandEnvironmentStringsW(L"%USERPROFILE%", own_dir, 48);
    if (own_chars < 11 || own_chars > 48 || own_dir[0] != 'C' || own_dir[8] != '\\' ||
        !profile_dir || !OpenProcessToken(GetCurrentProcess(), 8, &profile_token) ||
        profile_dir(profile_token, NULL, &user_chars) || GetLastError() != 122 ||
        user_chars != own_chars || !profile_dir(profile_token, user_dir, &user_chars) ||
        !CloseHandle(profile_token))
        ExitProcess(587);
    for (unsigned i = 0; i < own_chars; ++i)
        if (user_dir[i] != own_dir[i]) ExitProcess(587);
    int (*release)(uintptr_t) = GetProcAddress(GetModuleHandleA("kernel32.dll"), "FreeLibrary");
    if (!release || release(userenv + 1) || GetLastError() != 6 ||
        LoadLibraryA("userenv.dll") != userenv)
        ExitProcess(596);
    unsigned release_id, result_code;
    uintptr_t worker = CreateThread(NULL, 0, release_worker, (void *)userenv, 0, &release_id);
    if (!worker || WaitForSingleObject(worker, 5000) || !GetExitCodeThread(worker, &result_code)
        || result_code != 0x1234 || !CloseHandle(worker) || !profile_type(&flags_out) ||
        !release(userenv))
        ExitProcess(597);
    uintptr_t shcore = LoadLibraryA("api-ms-win-shcore-obsolete-l1-1-0.dll");
    Unit **(*split_args)(const Unit *, int *) = GetProcAddress(shcore, "CommandLineToArgvW");
    int nargs = 0;
    Unit **words = split_args ? split_args(L"demo \"a b\" c", &nargs) : NULL;
    if (!words || nargs != 3 || words[1][0] != 'a' || words[1][1] != ' ' ||
        words[1][2] != 'b' || words[1][3] || words[2][0] != 'c' || words[3] ||
        LocalFree(words) || !release(shcore)) ExitProcess(623);
    static const struct { const char *contract, *host, *symbol; } contracts[] = {
        {"api-ms-win-core-synch-l1-2-0.dll", "kernel32.dll", "InitializeCriticalSectionEx"},
        {"api-ms-win-core-fibers-l1-1-1.dll", "kernel32.dll", "FlsAlloc"},
        {"api-ms-win-core-localization-l1-2-1.dll", "kernel32.dll", "GetLocaleInfoEx"},
        {"api-ms-win-core-localization-obsolete-l1-2-0.dll", "kernel32.dll", "GetThreadLocale"},
        {"api-ms-win-appmodel-runtime-l1-1-2.dll", "kernel32.dll", "GetCurrentPackageFullName"},
        {"api-ms-win-appmodel-runtime-l1-1-0.dll", "kernel32.dll", "GetCurrentPackageId"},
        {"api-ms-win-security-systemfunctions-l1-1-0.dll", "advapi32.dll", "SystemFunction036"},
        {"api-ms-win-shcore-obsolete-l1-1-0.dll", "shell32.dll", "CommandLineToArgvW"},
        {"api-ms-win-core-com-l1-1-0.dll", "ole32.dll", "CoInitializeEx"},
        {"api-ms-win-core-com-l1-1-0.dll", "ole32.dll", "CoUninitialize"},
        {"api-ms-win-core-com-l1-1-0.dll", "ole32.dll", "CoIncrementMTAUsage"},
        {"api-ms-win-core-com-l1-1-0.dll", "ole32.dll", "CoDecrementMTAUsage"},
        {"combase.dll", "ole32.dll", "CoIncrementMTAUsage"},
        {"combase.dll", "ole32.dll", "CoDecrementMTAUsage"},
        {"api-ms-win-crt-time-l1-1-0.dll", "ucrtbase.dll", "_Wcsftime"},
        {"api-ms-win-core-processthreads-l1-1-0.dll", "advapi32.dll", "OpenProcessToken"},
        {"api-ms-win-core-registry-l1-1-0.dll", "advapi32.dll", "RegCloseKey"},
        {"api-ms-win-core-registry-l1-1-0.dll", "advapi32.dll", "RegCreateKeyExW"},
        {"api-ms-win-core-registry-l1-1-0.dll", "advapi32.dll", "RegDeleteValueW"},
        {"api-ms-win-core-registry-l1-1-0.dll", "advapi32.dll", "RegEnumKeyExW"},
        {"api-ms-win-core-registry-l1-1-0.dll", "advapi32.dll", "RegGetValueW"},
        {"api-ms-win-core-registry-l1-1-0.dll", "advapi32.dll", "RegNotifyChangeKeyValue"},
        {"api-ms-win-core-registry-l1-1-0.dll", "advapi32.dll", "RegOpenKeyExW"},
        {"api-ms-win-core-registry-l1-1-0.dll", "advapi32.dll", "RegQueryInfoKeyW"},
        {"api-ms-win-core-registry-l1-1-0.dll", "advapi32.dll", "RegQueryValueExW"},
        {"api-ms-win-core-registry-l1-1-0.dll", "advapi32.dll", "RegSetValueExW"},
        {"api-ms-win-security-base-l1-1-0.dll", "advapi32.dll", "GetTokenInformation"},
        {"api-ms-win-security-base-l1-1-0.dll", "advapi32.dll", "AllocateAndInitializeSid"},
        {"api-ms-win-security-base-l1-1-0.dll", "advapi32.dll", "CopySid"},
        {"api-ms-win-security-base-l1-1-0.dll", "advapi32.dll", "CreateWellKnownSid"},
        {"api-ms-win-security-base-l1-1-0.dll", "advapi32.dll", "EqualSid"},
        {"api-ms-win-security-base-l1-1-0.dll", "advapi32.dll", "FreeSid"},
        {"api-ms-win-security-base-l1-1-0.dll", "advapi32.dll", "GetLengthSid"},
        {"api-ms-win-security-base-l1-1-0.dll", "advapi32.dll", "GetSidSubAuthority"},
        {"api-ms-win-security-base-l1-1-0.dll", "advapi32.dll", "GetSidSubAuthorityCount"},
        {"api-ms-win-security-base-l1-1-0.dll", "advapi32.dll", "InitializeAcl"},
        {"api-ms-win-security-base-l1-1-0.dll", "advapi32.dll", "IsValidSid"},
        {"api-ms-win-security-base-l1-1-0.dll", "advapi32.dll", "MakeSelfRelativeSD"},
        {"api-ms-win-security-base-l1-1-0.dll", "advapi32.dll", "RevertToSelf"},
        {"api-ms-win-ntuser-sysparams-l1-1-0.dll", "user32.dll", "EnumDisplayMonitors"},
        {"api-ms-win-ntuser-sysparams-l1-1-0.dll", "user32.dll", "GetSystemMetrics"},
        {"api-ms-win-ntuser-sysparams-l1-1-0.dll", "user32.dll", "GetMonitorInfoW"},
        {"api-ms-win-ntuser-sysparams-l1-1-0.dll", "user32.dll", "SystemParametersInfoW"},
        {"api-ms-win-core-string-l2-1-0.dll", "user32.dll", "CharNextW"},
        {"api-ms-win-core-string-l2-1-0.dll", "user32.dll", "CharUpperW"},
        {"api-ms-win-core-registry-l2-1-0.dll", "advapi32.dll", "RegDeleteKeyW"},
    };
    for (unsigned i = 0; i < sizeof contracts / sizeof *contracts; ++i) {
        uintptr_t api = LoadLibraryA(contracts[i].contract);
        void *target = GetProcAddress(GetModuleHandleA(contracts[i].host), contracts[i].symbol);
        if (!api || !target || GetProcAddress(api, contracts[i].symbol) != target || !release(api))
            ExitProcess(i < 15 ? 600 + i : 3000 + i);
    }
    int (*package_id)(unsigned *, void *) = GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetCurrentPackageId");
    unsigned size_bytes = 0, sentinel = 123;
    if (!package_id || package_id(0, 0) != 87 || package_id(&size_bytes, 0) != 15700 || size_bytes)
        ExitProcess(620);
    size_bytes = sizeof sentinel;
    if (package_id(&size_bytes, &sentinel) != 15700 || size_bytes != sizeof sentinel || sentinel != 123)
        ExitProcess(621);
    if (!test_nested_worker()) ExitProcess(199);
    if (!test_wcsftime()) ExitProcess(200);
    size_t (*facet_time)(Unit *, size_t, const Unit *, const int *, const void *) =
        GetProcAddress(GetModuleHandleA("ucrtbase.dll"), "_Wcsftime");
    static const int leap[] = {5, 6, 0, 29, 1, 124, 4, 59, 0};
    Unit year[5];
    if (!facet_time || facet_time(year, 5, L"%Y", leap, NULL) != 4 ||
        year[0] != '2' || year[1] != '0' || year[2] != '2' || year[3] != '4' || year[4] ||
        facet_time(year, 4, L"%Y", leap, NULL) || year[0])
        ExitProcess(624);
    if (!test_timer_queue()) ExitProcess(198);
    static const TestTable table = {factory_query, factory_add, factory_release, factory_create};
    Factory error = {&table};
    void *info = &error;
    refs = 1;
    if (GetErrorInfo(0, &info) != 1 || info || SetErrorInfo(0, &error) || refs != 2 ||
        GetErrorInfo(0, &info) || info != &error || refs != 2 || factory_release(info) != 1 ||
        GetErrorInfo(0, &info) != 1 || info || SetErrorInfo(0, &error) || SetErrorInfo(0, 0) || refs != 1)
        ExitProcess(183);
    test_apartments();
    test_com_context();
    {
        uintptr_t ras = LoadLibraryA("rasapi32.dll");
        unsigned (*connections)(void *, unsigned *, unsigned *) =
            GetProcAddress(ras, "RasEnumConnectionsW");
        unsigned entry[347];
        entry[0] = sizeof entry;
        entry[1] = 0x12345678;
        unsigned bytes = 0, count = 42;
        if (!ras || !connections || connections(NULL, &bytes, &count) || bytes || count ||
            connections(NULL, NULL, &count) != 87 || connections(NULL, &bytes, NULL) != 87)
            ExitProcess(3340);
        bytes = sizeof entry - 1;
        if (connections(entry, &bytes, &count) != 603 || bytes != sizeof entry ||
            connections(entry, &bytes, &count) || bytes || count || entry[1] != 0x12345678)
            ExitProcess(3341);
        entry[0] = 4;
        bytes = sizeof entry;
        if (connections(entry, &bytes, &count) != 632) ExitProcess(3342);
    }
    test_obsolete_heap();
    int winrt_error = test_winrt();
    if (winrt_error)
        ExitProcess(winrt_error);
    int sddl_error = test_sddl();
    if (sddl_error)
        ExitProcess(sddl_error);
    test_dispatch();
    test_file_stream();
    test_regional_numbers();
    test_legacy_locale();
    test_locale_lock();
    uintptr_t cp_module = GetModuleHandleA("kernel32.dll");
    unsigned (*acp)(void) = GetProcAddress(cp_module, "GetACP");
    int (*cp_info)(unsigned, unsigned, unsigned *) = GetProcAddress(cp_module, "GetCPInfoExW");
    int (*basic_info)(unsigned, unsigned *) = GetProcAddress(cp_module, "GetCPInfo");
    unsigned cp_data[137];
    cp_data[136] = 123;
    if (!acp || !cp_info || !basic_info || acp() != 1252 ||
        !cp_info(0, 0, cp_data) || cp_data[0] != 1 || cp_data[5] != acp() ||
        !cp_info(65001, 0, cp_data) || cp_data[0] != 4 || cp_data[5] != 65001 ||
        cp_data[6] != 0x00350036 || cp_data[136] != 123 ||
        !basic_info(1252, cp_data) || cp_data[0] != 1 || cp_data[5] != 65001 ||
        cp_info(42, 0, cp_data) || GetLastError() != 87 ||
        cp_info(1252, 1, cp_data) || GetLastError() != 87 || cp_info(0, 0, NULL))
        ExitProcess(253);
    test_calendar();
    test_messages();
    int d2d_status = test_d2d(0);
    if (d2d_status)
        ExitProcess(500 + d2d_status);
    test_process();
    if (!event_test())
        ExitProcess(174);
    test_file_version();
    test_resources64();
    int copy_error = test_copy_file();
    if (copy_error)
        ExitProcess(copy_error);
    int string_error = test_crt_strings();
    if (string_error)
        ExitProcess(string_error);
    if (!test_crt_util())
        ExitProcess(175);
    int number_error = test_crt_numbers();
    if (number_error)
        ExitProcess(number_error);
    test_msvcrt_files();
    int format_error = test_ucrt_format();
    if (format_error)
        ExitProcess(format_error);
    test_pipes();
    if (!test_exit_tables() || !test_exit_children())
        ExitProcess(252);
    test_children();
    if (!test_global_atoms())
        ExitProcess(212);
    if (!test_join_information())
        ExitProcess(213);
    test_tokens();
    test_locale();
    if (!cabinet_test())
        ExitProcess(584);
    if (!test_attribute_errors())
        ExitProcess(583);
    if (!test_format_message(GetModuleHandleA(NULL)))
        ExitProcess(581);
    if (!test_win64_volumes())
        ExitProcess(582);
    if (!test_dos_paths() || !test_parameters() || !test_ime())
        ExitProcess(251);
    uintptr_t paths = LoadLibraryA("api-ms-win-core-path-l1-1-0.dll");
    long (*canonical)(Unit *, size_t, const Unit *) = GetProcAddress(paths, "PathCchCanonicalize");
    test_path_root(paths);
    test_error_table();
    Unit canonical_path[260];
    if (!canonical || canonical(canonical_path, 260, L"C:\\a\\..\\.\\b...") ||
        canonical_path[0] != 'C' || canonical_path[1] != ':' || canonical_path[2] != '\\' ||
        canonical_path[3] != 'b' || canonical_path[4] ||
        canonical(canonical_path, 260, L"..\\..") || canonical_path[0] != '\\' || canonical_path[1] ||
        (unsigned)canonical(canonical_path, 2, L"abc") != 0x8007007au || canonical_path[0])
        ExitProcess(584);
    test_shell_paths();
    if (!known_folder_test()) ExitProcess(187);
    int devices = device_inventory();
    if (devices) ExitProcess(2860 + devices);
    int registry_error = test_registry_strings();
    if (registry_error) ExitProcess(registry_error);
    registry_error = test_registry_delete();
    if (registry_error) ExitProcess(registry_error);
    int sc_error = test_services();
    if (sc_error) ExitProcess(sc_error);
    int inventory = test_inventory();
    if (inventory) ExitProcess(inventory);
    uintptr_t layout[2] = {0, 123};
    if (VkKeyScanW('a') != 'A' || VkKeyScanExW('A', 0x04090409) != 0x141 ||
        VkKeyScanExW('@', 0x04070407) != 0x651 || VkKeyScanExW('1', 0x040c040c) != 0x131 ||
        VkKeyScanExW(0xffff, 0x04090409) != -1) ExitProcess(86);
    if (GetKeyboardLayoutList(0, NULL) != 1 || GetKeyboardLayoutList(2, layout) != 1 ||
        !layout[0] || layout[1] != 123 || GetKeyboardLayout(0) != layout[0] ||
        GetKeyboardLayoutList(1, NULL) || GetLastError() != 87 ||
        GetKeyboardLayoutList(-1, layout) || GetLastError() != 87)
        ExitProcess(86);
    Unit root[16];
    root[0] = 123;
    if (ExpandEnvironmentStringsW(L"%SystemRoot%", NULL, 0) != 11 ||
        ExpandEnvironmentStringsW(L"%SystemRoot%", root, 10) != 11 || root[0] != 123 ||
        ExpandEnvironmentStringsW(L"%SystemRoot%", root, 16) != 11) ExitProcess(82);
    for (unsigned i = 0; i < 11; i++)
        if (root[i] != L"C:\\Windows"[i]) ExitProcess(82);
    Unit folders[96];
    static const Unit expected_folders[] = L"C:\\Program Files;C:\\Program Files (x86);C:\\Program Files\\Common Files";
    if (ExpandEnvironmentStringsW(L"%programfiles%;%ProgramFiles(x86)%;%CommonProgramW6432%",
                                  folders, 96) != sizeof(expected_folders) / sizeof(*expected_folders))
        ExitProcess(82);
    for (unsigned i = 0; i < sizeof(expected_folders) / sizeof(*expected_folders); ++i)
        if (folders[i] != expected_folders[i]) ExitProcess(82);
    int mutex_error = test_mutex_access();
    if (mutex_error)
        ExitProcess(mutex_error);
    uintptr_t event = CreateEventExW(NULL, NULL, 3, 0x1f0003);
    if (!event || WaitForSingleObject(event, 0) || WaitForSingleObject(event, 0) ||
        !ResetEvent(event) || WaitForSingleObject(event, 0) != 258 || !CloseHandle(event))
        ExitProcess(80);
    event = CreateEventExW(NULL, NULL, 0, 0x100002);
    if (!event || !SetEvent(event) || WaitForSingleObject(event, 0) ||
        WaitForSingleObject(event, 0) != 258 || !CloseHandle(event) ||
        CreateEventExW(NULL, NULL, 4, 0x1f0003) || GetLastError() != 87 ||
        CreateEventExW(NULL, NULL, 0, 4) || GetLastError() != 87)
        ExitProcess(81);
    int named_event_error = test_named_events();
    if (named_event_error)
        ExitProcess(named_event_error);
    test_local_memory();
    int heap_size_error = test_heap_size();
    if (heap_size_error)
        ExitProcess(heap_size_error);
    int thread_file_error = test_thread_files();
    if (thread_file_error)
        ExitProcess(410 + thread_file_error);
    int activation_error = test_activation();
    if (activation_error)
        ExitProcess(420 + activation_error);
    int (*muldiv)(int, int, int) = GetProcAddress(GetModuleHandleA("kernel32.dll"), "MulDiv");
    if (!muldiv || muldiv(15, 120, 96) != 19 || muldiv(-7, 1, 2) != -4 ||
        muldiv(5, -3, -2) != 8 || muldiv(7, 1, -3) != -2 || muldiv(0, 0, 0) != -1 ||
        muldiv(INT32_MAX, INT32_MAX, INT32_MAX) != INT32_MAX ||
        muldiv(INT32_MIN, 1, 1) != INT32_MIN || muldiv(INT32_MIN, -1, 1) != -1 ||
        muldiv(INT32_MIN, INT32_MIN, INT32_MIN) != INT32_MIN || muldiv(INT32_MAX, 2, 1) != -1)
        ExitProcess(448);
    int icon_error = test_icons64();
    if (icon_error)
        ExitProcess(440 + icon_error);
    int rpc_error = test_rpc();
    if (rpc_error)
        ExitProcess(rpc_error);
    // The vtable is outside the data argument passed to VCRUNTIME.
    static struct {
        const char *cached;
        char raw[32];
    } a = {0, ".?AVTest@runtime@wxe@@"}, b = {0, ".?AVTest@runtime@wxe@@"},
      number = {0, ".H"}, other = {0, ".?AV?$Box@H@@"};
    static uintptr_t list[2];
    size_t (*type_hash)(const void *) =
        GetProcAddress(GetModuleHandleA("vcruntime140.dll"), "__std_type_info_hash");
    if (!type_hash || type_hash(&number) != 0xaf64054c2966377bULL ||
        type_hash(&a) != 0x0034877f51424bd0ULL)
        ExitProcess(630);
    const char *name = __std_type_info_name(&a, list);
    if (!equal(name, "class wxe::runtime::Test") || !list[0] || a.cached != name ||
        name != __std_type_info_name(&a, list) || __std_type_info_compare(&a, &b) ||
        type_hash(&a) != type_hash(&b) || !__std_type_info_compare(&a, &number) ||
        !equal(__std_type_info_name(&number, list), "int") ||
        !equal(__std_type_info_name(&other, list), other.raw))
        ExitProcess(61);
    __std_type_info_destroy_list(list);
    if (list[0]) ExitProcess(62);

    char text[24];
    if (tolower('Q') != 'q' || tolower(-1) != -1 ||
        strncpy_s(text, 4, "abcdef", -1) != 80 || !equal(text, "abc") ||
        strnlen(text, 2) != 2 || strncpy_s(text, 4, "abcd", 4) != 34 || *text ||
        _ui64toa_s(UINT64_MAX, text, sizeof text, 16) || !equal(text, "ffffffffffffffff") ||
        _ui64toa_s(255, text, 2, 16) != 34 || *text)
        ExitProcess(63);

    if (!IsProcessorFeaturePresent(10) || IsProcessorFeaturePresent(~0u))
        ExitProcess(64);
    int (*wow2)(uintptr_t, uint16_t *, uint16_t *) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "IsWow64Process2");
    uint16_t process_machine = 1, native_machine = 0;
    if (!wow2 || !wow2(GetCurrentProcess(), &process_machine, &native_machine) ||
        process_machine != 0 || native_machine != 0x8664 ||
        !wow2(GetCurrentProcess(), &process_machine, NULL) ||
        wow2(GetCurrentProcess(), NULL, NULL) || GetLastError() != 87 ||
        wow2(0, &process_machine, &native_machine) || GetLastError() != 6)
        ExitProcess(629);
    int wow = 1;
    unsigned version[71];
    version[0] = 4;
    if (GetVersionExW(version) || GetLastError() != 87 ||
        IsWow64Process(GetCurrentProcess(), 0) || GetLastError() != 87)
        ExitProcess(64);
    for (unsigned i = 5; i < 69; ++i) version[i] = 0xabababab;
    version[0] = sizeof version;
    if (!IsWow64Process(GetCurrentProcess(), &wow) || wow ||
        IsWow64Process(0, &wow) || GetLastError() != 6 || !GetVersionExW(version))
        ExitProcess(64);
    for (unsigned i = 5; i < 69; ++i)
        if (version[i]) ExitProcess(64);
    if (GetVersion() != (version[1] | (version[2] << 8) | ((version[3] & 0x7fff) << 16)))
        ExitProcess(64);
    // OSVERSIONINFOW ends immediately after the 128 UTF-16 code units.
    // Keep both extension words poisoned to catch writes for OSVERSIONINFOEXW.
    static unsigned basic[71];
    for (unsigned i = 1; i < 71; ++i) basic[i] = 0xabababab;
    basic[0] = 276;
    if (!GetVersionExW(basic) || basic[0] != 276 ||
        basic[69] != 0xabababab || basic[70] != 0xabababab)
        ExitProcess(64);
    for (unsigned i = 1; i < 69; ++i)
        if (basic[i] != version[i]) ExitProcess(64);
    unsigned ansi[40];
    ansi[0] = 276;
    if (GetVersionExA(ansi) || GetLastError() != 87)
        ExitProcess(64);
    for (unsigned len = 148; len <= 156; len += 8) {
        ansi[0] = len;
        ansi[len / 4] = 0xcafef00d;
        if (!GetVersionExA(ansi) || ansi[0] != len || ansi[len / 4] != 0xcafef00d ||
            ansi[1] != version[1] || ansi[2] != version[2] || ansi[3] != version[3] ||
            ansi[4] != version[4] || ansi[5] != version[5] ||
            (len == 156 && (ansi[37] != version[69] || ansi[38] != version[70])))
            ExitProcess(64);
    }
    uintptr_t machine = (uintptr_t)(int32_t)0x80000002;
    const Unit *key = L"Software\\Microsoft\\Windows NT\\CurrentVersion";
    unsigned size = 0, type = 0, value = 0;
    if (RegGetValueW(machine, key, L"CurrentMajorVersionNumber", 16, &type, 0, &size) ||
        type != 4 || size != 4 ||
        RegGetValueW(machine, key, L"CurrentMajorVersionNumber", 16, 0, &value, &size) ||
        value != version[1] ||
        RegGetValueW(machine, key, L"CurrentBuild", 0x20000002, &type, &value, &size) != 234 ||
        type != 1 || size <= 4 || value ||
        RegGetValueW(machine, key, L"CurrentBuild", 16, 0, 0, 0) != 1630 ||
        RegGetValueW(machine, key, L"NoSuchValue", 0, 0, 0, 0) != 2 ||
        RegGetValueW(machine, key, L"CurrentBuild", 0x30000, 0, 0, 0) != 87 ||
        RegGetValueW(machine, key, L"CurrentBuild", 0, 0, &value, 0) != 87 ||
        RegGetValueW(0, key, L"CurrentBuild", 0, 0, 0, 0) != 6)
        ExitProcess(65);

    Unit guid[39];
    static const uint8_t sample[] = {0x78,0x56,0x34,0x12,0xbc,0x9a,0xf0,0xde,1,2,3,4,5,6,7,8};
    const Unit *expected = L"{12345678-9ABC-DEF0-0102-030405060708}";
    guid[0] = 1234;
    if (StringFromGUID2(sample, guid, 38) || guid[0] != 1234 ||
        StringFromGUID2(sample, guid, 39) != 39)
        ExitProcess(66);
    for (unsigned i = 0; i < 39; i++)
        if (guid[i] != expected[i]) ExitProcess(67);
    Unit *class_text = guid, *iid_text = guid;
    if (StringFromCLSID(NULL, &class_text) != 0x80070057 || class_text ||
        StringFromIID(sample, NULL) != 0x80070057 ||
        StringFromCLSID(sample, &class_text) || !class_text ||
        StringFromIID(sample, &iid_text) || !iid_text || class_text == iid_text)
        ExitProcess(196);
    for (unsigned i = 0; i < 39; ++i)
        if (class_text[i] != expected[i] || iid_text[i] != expected[i]) ExitProcess(197);
    CoTaskMemFree(class_text);
    unsigned char parsed[16];
    if (IIDFromString(iid_text, parsed))
        ExitProcess(196);
    for (unsigned i = 0; i < 16; ++i)
        if (parsed[i] != sample[i]) ExitProcess(196);
    if (IIDFromString(L"Microsoft.XMLDOM", parsed) != 0x800401f4 ||
        IIDFromString(iid_text, NULL) != 0x80070057 || IIDFromString(NULL, parsed))
        ExitProcess(196);
    for (unsigned i = 0; i < 16; ++i)
        if (parsed[i]) ExitProcess(196);
    CoTaskMemFree(iid_text);
    uint8_t id[16];
    unsigned status = CoCreateGuid(id);
    // Machines without a strong random source must fail explicitly.
    if (status != 0x8007001f && (status || (id[7] >> 4) != 4 || (id[8] >> 6) != 2))
        ExitProcess(68);
    if (status == 0 && (unsigned)CoCreateGuid(0) != 0x80004003)
        ExitProcess(69);
}
