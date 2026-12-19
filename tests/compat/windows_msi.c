// Disposable Windows PE fixture. Never replace an existing Installer catalog.
#include <stddef.h>
#include <stdint.h>
typedef uint16_t Unit;
#define IMPORT __declspec(dllimport) __stdcall
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
IMPORT uintptr_t LoadLibraryA(const char *);
IMPORT void *GetProcAddress(uintptr_t, const char *);
IMPORT uintptr_t CreateFileW(const Unit *, unsigned, unsigned, void *, unsigned, unsigned,
                             uintptr_t);
IMPORT int WriteFile(uintptr_t, const void *, unsigned, unsigned *, void *);
IMPORT int CloseHandle(uintptr_t);
IMPORT int DeleteFileW(const Unit *);

#define PRODUCT L"{B1234567-0000-4000-8000-000000000001}"
#define COMPONENT L"{B1234567-0000-4000-8000-000000000002}"
#define GROUP L"{B1234567-0000-4000-8000-000000000003}"
#define KEY L"C:\\Windows\\Installer\\wxe-test-payload.txt"
#define TABLE L"C:\\Windows\\Installer\\wxe-components.tsv"
static const Unit rows[] =
    L"\uFEFF" PRODUCT L"\t" COMPONENT L"\t" KEY L"\t" GROUP L"\ttest\t\u00c4pp\r"
                                                            L"\n" PRODUCT L"\t" GROUP L"\t" KEY L"\t\t\t";
#define UPGRADE L"{B1234567-0000-4000-8000-000000000004}"
#define OTHER L"{B1234567-0000-4000-8000-000000000005}"
#define THIRD L"{B1234567-0000-4000-8000-000000000006}"
#define RECORD(component) L"\t" component L"\t" KEY L"\t\t\t\t"
static const Unit related[] =
    L"\uFEFF" PRODUCT RECORD(COMPONENT) UPGRADE L"\n"
    PRODUCT RECORD(GROUP) UPGRADE L"\n"
    OTHER RECORD(GROUP) COMPONENT L"\n"
    THIRD RECORD(COMPONENT) UPGRADE;
static const Unit bad_upgrade[] = L"\uFEFF" PRODUCT RECORD(COMPONENT) L"invalid";
static const Unit conflict[] =
    L"\uFEFF" PRODUCT RECORD(COMPONENT) UPGRADE L"\n"
    PRODUCT RECORD(GROUP) COMPONENT;
static const Unit payload[] = L"Installed by the anyOS PE fixture";
static int same(const Unit *x, const Unit *y) {
    while (*x && *x == *y) {
        x++;
        y++;
    }
    return *x == *y;
}
static void create(const Unit *path, const void *data, unsigned bytes) {
    uintptr_t f = CreateFileW(path, 0x40000000u, 0, NULL, 1, 0, 0); // CREATE_NEW
    unsigned n;
    if (f == UINTPTR_MAX || !WriteFile(f, data, bytes, &n, NULL) || n != bytes || !CloseHandle(f))
        ExitProcess(90);
}

typedef int (__stdcall *InstallHandler)(void *, unsigned, const Unit *);
static int __stdcall on_message(void *context, unsigned type, const Unit *message) {
    (void)context; (void)type; (void)message;
    return 0;
}

