// SPDX-License-Identifier: MIT
// SetupAPI device information sets. anyOS does not publish its devices as
// Plug and Play interfaces, so every set is valid and empty, as on a Windows
// machine without a device of the requested class.
#include <stddef.h>
#include <stdint.h>
typedef uint16_t Unit;
typedef unsigned U;
typedef uintptr_t Handle;
#define EXPORT __declspec(dllexport)
#define IMPORT __declspec(dllimport)
IMPORT void SetLastError(U);
IMPORT Handle GetProcessHeap(void);
IMPORT void *HeapAlloc(Handle, U, size_t);
IMPORT int HeapFree(Handle, U, void *);

enum { INVALID_HANDLE = 6, INVALID_PARAMETER = 87, NO_MORE_ITEMS = 259, NO_SUCH_DEVINST = 0xe000020b };
enum { DIGCF_ALLCLASSES = 4, SET_MAGIC = 0x53444957 };
typedef struct { U magic; } Set;

static int fail(U error) {
    SetLastError(error);
    return 0;
}
static int valid(const Set *set) {
    return set && set != (const Set *)-1 && set->magic == SET_MAGIC;
}
static int nothing(const Set *set, U error) { return fail(valid(set) ? error : INVALID_HANDLE); }

EXPORT Set *SetupDiCreateDeviceInfoList(const void *class, Handle parent) {
    (void)class, (void)parent;
    Set *set = HeapAlloc(GetProcessHeap(), 0, sizeof *set);
    if (!set) {
        SetLastError(14);
        return (Set *)-1;
    }
    set->magic = SET_MAGIC;
    return set;
}
EXPORT Set *SetupDiGetClassDevsW(const void *class, const Unit *enumerator, Handle parent, U flags) {
    if (!class && !(flags & DIGCF_ALLCLASSES)) {
        SetLastError(INVALID_PARAMETER);
        return (Set *)-1;
    }
    (void)enumerator;
    return SetupDiCreateDeviceInfoList(class, parent);
}
EXPORT int SetupDiDestroyDeviceInfoList(Set *set) {
    if (!valid(set)) return fail(INVALID_HANDLE);
    set->magic = 0;
    return HeapFree(GetProcessHeap(), 0, set);
}
EXPORT int SetupDiEnumDeviceInfo(Set *set, U index, void *out) {
    (void)index, (void)out;
    return nothing(set, NO_MORE_ITEMS);
}
EXPORT int SetupDiEnumDeviceInterfaces(Set *set, void *device, const void *class, U index, void *out) {
    (void)device, (void)class, (void)index, (void)out;
    return nothing(set, NO_MORE_ITEMS);
}
EXPORT int SetupDiGetDeviceInterfaceDetailW(Set *set, void *interface, void *out, U size, U *needed, void *device) {
    (void)interface, (void)out, (void)size, (void)device;
    if (needed) *needed = 0;
    return nothing(set, INVALID_PARAMETER);
}
EXPORT int SetupDiGetDeviceInterfaceDetailA(Set *set, void *interface, void *out, U size, U *needed, void *device) {
    return SetupDiGetDeviceInterfaceDetailW(set, interface, out, size, needed, device); // no interface has a path yet
}
EXPORT int SetupDiGetDevicePropertyW(Set *set, void *device, const void *key, U *type, void *out, U size,
                                     U *needed, U flags) {
    (void)device, (void)key, (void)type, (void)out, (void)size, (void)flags;
    if (needed) *needed = 0;
    return nothing(set, INVALID_PARAMETER);
}
EXPORT int SetupDiGetDeviceRegistryPropertyW(Set *set, void *device, U property, U *type, void *out, U size, U *needed) {
    (void)device, (void)property, (void)type, (void)out, (void)size;
    if (needed) *needed = 0;
    return nothing(set, INVALID_PARAMETER);
}
EXPORT int SetupDiGetDeviceInterfacePropertyW(Set *set, void *interface, const void *key, U *type, void *out, U size,
                                              U *needed, U flags) {
    return SetupDiGetDevicePropertyW(set, interface, key, type, out, size, needed, flags);
}
EXPORT int SetupDiGetDeviceInstanceIdW(Set *set, void *device, Unit *out, U size, U *needed) {
    (void)device, (void)out, (void)size;
    if (needed) *needed = 0;
    return nothing(set, INVALID_PARAMETER);
}
EXPORT int SetupDiDeleteDeviceInfo(Set *set, void *device) { return (void)device, nothing(set, INVALID_PARAMETER); }
EXPORT int SetupDiDeleteDeviceInterfaceData(Set *set, void *interface) {
    return (void)interface, nothing(set, INVALID_PARAMETER);
}
EXPORT Handle SetupDiOpenDevRegKey(Set *set, void *device, U scope, U profile, U type, U access) {
    (void)device, (void)scope, (void)profile, (void)type, (void)access;
    nothing(set, INVALID_PARAMETER);
    return (Handle)-1;
}
EXPORT int SetupDiOpenDeviceInfoW(Set *set, const Unit *id, Handle parent, U flags, void *out) {
    (void)id, (void)parent, (void)flags, (void)out;
    return nothing(set, NO_SUCH_DEVINST);
}
EXPORT int SetupDiOpenDeviceInterfaceW(Set *set, const Unit *path, U flags, void *out) {
    (void)path, (void)flags, (void)out;
    return nothing(set, 2);
}

// Device nodes of the configuration manager.
enum { CR_INVALID_DEVNODE = 5, CR_NO_SUCH_DEVNODE = 13 };
EXPORT U CM_Locate_DevNodeW(U *node, const Unit *id, U flags) {
    (void)id, (void)flags;
    if (node) *node = 0;
    return CR_NO_SUCH_DEVNODE;
}
EXPORT U CM_Locate_DevNodeA(U *node, const char *id, U flags) {
    (void)id;
    return CM_Locate_DevNodeW(node, NULL, flags);
}
EXPORT U CM_Get_Parent(U *parent, U node, U flags) {
    (void)node, (void)flags;
    if (parent) *parent = 0;
    return CR_INVALID_DEVNODE;
}
EXPORT U CM_Get_Child(U *child, U node, U flags) { return CM_Get_Parent(child, node, flags); }
EXPORT U CM_Get_Sibling(U *sibling, U node, U flags) { return CM_Get_Parent(sibling, node, flags); }
EXPORT U CM_Get_Device_IDA(U node, char *out, U size, U flags) {
    (void)node, (void)flags;
    if (out && size) *out = 0;
    return CR_INVALID_DEVNODE;
}
EXPORT U CM_Get_Device_IDW(U node, Unit *out, U size, U flags) {
    (void)node, (void)flags;
    if (out && size) *out = 0;
    return CR_INVALID_DEVNODE;
}
EXPORT U CM_Get_DevNode_PropertyW(U node, const void *key, U *type, void *out, U *size, U flags) {
    (void)node, (void)key, (void)type, (void)out, (void)flags;
    if (size) *size = 0;
    return CR_INVALID_DEVNODE;
}
