// Disposable Windows PE fixture. Never replace an existing Installer catalog.
#include <stddef.h>
#include <stdint.h>
typedef uint16_t Unit;
#define IMPORT __declspec(dllimport)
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

typedef int (*InstallHandler)(void *, unsigned, const Unit *);
static int on_message(void *context, unsigned type, const Unit *message) {
    (void)context; (void)type; (void)message;
    return 0;
}

void test_msi(void) {
    uintptr_t dll = LoadLibraryA("msi.dll");
    if (!dll)
        ExitProcess(91);
    InstallHandler (*subscribe)(InstallHandler, unsigned, void *) =
        GetProcAddress(dll, (const char *)137);
    if (!subscribe || subscribe != GetProcAddress(dll, "MsiSetExternalUIW") ||
        subscribe(on_message, 1, &dll) || subscribe(on_message, 2, NULL) != on_message ||
        subscribe(NULL, 0, NULL) != on_message || subscribe(NULL, 0, NULL))
        ExitProcess(89);
    unsigned (*products)(unsigned, Unit *) = GetProcAddress(dll, (const char *)45);
    unsigned (*qualifiers)(const Unit *, unsigned, Unit *, unsigned *, Unit *, unsigned *) =
        GetProcAddress(dll, (const char *)39);
    int (*component)(const Unit *, const Unit *, Unit *, unsigned *) =
        GetProcAddress(dll, (const char *)173);
    unsigned (*provide)(const Unit *, const Unit *, int, const Unit *, unsigned, unsigned, Unit *,
                        unsigned *) = GetProcAddress(dll, (const char *)203);
    if (!products || !qualifiers || !component || !provide ||
        products != GetProcAddress(dll, "MsiEnumProductsW") ||
        qualifiers != GetProcAddress(dll, "MsiEnumComponentQualifiersW") ||
        component != GetProcAddress(dll, "MsiGetComponentPathW") ||
        provide != GetProcAddress(dll, "MsiProvideQualifiedComponentExW") ||
        GetProcAddress(dll, (const char *)40))
        ExitProcess(92);
    Unit text[64], data[8];
    unsigned n = 64, m = 8;
    unsigned (*clients)(const Unit *, unsigned, Unit *) = GetProcAddress(dll, (const char *)37);
    unsigned (*product_code)(const Unit *, Unit *) = GetProcAddress(dll, (const char *)66);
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
    create(KEY, payload, sizeof payload);
    create(TABLE, rows, sizeof rows - 2);
    if (clients(COMPONENT, 0, text) || !same(text, PRODUCT) ||
        clients(COMPONENT, 1, text) != 259 || clients(PRODUCT, 0, text) != 1607 ||
        product_code(GROUP, text) || !same(text, PRODUCT))
        ExitProcess(88);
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
}
