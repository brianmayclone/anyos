// Exercise a delay-loaded ws2_32.dll in the Win64 PE fixture.
#include <stdint.h>
#include <stddef.h>

#define IMPORT __declspec(dllimport)
typedef uint16_t Unit;
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
IMPORT uintptr_t LoadLibraryA(const char *);
IMPORT void *GetProcAddress(uintptr_t, const char *);

struct Info {
    int flags, family, type, protocol;
    size_t len;
    Unit *canon;
    uint8_t *addr;
    struct Info *next;
};

static int same(const Unit *a, const Unit *b) {
    if (!a || !b)
        return 0;
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return *a == *b;
}

#include "windows_addrinfo.h"
struct HostEntry {
    char *name, **aliases;
    int16_t type, length;
    uint8_t **addresses;
};
IMPORT uintptr_t CreateThread(void *, size_t, unsigned (*)(void *), void *, unsigned, unsigned *);
IMPORT unsigned WaitForSingleObject(uintptr_t, unsigned);
IMPORT int GetExitCodeThread(uintptr_t, unsigned *);
IMPORT int CloseHandle(uintptr_t);
static struct HostEntry *(*legacy_lookup)(const char *);

static char *(*legacy_text)(uint32_t);
static unsigned lookup_thread(void *other) {
    char *text = legacy_text(0xffffffff);
    for (unsigned i = 0; i < sizeof "255.255.255.255"; ++i)
        if (!text || text[i] != "255.255.255.255"[i]) return 1;
    struct HostEntry *own = legacy_lookup("192.0.2.45");
    return !own || own == other || own->addresses[0][3] != 45;
}

static void test_host_entry(uintptr_t dll) {
    uintptr_t legacy = LoadLibraryA("wsock32.dll");
    legacy_text = GetProcAddress(dll, "inet_ntoa");
    if (!legacy_text || legacy_text != GetProcAddress(dll, (const char *)12) ||
        legacy_text != GetProcAddress(legacy, "inet_ntoa"))
        ExitProcess(2954);
    char *text = legacy_text(0x2d0200c0);
    legacy_lookup = GetProcAddress(dll, "gethostbyname");
    if (!legacy_lookup || legacy_lookup != GetProcAddress(dll, (const char *)52) ||
        legacy_lookup != GetProcAddress(legacy, "gethostbyname"))
        ExitProcess(2951);
    struct HostEntry *entry = legacy_lookup("localhost");
    if (!entry || !entry->aliases || entry->aliases[0] || !entry->name ||
        entry->name[0] != 'l' || entry->name[9] || entry->type != 2 || entry->length != 4 ||
        !entry->addresses || !entry->addresses[0] || entry->addresses[1] ||
        entry->addresses[0][0] != 127 || entry->addresses[0][3] != 1)
        ExitProcess(2952);
    unsigned id, code;
    uintptr_t thread = CreateThread(NULL, 0, lookup_thread, entry, 0, &id);
    if (!thread || WaitForSingleObject(thread, 5000) ||
        !GetExitCodeThread(thread, &code) || code || !CloseHandle(thread) ||
        entry->addresses[0][3] != 1 || legacy_lookup("::1"))
        ExitProcess(2953);
    for (unsigned i = 0; i < sizeof "192.0.2.45"; ++i)
        if (!text || text[i] != "192.0.2.45"[i]) ExitProcess(2955);
}

static void test_wsa_events(uintptr_t dll, int (*error)(void)) {
    uintptr_t (*create)(void) = GetProcAddress(dll, "WSACreateEvent");
    int (*set)(uintptr_t) = GetProcAddress(dll, "WSASetEvent");
    int (*reset)(uintptr_t) = GetProcAddress(dll, "WSAResetEvent");
    int (*close)(uintptr_t) = GetProcAddress(dll, "WSACloseEvent");
    unsigned (*wait)(unsigned, const uintptr_t *, int, unsigned, int) =
        GetProcAddress(dll, "WSAWaitForMultipleEvents");
    if (!create || !set || !reset || !close || !wait)
        ExitProcess(2956);
    uintptr_t events[2] = {create(), create()};
    if (!events[0] || !events[1] || events[0] == events[1] ||
        wait(2, events, 0, 0, 0) != 258 || !set(events[1]) ||
        wait(2, events, 0, 0, 0) != 1 || wait(2, events, 0, 0, 0) != 1 ||
        wait(2, events, 1, 0, 0) != 258 || !set(events[0]) ||
        wait(2, events, 1, 0, 0) || !reset(events[1]) ||
        wait(1, events + 1, 0, 0, 0) != 258 || wait(1, events, 0, 0, 0))
        ExitProcess(2957);
    if (wait(65, events, 0, 0, 0) != UINT32_MAX || error() != 10022 ||
        wait(1, NULL, 0, 0, 0) != UINT32_MAX || error() != 10022 ||
        !close(events[0]) || !close(events[1]) || set(events[0]))
        ExitProcess(2958);
}

