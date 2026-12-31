// The graphics cards of this computer as nodes of Plug and Play. WXE writes them to
// Enum\PCI at every start, see graphics_package.rs. Other devices are not shown.
// Included by setup_inf.c.
long __stdcall RegOpenKeyExW(uintptr_t, const u16 *, u32, u32, uintptr_t *);
long __stdcall RegEnumKeyExW(uintptr_t, u32, u16 *, u32 *, u32 *, u16 *, u32 *, void *);
long __stdcall RegQueryValueExW(uintptr_t, const u16 *, u32 *, u32 *, void *, u32 *);
long __stdcall RegSetValueExW(uintptr_t, const u16 *, u32, u32, const void *, u32);

#define MACHINE HIVE(0x80000002u)
#define ENUM_PATH L"SYSTEM\\CurrentControlSet\\Enum\\"
#define CLASS_PATH L"SYSTEM\\CurrentControlSet\\Control\\Class\\"
// Node 1 is the computer itself.
enum { NODE_ROOT = 1, NODE_FIRST = 2, NODES = 16, NODE_ID = 200 };
enum { CR_OK = 0, CR_FLAG = 4, CR_POINTER = 3, CR_NODE = 5, CR_ABSENT = 13, CR_SMALL = 26, CR_NO_VALUE = 37, CR_NO_KEY = 46 };