#define PATCH_TABLE L"C:\\Windows\\Installer\\wxe-patches.tsv"
#define PACKAGE L"C:\\Windows\\Installer\\\u00c4.msp"
#define PROPERTY L"LocalPackage"
static void check_patches(uintptr_t dll) {
    static const Unit entry[] = L"\uFEFF" PRODUCT L"\t" PACKAGE;
    static const Unit duplicate[] =
        L"\uFEFF" PRODUCT L"\t" PACKAGE L"\r\n" PRODUCT L"\t" PACKAGE;
    static const Unit invalid[] = L"\uFEFF" PRODUCT L"\t..\\bad.msp";
    unsigned (__stdcall *lookup)(const Unit *, const Unit *, Unit *, unsigned *) =
        GetProcAddress(dll, (const char *)179);
    Unit out[64];
    out[0] = 1234;
    unsigned n = 64;
    if (!lookup || lookup != GetProcAddress(dll, "MsiGetPatchInfoW") ||
        lookup(NULL, PROPERTY, NULL, NULL) != 87 || lookup(L"invalid", PROPERTY, out, &n) != 87 ||
        lookup(PRODUCT, NULL, out, &n) != 87 || lookup(PRODUCT, PROPERTY, out, NULL) != 87 ||
        lookup(PRODUCT, L"", NULL, NULL) != 1608 ||
        lookup(PRODUCT, PROPERTY, out, &n) != 1605 || n != 64 || out[0] != 1234)
        ExitProcess(107);
    create(PATCH_TABLE, entry, sizeof entry - 2);
    if (lookup(OTHER, PROPERTY, out, &n) != 1605 || lookup(PRODUCT, L"ProductCode", out, &n) != 1608 ||
        lookup(PRODUCT, PROPERTY, NULL, NULL) ||
        lookup(PRODUCT, PROPERTY, NULL, &n) || n != sizeof(PACKAGE) / 2 - 1 ||
        lookup(PRODUCT, PROPERTY, out, &n) != 234 || n != sizeof(PACKAGE) / 2 - 1)
        ExitProcess(108);
    n++;
    if (lookup(PRODUCT, PROPERTY, out, &n) || !same(out, PACKAGE) ||
        n != sizeof(PACKAGE) / 2 - 1 || !DeleteFileW(PATCH_TABLE))
        ExitProcess(109);
    create(PATCH_TABLE, duplicate, sizeof duplicate - 2);
    if (lookup(PRODUCT, PROPERTY, NULL, NULL) != 1610 || !DeleteFileW(PATCH_TABLE))
        ExitProcess(110);
    create(PATCH_TABLE, invalid, sizeof invalid - 2);
    if (lookup(PRODUCT, PROPERTY, NULL, NULL) != 1610 || !DeleteFileW(PATCH_TABLE))
        ExitProcess(111);
}