static void test_numeric_addresses(uintptr_t dll, int (*error)(void)) {
    int (*pton)(int, const char *, uint8_t *) = GetProcAddress(dll, "inet_pton");
    const char *(*ntop)(int, const uint8_t *, char *, size_t) = GetProcAddress(dll, "inet_ntop");
    uint8_t addr[17];
    char text[46];
    addr[4] = addr[16] = 77;
    text[0] = 123;
    if (!pton || !ntop || pton(2, "192.0.2.45", addr) != 1 || addr[0] != 192 ||
        addr[1] || addr[2] != 2 || addr[3] != 45 || addr[4] != 77 ||
        pton(2, "10.0.2.999", addr) || addr[0] != 192 || pton(2, "localhost", addr) ||
        ntop(2, addr, text, 10) || text[0] != 123 || ntop(2, addr, text, 11) != text)
        ExitProcess(2959);
    for (unsigned i = 0; i < sizeof "192.0.2.45"; ++i)
        if (text[i] != "192.0.2.45"[i]) ExitProcess(2960);
    if (pton(23, "2001:0db8::1", addr) != 1 || addr[0] != 32 || addr[1] != 1 ||
        addr[15] != 1 || addr[16] != 77 || pton(23, "::1::2", addr) ||
        ntop(23, addr, text, sizeof text) != text || pton(99, "::1", addr) != -1 ||
        error() != 10047)
        ExitProcess(2961);
    for (unsigned i = 0; i < sizeof "2001:db8::1"; ++i)
        if (text[i] != "2001:db8::1"[i]) ExitProcess(2962);
}

void test_winsock(void) {
    uintptr_t dll = LoadLibraryA("WS2_32.dll");
    if (!dll)
        ExitProcess(70);
    int (*start)(uint16_t, void *) = GetProcAddress(dll, (const char *)115);
    int (*stop)(void) = GetProcAddress(dll, (const char *)116);
    int (*error)(void) = GetProcAddress(dll, "WSAGetLastError");
    int (*lookup)(const Unit *, const Unit *, const struct Info *, struct Info **) =
        GetProcAddress(dll, "GetAddrInfoW");
    void (*release)(struct Info *) = GetProcAddress(dll, "FreeAddrInfoW");
    const Unit *(*ntop)(int, const uint8_t *, Unit *, size_t) = GetProcAddress(dll, "InetNtopW");
    if (!start || !stop || !lookup || !release || !ntop || !error ||
        start != GetProcAddress(dll, "WSAStartup") || stop != GetProcAddress(dll, "WSACleanup") ||
        GetProcAddress(dll, (const char *)113))
        ExitProcess(71);
    test_numeric_addresses(dll, error);
    Unit text[48];
    uint8_t v4[4] = {192, 0, 2, 45};
    text[0] = 123;
    if (ntop(2, v4, text, 10) || error() != 87 || text[0] != 123 || ntop(99, v4, text, 48) ||
        error() != 10047 || ntop(2, v4, text, 11) != text || !same(text, L"192.0.2.45"))
        ExitProcess(72);
    struct Info *list = NULL;
    uint16_t data[205];
    data[204] = 123;
    if (stop() != -1 || error() != 10093 || start(0, data) != 10092 ||
        start(0x202, NULL) != 10014 || lookup(L"localhost", NULL, NULL, &list) != 10093 ||
        start(0x201, data) || data[0] != 0x101 || data[1] != 0x202 || start(0x202, data) ||
        data[0] != 0x202 || data[204] != 123 || stop())
        ExitProcess(73);
    test_wsa_events(dll, error);
    test_host_entry(dll);
    test_ansi_lookup(dll);
    static struct Info hints = {.flags = 4, .family = 23, .type = 1};
    if (lookup(L"2001:0db8:0:1:0:0:0:9", L"https", &hints, &list) || !list || list->next ||
        list->family != 23 || list->protocol != 6 || list->len != 28 || list->addr[2] != 1 ||
        list->addr[3] != 187 || !same(ntop(23, list->addr + 8, text, 48), L"2001:db8:0:1::9"))
        ExitProcess(74);
    release(list);
    if (lookup(L"::ffff:192.0.2.45", NULL, &hints, &list) || !list ||
        !same(ntop(23, list->addr + 8, text, 48), L"::ffff:192.0.2.45"))
        ExitProcess(75);
    release(list);
    if (lookup(L"1::2::3", NULL, &hints, &list) != 11001 || list ||
        lookup(L"localhost", NULL, &hints, &list) != 11001 || list ||
        lookup(L"::1", L"65536", &hints, &list) != 10109 || list)
        ExitProcess(76);
    hints.flags = 2;
    hints.family = 0;
    if (lookup(L"localhost", L"8080", &hints, &list) || !list || !list->next || list->family != 2 ||
        list->next->family != 23 || !same(list->canon, L"localhost") || list->len != 16 ||
        list->addr[2] != 31 || list->addr[3] != 144 ||
        !same(ntop(2, list->addr + 4, text, 48), L"127.0.0.1") ||
        !same(ntop(23, list->next->addr + 8, text, 48), L"::1"))
        ExitProcess(77);
    release(list);
    // A fully qualified hostname exercises the native anyOS hosts table.
    hints.family = 2;
    int code = lookup(L"localhost.", NULL, &hints, &list);
    if (code)
        ExitProcess(78);
    if (!list || !same(ntop(2, list->addr + 4, text, 48), L"127.0.0.1"))
        ExitProcess(78);
    release(list);
    if (stop() || stop() != -1 || error() != 10093)
        ExitProcess(79);
}