static u32 wide_length(const u16 *s) {
    u32 n = 0;
    while (s[n]) ++n;
    return n;
}
static u32 wide_lower(u32 c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static int wide_equal(const u16 *a, const u16 *b) {
    while (*a && wide_lower(*a) == wide_lower(*b)) { ++a; ++b; }
    return !*a && !*b;
}
static u16 *wide_join(u16 *to, const u16 *from) {
    while ((*to = *from++)) ++to;
    return to;
}
// The instance id of a node
static int node_id(u32 node, u16 *id) {
    uintptr_t bus, device;
    u32 number = node - NODE_FIRST;
    int found = 0;
    if (node == NODE_ROOT) return wide_join(id, L"HTREE\\ROOT\\0"), 1;
    if (number >= NODES || RegOpenKeyExW(MACHINE, ENUM_PATH L"PCI", 0, 0x20019, &bus)) return 0;
    for (u32 i = 0; !found; ++i) {
        u16 *at = wide_join(id, L"PCI\\");
        u32 size = NODE_ID / 2;
        if (RegEnumKeyExW(bus, i, at, &size, NULL, NULL, NULL, NULL)) break;
        if (RegOpenKeyExW(bus, at, 0, 0x20019, &device)) continue;
        at += wide_length(at);
        *at++ = '\\';
        for (u32 k = 0; !found; ++k) {
            size = NODE_ID / 2 - 8;
            if (RegEnumKeyExW(device, k, at, &size, NULL, NULL, NULL, NULL)) break;
            found = !number--;
        }
        RegCloseKey(device);
    }
    RegCloseKey(bus);
    return found;
}
static uintptr_t node_key(u32 node, u32 access) {
    u16 path[NODE_ID + 64];
    uintptr_t key;
    if (node < NODE_FIRST || !node_id(node, wide_join(path, ENUM_PATH))) return 0;
    return RegOpenKeyExW(MACHINE, path, 0, access, &key) ? 0 : key;
}
// The value of a node, 0 or the error of the registry
static u32 node_value(u32 node, const u16 *name, u32 *kind, void *out, u32 *size) {
    uintptr_t key = node_key(node, 0x20019);
    if (!key) return 2;
    u32 error = RegQueryValueExW(key, name, NULL, kind, out, size);
    RegCloseKey(key);
    return error;
}
static u32 node_find(const u16 *id) {
    u16 other[NODE_ID];
    for (u32 node = NODE_ROOT; node_id(node, other); ++node)
        if (wide_equal(id, other)) return node;
    return 0;
}
// SPDRP numbers. The configuration manager counts from one.
static const u16 *node_property(u32 number) {
    static const u16 *const names[] = {
        L"DeviceDesc", L"HardwareID", L"CompatibleIDs", NULL, L"Service", NULL, NULL, L"Class", L"ClassGUID", L"Driver",
        L"ConfigFlags", L"Mfg", L"FriendlyName", L"LocationInformation", NULL, L"Capabilities", NULL, NULL, NULL, NULL,
        NULL, L"BusNumber", NULL, NULL, NULL, NULL, NULL, NULL, L"Address",
    };
    return number < sizeof names / sizeof *names ? names[number] : NULL;
}
enum { SPDRP_ENUMERATOR = 0x16 };
static u32 node_read(u32 node, u32 property, u32 *kind, void *out, u32 *size) {
    if (property == SPDRP_ENUMERATOR) {
        static const u16 bus[] = L"PCI";
        u32 room = *size;
        if (kind) *kind = 1;
        *size = sizeof bus;
        if (!out) return 0;
        if (room < sizeof bus) return 234;
        __builtin_memcpy(out, bus, sizeof bus);
        return 0;
    }
    const u16 *name = node_property(property);
    return name ? node_value(node, name, kind, out, size) : 2;
}
// The key below Control\Class once a driver is installed
static uintptr_t node_driver_key(u32 node, u32 access) {
    u16 path[320];
    u16 *at = wide_join(path, CLASS_PATH);
    u32 size = 240 * 2;
    uintptr_t key;
    __builtin_memset(at, 0, size + 2);
    if (node_value(node, L"Driver", NULL, at, &size) || !*at) return 0;
    return RegOpenKeyExW(MACHINE, path, 0, access, &key) ? 0 : key;
}

u32 WIN(CM_Locate_DevNodeW, 12) CM_Locate_DevNodeW(u32 *node, const u16 *id, u32 flags) {
    if (!node) return CR_POINTER;
    (void)flags;
    *node = id && *id ? node_find(id) : NODE_ROOT;
    return *node ? CR_OK : CR_ABSENT;
}
u32 WIN(CM_Locate_DevNodeA, 12) CM_Locate_DevNodeA(u32 *node, const char *id, u32 flags) {
    u16 wide[NODE_ID];
    if (id && !MultiByteToWideChar(0, 0, id, -1, wide, NODE_ID)) return CR_ABSENT;
    return CM_Locate_DevNodeW(node, id ? wide : NULL, flags);
}
static u32 node_to(u32 *out, u32 node, u32 other) {
    u16 id[NODE_ID];
    if (!out) return CR_POINTER;
    *out = 0;
    if (!node_id(node, id)) return CR_NODE;
    if (!other || !node_id(other, id)) return CR_ABSENT;
    *out = other;
    return CR_OK;
}
u32 WIN(CM_Get_Parent, 12) CM_Get_Parent(u32 *out, u32 node, u32 flags) {
    (void)flags;
    return node_to(out, node, node == NODE_ROOT ? 0 : NODE_ROOT);
}
u32 WIN(CM_Get_Child, 12) CM_Get_Child(u32 *out, u32 node, u32 flags) {
    (void)flags;
    return node_to(out, node, node == NODE_ROOT ? NODE_FIRST : 0);
}
u32 WIN(CM_Get_Sibling, 12) CM_Get_Sibling(u32 *out, u32 node, u32 flags) {
    (void)flags;
    return node_to(out, node, node == NODE_ROOT ? 0 : node + 1);
}
u32 WIN(CM_Get_Device_IDW, 16) CM_Get_Device_IDW(u32 node, u16 *out, u32 size, u32 flags) {
    u16 id[NODE_ID];
    (void)flags;
    if (!out) return CR_POINTER;
    if (!node_id(node, id)) return CR_NODE;
    // The end is written only if there is room for it.
    u32 n = wide_length(id);
    if (size < n) return CR_SMALL;
    __builtin_memcpy(out, id, (n + (size > n)) * 2);
    return CR_OK;
}
u32 WIN(CM_Get_Device_IDA, 16) CM_Get_Device_IDA(u32 node, char *out, u32 size, u32 flags) {
    u16 id[NODE_ID + 1] = {0};
    u32 error = CM_Get_Device_IDW(node, id, NODE_ID, flags), n = wide_length(id);
    if (error || !out) return error ? error : CR_POINTER;
    if (size < n) return CR_SMALL;
    for (u32 i = 0; i < n + (size > n); ++i) out[i] = (char)id[i];
    return CR_OK;
}
u32 WIN(CM_Get_DevNode_Status, 16) CM_Get_DevNode_Status(u32 *status, u32 *problem, u32 node, u32 flags) {
    enum { LOADED = 2, STARTED = 8, HAS_PROBLEM = 0x400, NT_ENUMERATED = 0x1800000, NOT_INSTALLED = 28 };
    u16 id[NODE_ID];
    (void)flags;
    if (!status || !problem) return CR_POINTER;
    if (!node_id(node, id)) return CR_NODE;
    uintptr_t driver = node == NODE_ROOT ? 0 : node_driver_key(node, 0x20019);
    int good = driver || node == NODE_ROOT;
    if (driver) RegCloseKey(driver);
    *status = NT_ENUMERATED | (good ? LOADED | STARTED : HAS_PROBLEM);
    *problem = good ? 0 : NOT_INSTALLED;
    return CR_OK;
}
u32 WIN(CM_Get_DevNode_Registry_PropertyW, 24)
    CM_Get_DevNode_Registry_PropertyW(u32 node, u32 property, u32 *type, void *out, u32 *size, u32 flags) {
    u16 id[NODE_ID];
    (void)flags;
    if (!size) return CR_POINTER;
    if (!node_id(node, id)) return CR_NODE;
    u32 error = node_read(node, property - 1, type, out, size);
    return !error ? CR_OK : error == 234 ? CR_SMALL : CR_NO_VALUE;
}
u32 WIN(CM_Get_DevNode_PropertyW, 24)
    CM_Get_DevNode_PropertyW(u32 node, const void *key, u32 *type, void *out, u32 *size, u32 flags) {
    u16 id[NODE_ID];
    (void)key; (void)type; (void)out; (void)flags;
    if (size) *size = 0;
    return node_id(node, id) ? CR_NO_VALUE : CR_NODE;
}
u32 WIN(CM_Open_DevNode_Key, 24)
    CM_Open_DevNode_Key(u32 node, u32 access, u32 profile, u32 mode, uintptr_t *key, u32 flags) {
    (void)profile; (void)mode;
    if (!key) return CR_POINTER;
    *key = flags & 1 ? node_driver_key(node, access) : node_key(node, access);
    return *key ? CR_OK : CR_NO_KEY;
}
#ifdef _M_IX86
// All ids, each with its end, and one more end. PE32+ programs have cfgmgr32.c.
u32 WIN(CM_Get_Device_ID_ListW, 16) CM_Get_Device_ID_ListW(const u16 *filter, u16 *out, u32 size, u32 flags) {
    enum { BY_BUS = 1 };
    u16 id[NODE_ID];
    u32 used = 0;
    if (!out || !size) return CR_POINTER;
    int all = !(flags & BY_BUS) || (filter && wide_equal(filter, L"PCI"));
    for (u32 node = NODE_FIRST; all && node_id(node, id); ++node) {
        u32 n = wide_length(id) + 1;
        if (used + n >= size) return CR_SMALL;
        __builtin_memcpy(out + used, id, n * 2);
        used += n;
    }
    out[used] = 0;
    return CR_OK;
}
u32 WIN(CM_Get_Device_ID_List_SizeW, 12) CM_Get_Device_ID_List_SizeW(u32 *size, const u16 *filter, u32 flags) {
    enum { MOST = NODES * NODE_ID + 1 };
    if (!size) return CR_POINTER;
    u16 *list = malloc(MOST * 2);
    if (!list) return 2; // CR_OUT_OF_MEMORY
    u32 error = CM_Get_Device_ID_ListW(filter, list, MOST, flags), n = 0;
    while (!error && list[n]) n += wide_length(list + n) + 1;
    free(list);
    *size = n + 1;
    return error;
}
u32 WIN(CM_Enable_DevNode, 8) CM_Enable_DevNode(u32 node, u32 flags) {
    u16 id[NODE_ID];
    (void)flags;
    return node_id(node, id) ? 51 : CR_NODE; // CR_ACCESS_DENIED
}
u32 WIN(CM_Disable_DevNode, 8) CM_Disable_DevNode(u32 node, u32 flags) { return CM_Enable_DevNode(node, flags); }
#endif
// Nothing is installed in the background.
u32 WIN(CMP_WaitNoPendingInstallEvents, 4) CMP_WaitNoPendingInstallEvents(u32 limit) {
    (void)limit;
    return 0;
}
