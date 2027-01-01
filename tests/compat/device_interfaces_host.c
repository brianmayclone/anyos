// SPDX-License-Identifier: MIT
// The search for graphics cards through SetupAPI and the configuration manager,
// with a registry of two cards: the first has a running driver, the second has not.
//     cc -fshort-wchar tests/compat/device_interfaces_host.c -o TEST && ./TEST
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
#define __stdcall
#define WIN(name, bytes)
#define HIVE(n) n
enum { INF_PATH = 260 };
static u32 last;
static int inf_fail(u32 error) { last = error; return 0; }
static const struct { u8 id[16]; } setup_classes[1];
static int MultiByteToWideChar(u32 a, u32 b, const char *in, int n, u16 *out, int room) {
    int i = 0;
    (void)a; (void)b; (void)n;
    do { if (i == room) return 0; out[i] = (u8)in[i]; } while (in[i++]);
    return i;
}
static int WideCharToMultiByte(u32 a, u32 b, const u16 *in, int n, char *out, int room, const char *c, int *d) {
    (void)a; (void)b; (void)c; (void)d;
    for (int i = 0; out && i < n && i < room; ++i) out[i] = (char)in[i];
    return n;
}

// ---- the registry: every key has its path, every value the path of its key
#define RUNS L"SYSTEM\\CurrentControlSet\\Enum\\PCI\\VEN_10DE&DEV_2B85&SUBSYS_12345678&REV_A1"
#define IDLE L"SYSTEM\\CurrentControlSet\\Enum\\PCI\\VEN_8086&DEV_46A6&SUBSYS_00000000&REV_0C"
#define CLASS L"SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}\\0000"
static const u16 *const keys[] = {L"", L"SYSTEM\\CurrentControlSet\\Enum\\PCI", RUNS, RUNS L"\\4&1&0&0000", IDLE, IDLE L"\\4&0&0&0010", CLASS};
static const struct { u32 key; const u16 *name; u32 kind; const void *data; u32 bytes; } values[] = {
#define TEXT(key, name, text) {key, name, 1, text, sizeof text}
    TEXT(3, L"Driver", L"{4d36e968-e325-11ce-bfc1-08002be10318}\\0000"), TEXT(3, L"DeviceDesc", L"Card"),
    {3, L"HardwareID", 7, L"one\0two\0", 18}, {3, L"BusNumber", 4, "\1\0\0", 4},
    TEXT(5, L"DeviceDesc", L"Video Controller"), TEXT(6, L"DriverVersion", L"32.0.15.1"),
};
static int text_is(const u16 *a, const u16 *b, u32 n) { return !memcmp(a, b, n * 2); }
static u32 letters(const u16 *s) { u32 n = 0; while (s[n]) ++n; return n; }
static u32 open_keys;
long RegCloseKey(uintptr_t key) { (void)key; --open_keys; return 0; }
long RegOpenKeyExW(uintptr_t parent, const u16 *path, u32 a, u32 b, uintptr_t *out) {
    u16 full[512];
    u32 n = parent < 0x80000000u ? letters(keys[parent - 1]) : 0;
    (void)a; (void)b;
    if (n) memcpy(full, keys[parent - 1], n * 2), full[n++] = '\\';
    memcpy(full + n, path, (letters(path) + 1) * 2);
    for (u32 i = 1; i < sizeof keys / sizeof *keys; ++i)
        if (letters(keys[i]) == letters(full) && text_is(keys[i], full, letters(full))) return *out = i + 1, ++open_keys, 0;
    return 2;
}
long RegEnumKeyExW(uintptr_t key, u32 index, u16 *name, u32 *size, u32 *a, u16 *b, u32 *c, void *d) {
    const u16 *path = keys[key - 1];
    u32 n = letters(path);
    (void)a; (void)b; (void)c; (void)d;
    for (u32 i = 1; i < sizeof keys / sizeof *keys; ++i) {
        const u16 *rest = keys[i] + n + 1;
        if (letters(keys[i]) <= n || !text_is(keys[i], path, n) || keys[i][n] != '\\') continue;
        u32 m = letters(rest), deeper = 0;
        for (u32 k = 0; k < m; ++k) deeper |= rest[k] == '\\';
        if (deeper || index--) continue;
        if (m >= *size) return 234;
        memcpy(name, rest, (m + 1) * 2);
        *size = m;
        return 0;
    }
    return 259;
}
long RegQueryValueExW(uintptr_t key, const u16 *name, u32 *a, u32 *kind, void *out, u32 *size) {
    (void)a;
    for (u32 i = 0; i < sizeof values / sizeof *values; ++i) {
        if (values[i].key != key - 1 || letters(values[i].name) != letters(name) || !text_is(values[i].name, name, letters(name))) continue;
        u32 room = *size;
        if (kind) *kind = values[i].kind;
        *size = values[i].bytes;
        if (out && room < *size) return 234;
        if (out) memcpy(out, values[i].data, *size);
        return 0;
    }
    return 2;
}
long RegSetValueExW(uintptr_t key, const u16 *name, u32 a, u32 b, const void *c, u32 d) {
    (void)key; (void)name; (void)a; (void)b; (void)c; (void)d;
    return 5;
}
#include "../../libs/libwxecore/win32/device_nodes.h"
#include "../../libs/libwxecore/win32/device_sets.h"
#include "../../libs/libwxecore/win32/device_interfaces.h"