void test_msi(void) {
    uintptr_t dll = LoadLibraryA("msi.dll");
    if (!dll)
        ExitProcess(91);
    InstallHandler (__stdcall *subscribe)(InstallHandler, unsigned, void *) =
        GetProcAddress(dll, (const char *)137);
    if (!subscribe || subscribe != GetProcAddress(dll, "MsiSetExternalUIW") ||
        subscribe(on_message, 1, &dll) || subscribe(on_message, 2, NULL) != on_message ||
        subscribe(NULL, 0, NULL) != on_message || subscribe(NULL, 0, NULL))
        ExitProcess(89);
    unsigned (__stdcall *products)(unsigned, Unit *) = GetProcAddress(dll, (const char *)45);
    unsigned (__stdcall *qualifiers)(const Unit *, unsigned, Unit *, unsigned *, Unit *, unsigned *) =
        GetProcAddress(dll, (const char *)39);
    int (__stdcall *component)(const Unit *, const Unit *, Unit *, unsigned *) =
        GetProcAddress(dll, (const char *)173);
    unsigned (__stdcall *provide)(const Unit *, const Unit *, int, const Unit *, unsigned, unsigned, Unit *,
                        unsigned *) = GetProcAddress(dll, (const char *)203);
    if (!products || !qualifiers || !component || !provide ||
        products != GetProcAddress(dll, "MsiEnumProductsW") ||
        qualifiers != GetProcAddress(dll, "MsiEnumComponentQualifiersW") ||
        component != GetProcAddress(dll, "MsiGetComponentPathW") ||
        provide != GetProcAddress(dll, "MsiProvideQualifiedComponentExW") ||
        GetProcAddress(dll, (const char *)40))
        ExitProcess(92);
    Unit text[64], data[8];
    unsigned (__stdcall *find)(const Unit *, unsigned, unsigned, Unit *) =
        GetProcAddress(dll, (const char *)205);
    if (!find || find != GetProcAddress(dll, "MsiEnumRelatedProductsW") ||
        find(UPGRADE, 0, 0, text) != 259 || find(UPGRADE, 1, 0, text) != 87 ||
        find(NULL, 0, 0, text) != 87 || find(L"invalid", 0, 0, text) != 87 ||
        find(UPGRADE, 0, 0, NULL) != 87)
        ExitProcess(101);
    unsigned n = 64, m = 8;
    unsigned (__stdcall *clients)(const Unit *, unsigned, Unit *) = GetProcAddress(dll, (const char *)37);
    unsigned (__stdcall *product_code)(const Unit *, Unit *) = GetProcAddress(dll, (const char *)66);
    if (!product_code || product_code != GetProcAddress(dll, "MsiGetProductCodeW") ||
        product_code(COMPONENT, text) != 1607)
        ExitProcess(86);
    if (!clients || clients != GetProcAddress(dll, "MsiEnumClientsW") ||
        clients(COMPONENT, 0, text) != 1607 || clients(NULL, 0, text) != 87 ||
        clients(COMPONENT, 0, NULL) != 87)
        ExitProcess(87);
    if (products(0, text) != 259 || products(0, NULL) != 87 ||
        component(PRODUCT, COMPONENT, text, &n) != -1 ||
        component(PRODUCT, L"invalid", text, &n) != -2 ||
        qualifiers(GROUP, 0, text, &n, NULL, NULL) != 1607 ||
        provide(GROUP, L"test", -1, PRODUCT, 0, 0, text, &n) != 1607)
        ExitProcess(93);
    check_patches(dll);
    create(KEY, payload, sizeof payload);
    create(TABLE, rows, sizeof rows - 2);
    if (clients(COMPONENT, 0, text) || !same(text, PRODUCT) ||
        clients(COMPONENT, 1, text) != 259 || clients(PRODUCT, 0, text) != 1607 ||
        product_code(GROUP, text) || !same(text, PRODUCT))
        ExitProcess(88);
    if (find(GROUP, 0, 0, text) != 259 || find(PRODUCT, 0, 0, text) != 259)
        ExitProcess(102);
    if (products(0, text) || !same(text, PRODUCT) || products(1, text) != 259)
        ExitProcess(94);
    n = 4;
    if (qualifiers(GROUP, 0, text, &n, data, &m) != 234 || n != 4 || m != 3 ||
        qualifiers(GROUP, 1, text, &n, NULL, NULL) != 259)
        ExitProcess(95);
    n = 5;
    m = 4;
    if (qualifiers(GROUP, 0, text, &n, data, &m) || !same(text, L"test") ||
        !same(data, L"\u00c4pp") || n != 4 || m != 3)
        ExitProcess(96);
    n = 1;
    if (component(PRODUCT, COMPONENT, text, &n) != -3 || n != sizeof(KEY) / 2 - 1 ||
        component(PRODUCT, COMPONENT, NULL, &n) != 3 || n != sizeof(KEY) / 2 - 1)
        ExitProcess(97);
    n++;
    if (component(PRODUCT, COMPONENT, text, &n) != 3 || !same(text, KEY) ||
        provide(GROUP, L"missing", -1, NULL, 0, 0, text, &n) != 1611 ||
        provide(GROUP, L"test", -1, NULL, 0, 0, text, &n) != 234)
        ExitProcess(98);
    n++;
    if (provide(GROUP, L"test", -1, PRODUCT, 0, 0, text, &n) || !same(text, KEY) ||
        provide(GROUP, L"test", 0, NULL, 0, 0, NULL, NULL) != 50 || !DeleteFileW(KEY) ||
        component(PRODUCT, COMPONENT, NULL, NULL) != 2 ||
        provide(GROUP, L"test", -1, NULL, 0, 0, NULL, NULL) != 2 ||
        provide(GROUP, L"test", -2, NULL, 0, 0, NULL, NULL) || !DeleteFileW(TABLE))
        ExitProcess(99);
    create(TABLE, rows, 5);
    if (products(0, text) != 1610 || !DeleteFileW(TABLE) || products(0, text) != 259)
        ExitProcess(100);
    create(TABLE, related, sizeof related - 2);
    text[39] = 1234;
    if (find(L"{b1234567-0000-4000-8000-000000000004}", 0, 0, text) ||
        !same(text, PRODUCT) || find(UPGRADE, 0, 1, text) || !same(text, THIRD) ||
        find(UPGRADE, 0, 2, text) != 259 || !same(text, THIRD) || text[39] != 1234 ||
        find(COMPONENT, 0, 0, text) || !same(text, OTHER) || !DeleteFileW(TABLE))
        ExitProcess(103);
    create(TABLE, bad_upgrade, sizeof bad_upgrade - 2);
    if (find(UPGRADE, 0, 0, text) != 1610 || !DeleteFileW(TABLE)) ExitProcess(104);
    create(TABLE, conflict, sizeof conflict - 2);
    if (find(UPGRADE, 0, 0, text) != 1610 || !DeleteFileW(TABLE)) ExitProcess(105);
}

#ifdef WXE_MSI_STANDALONE
IMPORT unsigned MsiGetPatchInfoW(const Unit *, const Unit *, Unit *, unsigned *);
IMPORT unsigned MsiEnumRelatedProductsW(const Unit *, unsigned, unsigned, Unit *);
void mainCRTStartup(void) {
    Unit code[39];
    if (MsiEnumRelatedProductsW(UPGRADE, 0, 0, code) != 259) ExitProcess(106);
    if (MsiGetPatchInfoW(PRODUCT, PROPERTY, NULL, NULL) != 1605) ExitProcess(112);
    test_msi();
    ExitProcess(0);
}
#endif