#define CHECK(x) do { if (!(x)) { printf("line %d: %s, error %#x\n", __LINE__, #x, last); return 1; } } while (0)
#define PATH L"\\\\?\\PCI#VEN_10DE&DEV_2B85&SUBSYS_12345678&REV_A1#4&1&0&0000#{1ca05180-a699-450a-9a0c-de4fbe3ddd89}"

int main(void) {
    const ClassId *arrival = &interface_classes[0].id, other = {1, 2, 3, {4}};
    struct { u32 size; union { u16 wide[300]; char narrow[300]; } path; } detail;
    InterfaceInfo one = {.size = sizeof one};
    DeviceInfo card = {.size = sizeof card};
    u32 size, type, n = sizeof PATH / 2;
    u16 list[600];

    // The way of a driver for programs: only the card with a running driver is there.
    uintptr_t set = SetupDiGetClassDevsW(arrival, NULL, 0, 2 | 16);
    CHECK(set != UINTPTR_MAX && SetupDiEnumDeviceInterfaces(set, NULL, arrival, 0, &one) && one.flags == 1);
    CHECK(!SetupDiGetDeviceInterfaceDetailW(set, &one, NULL, 0, &size, NULL) && last == E_SMALL && size == 4 + n * 2);
    detail.size = 8;
    CHECK(SetupDiGetDeviceInterfaceDetailW(set, &one, &detail, size, NULL, &card) && !memcmp(detail.path.wide, PATH, n * 2));
    CHECK(card.node == NODE_FIRST && !memcmp(&card.class, &display_class, 16));
    CHECK(!SetupDiGetDeviceInterfaceDetailW(set, &one, &detail, size - 1, NULL, NULL) && last == E_SMALL);
    CHECK(!SetupDiGetDeviceInterfaceDetailA(set, &one, NULL, 0, &size, &card) && last == E_SMALL && size == 4 + n);
    CHECK(SetupDiGetDeviceInterfaceDetailA(set, &one, &detail, size, NULL, NULL));
    for (u32 i = 0; i < n; ++i) CHECK(detail.path.narrow[i] == (char)PATH[i]);
    detail.size = 4;
    CHECK(!SetupDiGetDeviceInterfaceDetailA(set, &one, &detail, sizeof detail, NULL, NULL) && last == E_PARAM);
    CHECK(!SetupDiEnumDeviceInterfaces(set, NULL, arrival, 1, &one) && last == E_END);
    CHECK(SetupDiEnumDeviceInterfaces(set, &card, arrival, 0, &one));
    CHECK(!SetupDiEnumDeviceInterfaces(set, NULL, &interface_classes[1].id, 0, &one) && last == E_END);
    PropertyKey instance = {of_instance, 256}, text = {of_device, 2}, ids = {of_device, 3}, bus = {of_device, 23};
    PropertyKey version = {of_driver, 3}, none = {of_device, 200};
    CHECK(SetupDiGetDeviceInterfacePropertyW(set, &one, &instance, &type, list, sizeof list, &size, 0) && type == PROP_TEXT);
    CHECK(node_find(list) == NODE_FIRST);
    CHECK(SetupDiDestroyDeviceInfoList(set));

    // Both cards are devices, and a class of devices has no interfaces.
    set = SetupDiGetClassDevsW(&display_class, NULL, 0, 2);
    CHECK(SetupDiEnumDeviceInfo(set, 1, &card) && !SetupDiEnumDeviceInterfaces(set, NULL, arrival, 0, &one) && last == E_END);
    CHECK(SetupDiEnumDeviceInfo(set, 0, &card));
    CHECK(SetupDiGetDevicePropertyW(set, &card, &text, &type, list, sizeof list, &size, 0) && type == PROP_TEXT && size == 10);
    CHECK(SetupDiGetDevicePropertyW(set, &card, &ids, &type, list, sizeof list, NULL, 0) && type == PROP_LIST);
    CHECK(SetupDiGetDevicePropertyW(set, &card, &bus, &type, list, sizeof list, NULL, 0) && type == PROP_NUMBER && *list == 1);
    CHECK(SetupDiGetDevicePropertyW(set, &card, &version, &type, list, sizeof list, NULL, 0) && list[0] == '3');
    CHECK(!SetupDiGetDevicePropertyW(set, &card, &version, &type, NULL, 0, &size, 0) && last == E_SMALL && size == 20);
    CHECK(!SetupDiGetDevicePropertyW(set, &card, &none, &type, list, sizeof list, NULL, 0) && last == 1168);
    CHECK(SetupDiDestroyDeviceInfoList(set));
    set = SetupDiGetClassDevsW(&other, NULL, 0, 16);
    CHECK(set != UINTPTR_MAX && !SetupDiEnumDeviceInterfaces(set, NULL, &other, 0, &one) && last == E_END);
    CHECK(SetupDiOpenDeviceInterfaceW(set, PATH, 0, &one) && one.node == NODE_FIRST);
    CHECK(!SetupDiOpenDeviceInterfaceW(set, L"\\\\?\\PCI#none", 0, &one) && last == E_NO_INTERFACE);
    CHECK(SetupDiDestroyDeviceInfoList(set));

    // The same through the configuration manager
    CHECK(!CM_Get_Device_Interface_List_SizeW(&size, arrival, NULL, 0) && size == n + 1);
    CHECK(!CM_Get_Device_Interface_ListW(arrival, NULL, list, size, 0) && !memcmp(list, PATH, n * 2) && !list[n]);
    CHECK(CM_Get_Device_Interface_ListW(arrival, NULL, list, size - 1, 0) == CR_SMALL);
    CHECK(!CM_Get_Device_Interface_List_SizeW(&size, &other, NULL, 0) && size == 1);
    size = 0;
    CHECK(CM_Get_Device_Interface_PropertyW(PATH, &instance, &type, NULL, &size, 0) == CR_SMALL && size > 2);
    CHECK(!CM_Get_Device_Interface_PropertyW(PATH, &instance, &type, list, &size, 0) && node_find(list) == NODE_FIRST);
    CHECK(CM_Get_Device_Interface_PropertyW(L"none", &instance, &type, list, &size, 0) == CR_NO_INTERFACE);
    size = sizeof list;
    CHECK(CM_Get_DevNode_PropertyW(NODE_FIRST, &none, &type, list, &size, 0) == CR_NO_VALUE && !size && !type);
    CHECK(!open_keys);
    puts("device interfaces: ok");
    return 0;
}
