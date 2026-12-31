// Sets of devices for setup programs: which graphics card is there, which driver of
// a package fits it, and the installation. Included by setup_inf.c.
typedef struct { u32 a; u16 b, c; uint8_t d[8]; } ClassId;
#ifdef _M_IX86
#pragma pack(push, 1)
#endif
typedef struct { u32 size; ClassId class; u32 node; uintptr_t reserved; } DeviceInfo;
typedef struct {
    u32 size, flags, more;
    uintptr_t owner, handler, context, queue, reserved;
    u32 unused;
    u16 path[INF_PATH];
} InstallParams;
typedef struct {
    u32 size, type;
    uintptr_t reserved;
    u16 name[256], maker[256], provider[256];
    uint64_t date, version; // Not in the first form of the structure
} DriverInfo;
typedef struct {
    u32 size;
    uint64_t date;
    u32 compatible, compatible_length;
    uintptr_t reserved;
    u16 section[256], inf[INF_PATH], name[256], hardware[1];
} DriverDetail;
#ifdef _M_IX86
#pragma pack(pop)
#endif
// The date stands at 4 on Win64 too: it consists of two 32-bit numbers.
enum { DETAIL_DATE = 4, DETAIL_COMPATIBLE = 12 };

typedef struct Driver {
    struct Driver *next;
    DriverInfo info;
    int rank;
    u16 section[256], inf[INF_PATH], ids[1024]; // The ids each with its end, and one more end
} Driver;
typedef struct {
    u32 node;
    InstallParams params;
    Driver *drivers, *selected;
    u32 class_size;
    uint8_t class_params[64];
} Device;
enum { SET_MAGIC = 0x53444957, SET_MOST = 8 };
typedef struct {
    u32 magic, count, selected;
    ClassId class;
    int has_class;
    Device whole; // For calls that name no device
    Device devices[SET_MOST];
} DeviceSet;
enum { E_HANDLE = 6, E_DATA = 13, E_MEMORY = 14, E_PARAM = 87, E_SMALL = 122, E_END = 259 };
#define E_NO_DEVINST 0xe000020bu
#define E_NO_DRIVER_SELECTED 0xe0000203u
#define E_NO_KEY 0xe0000204u
#define E_DO_DEFAULT 0xe000020eu
static const ClassId display_class = {0x4d36e968, 0xe325, 0x11ce, {0xbf, 0xc1, 8, 0, 0x2b, 0xe1, 3, 0x18}};

static DeviceSet *set_of(uintptr_t handle) {
    DeviceSet *s = (DeviceSet *)handle;
    if (s && handle != UINTPTR_MAX && s->magic == SET_MAGIC) return s;
    inf_fail(E_HANDLE);
    return NULL;
}
static Device *set_device(uintptr_t handle, const DeviceInfo *info) {
    DeviceSet *s = set_of(handle);
    if (!s) return NULL;
    for (u32 i = 0; info && i < s->count; ++i)
        if (s->devices[i].node == info->node && info->size == sizeof *info) return &s->devices[i];
    inf_fail(E_PARAM);
    return NULL;
}
static Device *set_part(uintptr_t handle, const DeviceInfo *info) {
    DeviceSet *s = info ? NULL : set_of(handle);
    return info ? set_device(handle, info) : s ? &s->whole : NULL;
}
static void drivers_free(Device *d) {
    for (Driver *one = d->drivers, *next; one; one = next) {
        next = one->next;
        free(one);
    }
    d->drivers = d->selected = NULL;
}
static Device *set_add(DeviceSet *s, u32 node) {
    for (u32 i = 0; i < s->count; ++i)
        if (s->devices[i].node == node) return &s->devices[i];
    if (s->count == SET_MOST) return NULL;
    Device *d = &s->devices[s->count++];
    __builtin_memset(d, 0, sizeof *d);
    d->node = node;
    d->params.size = sizeof d->params;
    return d;
}
static int info_fill(DeviceInfo *out, const Device *d) {
    if (!out || out->size != sizeof *out) return inf_fail(E_PARAM);
    out->class = display_class;
    out->node = d->node;
    out->reserved = 0;
    return 1;
}

uintptr_t WIN(SetupDiCreateDeviceInfoList, 8) SetupDiCreateDeviceInfoList(const ClassId *class, uintptr_t parent) {
    (void)parent;
    DeviceSet *s = malloc(sizeof *s);
    if (!s) return inf_fail(E_MEMORY), UINTPTR_MAX;
    __builtin_memset(s, 0, sizeof *s);
    s->magic = SET_MAGIC;
    s->selected = UINT32_MAX;
    s->whole.params.size = sizeof s->whole.params;
    if ((s->has_class = class != NULL)) s->class = *class;
    return (uintptr_t)s;
}
uintptr_t WIN(SetupDiGetClassDevsW, 16)
    SetupDiGetClassDevsW(const ClassId *class, const u16 *filter, uintptr_t parent, u32 flags) {
    enum { ALL_CLASSES = 4, INTERFACES = 16 };
    if (!class && !(flags & ALL_CLASSES)) return inf_fail(E_PARAM), UINTPTR_MAX;
    uintptr_t handle = SetupDiCreateDeviceInfoList(flags & ALL_CLASSES ? NULL : class, parent);
    if (handle == UINTPTR_MAX || (flags & INTERFACES)) return handle;
    if (!(flags & ALL_CLASSES) && memcmp(class, &display_class, sizeof *class)) return handle;
    u16 id[NODE_ID];
    for (u32 node = NODE_FIRST; node_id(node, id); ++node)
        if (!filter || !*filter || wide_equal(filter, L"PCI") || wide_equal(filter, id))
            set_add((DeviceSet *)handle, node);
    return handle;
}
int WIN(SetupDiDestroyDeviceInfoList, 4) SetupDiDestroyDeviceInfoList(uintptr_t handle) {
    DeviceSet *s = set_of(handle);
    if (!s) return 0;
    for (u32 i = 0; i < s->count; ++i) drivers_free(&s->devices[i]);
    drivers_free(&s->whole);
    s->magic = 0;
    free(s);
    return 1;
}
int WIN(SetupDiEnumDeviceInfo, 12) SetupDiEnumDeviceInfo(uintptr_t handle, u32 index, DeviceInfo *out) {
    DeviceSet *s = set_of(handle);
    if (!s) return 0;
    return index < s->count ? info_fill(out, &s->devices[index]) : inf_fail(E_END);
}
int WIN(SetupDiOpenDeviceInfoW, 20)
    SetupDiOpenDeviceInfoW(uintptr_t handle, const u16 *id, uintptr_t parent, u32 flags, DeviceInfo *out) {
    (void)parent; (void)flags;
    DeviceSet *s = set_of(handle);
    if (!s) return 0;
    if (!id) return inf_fail(E_PARAM);
    u32 node = node_find(id);
    if (node < NODE_FIRST) return inf_fail(E_NO_DEVINST);
    Device *d = set_add(s, node);
    if (!d) return inf_fail(E_MEMORY);
    return !out || info_fill(out, d);
}
int WIN(SetupDiDeleteDeviceInfo, 8) SetupDiDeleteDeviceInfo(uintptr_t handle, DeviceInfo *info) {
    Device *d = set_device(handle, info);
    if (!d) return 0;
    DeviceSet *s = (DeviceSet *)handle;
    drivers_free(d);
    s->selected = UINT32_MAX;
    --s->count;
    for (; d < s->devices + s->count; ++d) __builtin_memcpy(d, d + 1, sizeof *d);
    return 1;
}
// Only the bus makes devices.
int WIN(SetupDiCreateDeviceInfoW, 28)
    SetupDiCreateDeviceInfoW(uintptr_t handle, const u16 *name, const ClassId *class, const u16 *text, uintptr_t parent,
                             u32 flags, DeviceInfo *out) {
    (void)name; (void)class; (void)text; (void)parent; (void)flags; (void)out;
    return set_of(handle) ? inf_fail(5) : 0;
}
int WIN(SetupDiGetDeviceInstanceIdW, 20)
    SetupDiGetDeviceInstanceIdW(uintptr_t handle, DeviceInfo *info, u16 *out, u32 size, u32 *required) {
    u16 id[NODE_ID];
    if (required) *required = 0;
    Device *d = set_device(handle, info);
    if (!d) return 0;
    if (!node_id(d->node, id)) return inf_fail(E_NO_DEVINST);
    u32 n = wide_length(id) + 1;
    if (required) *required = n;
    if (!out || size < n) return inf_fail(E_SMALL);
    __builtin_memcpy(out, id, n * 2);
    return 1;
}
int WIN(SetupDiGetDeviceInstanceIdA, 20)
    SetupDiGetDeviceInstanceIdA(uintptr_t handle, DeviceInfo *info, char *out, u32 size, u32 *required) {
    u16 id[NODE_ID];
    if (!SetupDiGetDeviceInstanceIdW(handle, info, id, NODE_ID, required)) return 0;
    u32 n = wide_length(id) + 1;
    if (!out || size < n) return inf_fail(E_SMALL);
    for (u32 i = 0; i < n; ++i) out[i] = (char)id[i];
    return 1;
}
int WIN(SetupDiGetDeviceRegistryPropertyW, 28)
    SetupDiGetDeviceRegistryPropertyW(uintptr_t handle, DeviceInfo *info, u32 property, u32 *kind, void *out, u32 size,
                                      u32 *required) {
    if (required) *required = 0;
    Device *d = set_device(handle, info);
    if (!d) return 0;
    u32 bytes = out ? size : 0, error = node_read(d->node, property, kind, out, &bytes);
    if (error && error != 234) return inf_fail(E_DATA);
    if (required) *required = bytes;
    return error || !out || bytes > size ? inf_fail(E_SMALL) : 1;
}
int WIN(SetupDiGetDeviceRegistryPropertyA, 28)
    SetupDiGetDeviceRegistryPropertyA(uintptr_t handle, DeviceInfo *info, u32 property, u32 *kind, void *out, u32 size,
                                      u32 *required) {
    u16 wide[1024];
    u32 type = 0, bytes = 0;
    if (!SetupDiGetDeviceRegistryPropertyW(handle, info, property, &type, wide, sizeof wide, &bytes)) return 0;
    if (kind) *kind = type;
    int text = type == 1 || type == 2 || type == 7;
    u32 n = text ? WideCharToMultiByte(0, 0, wide, bytes / 2, NULL, 0, NULL, NULL) : bytes;
    if (required) *required = n;
    if (!out || size < n) return inf_fail(E_SMALL);
    if (text) WideCharToMultiByte(0, 0, wide, bytes / 2, out, size, NULL, NULL);
    else __builtin_memcpy(out, wide, n);
    return 1;
}
// The registry decides who may change a device.
int WIN(SetupDiSetDeviceRegistryPropertyW, 20)
    SetupDiSetDeviceRegistryPropertyW(uintptr_t handle, DeviceInfo *info, u32 property, const void *data, u32 size) {
    enum { CONFIG_FLAGS = 10, FRIENDLY_NAME = 12 };
    Device *d = set_device(handle, info);
    if (!d) return 0;
    if (property != CONFIG_FLAGS && property != FRIENDLY_NAME) return inf_fail(E_DATA);
    uintptr_t key = node_key(d->node, 2);
    if (!key) return inf_fail(5);
    u32 error = RegSetValueExW(key, node_property(property), 0, property == CONFIG_FLAGS ? 4 : 1, data, size);
    RegCloseKey(key);
    return error ? inf_fail(error) : 1;
}
int WIN(SetupDiSetDeviceRegistryPropertyA, 20)
    SetupDiSetDeviceRegistryPropertyA(uintptr_t handle, DeviceInfo *info, u32 property, const void *data, u32 size) {
    enum { FRIENDLY_NAME = 12 };
    u16 wide[512];
    if (property != FRIENDLY_NAME) return SetupDiSetDeviceRegistryPropertyW(handle, info, property, data, size);
    int n = MultiByteToWideChar(0, 0, data, size, wide, 512);
    return n ? SetupDiSetDeviceRegistryPropertyW(handle, info, property, wide, n * 2) : inf_fail(E_PARAM);
}
uintptr_t WIN(SetupDiOpenDevRegKey, 24)
    SetupDiOpenDevRegKey(uintptr_t handle, DeviceInfo *info, u32 scope, u32 profile, u32 type, u32 access) {
    enum { OF_DEVICE = 1, OF_DRIVER = 2 };
    (void)scope; (void)profile;
    Device *d = set_device(handle, info);
    if (!d) return UINTPTR_MAX;
    if (type != OF_DEVICE && type != OF_DRIVER) return inf_fail(E_PARAM), UINTPTR_MAX;
    uintptr_t key = type == OF_DRIVER ? node_driver_key(d->node, access) : node_key(d->node, access);
    return key ? key : (inf_fail(E_NO_KEY), UINTPTR_MAX);
}
int WIN(SetupDiSetSelectedDevice, 8) SetupDiSetSelectedDevice(uintptr_t handle, DeviceInfo *info) {
    Device *d = set_device(handle, info);
    if (!d) return 0;
    ((DeviceSet *)handle)->selected = d - ((DeviceSet *)handle)->devices;
    return 1;
}

// ---- parameters of an installation
int WIN(SetupDiGetDeviceInstallParamsW, 12)
    SetupDiGetDeviceInstallParamsW(uintptr_t handle, DeviceInfo *info, InstallParams *out) {
    Device *d = set_part(handle, info);
    if (!d) return 0;
    if (!out || out->size != sizeof *out) return inf_fail(E_PARAM);
    *out = d->params;
    return 1;
}
int WIN(SetupDiSetDeviceInstallParamsW, 12)
    SetupDiSetDeviceInstallParamsW(uintptr_t handle, DeviceInfo *info, const InstallParams *in) {
    Device *d = set_part(handle, info);
    if (!d) return 0;
    if (!in || in->size != sizeof *in) return inf_fail(E_PARAM);
    d->params = *in;
    d->params.path[INF_PATH - 1] = 0;
    return 1;
}
int WIN(SetupDiGetClassInstallParamsW, 20)
    SetupDiGetClassInstallParamsW(uintptr_t handle, DeviceInfo *info, void *out, u32 size, u32 *required) {
    Device *d = set_part(handle, info);
    if (!d) return 0;
    if (required) *required = d->class_size;
    if (!d->class_size) return inf_fail(0xe0000215u); // ERROR_NO_CLASSINSTALL_PARAMS
    if (!out || size < d->class_size) return inf_fail(E_SMALL);
    __builtin_memcpy(out, d->class_params, d->class_size);
    return 1;
}
int WIN(SetupDiSetClassInstallParamsW, 16)
    SetupDiSetClassInstallParamsW(uintptr_t handle, DeviceInfo *info, const void *in, u32 size) {
    Device *d = set_part(handle, info);
    if (!d) return 0;
    if (size > sizeof d->class_params || (size && !in)) return inf_fail(E_PARAM);
    if (in) __builtin_memcpy(d->class_params, in, size);
    d->class_size = in ? size : 0;
    return 1;
}

// ---- what is not shown: interfaces, and values of whole classes
int WIN(SetupDiEnumDeviceInterfaces, 20)
    SetupDiEnumDeviceInterfaces(uintptr_t handle, void *device, const void *class, u32 index, void *out) {
    (void)device; (void)class; (void)index; (void)out;
    return set_of(handle) ? inf_fail(E_END) : 0;
}
int WIN(SetupDiGetDeviceInterfaceDetailW, 24)
    SetupDiGetDeviceInterfaceDetailW(uintptr_t handle, void *interface, void *out, u32 size, u32 *required, void *device) {
    (void)interface; (void)out; (void)size; (void)device;
    if (required) *required = 0;
    return set_of(handle) ? inf_fail(E_PARAM) : 0;
}
int WIN(SetupDiBuildClassInfoList, 16) SetupDiBuildClassInfoList(u32 flags, ClassId *list, u32 size, u32 *required) {
    enum { MOST = sizeof setup_classes / sizeof *setup_classes };
    (void)flags;
    if (!required || (size && !list)) return inf_fail(E_PARAM);
    *required = MOST;
    if (size < MOST) return inf_fail(E_SMALL);
    for (u32 i = 0; i < MOST; ++i) __builtin_memcpy(&list[i], &setup_classes[i].id, sizeof *list);
    return 1;
}
int WIN(SetupDiGetClassRegistryPropertyW, 32)
    SetupDiGetClassRegistryPropertyW(const ClassId *class, u32 property, u32 *kind, void *out, u32 size, u32 *required,
                                     const u16 *machine, void *reserved) {
    (void)class; (void)property; (void)kind; (void)out; (void)size; (void)machine; (void)reserved;
    if (required) *required = 0;
    return inf_fail(E_DATA);
}
int WIN(SetupDiSetClassRegistryPropertyW, 24)
    SetupDiSetClassRegistryPropertyW(const ClassId *class, u32 property, const void *data, u32 size, const u16 *machine,
                                     void *reserved) {
    (void)class; (void)property; (void)data; (void)size; (void)machine; (void)reserved;
    return inf_fail(5);
}
#ifndef _M_IX86
int WIN(SetupDiGetDevicePropertyW, 32)
    SetupDiGetDevicePropertyW(uintptr_t handle, DeviceInfo *info, const void *key, u32 *type, void *out, u32 size,
                              u32 *required, u32 flags) {
    (void)key; (void)type; (void)out; (void)size; (void)flags;
    if (required) *required = 0;
    return set_device(handle, info) ? inf_fail(1168) : 0; // ERROR_NOT_FOUND
}
int WIN(SetupDiGetDeviceInterfacePropertyW, 32)
    SetupDiGetDeviceInterfacePropertyW(uintptr_t handle, void *interface, const void *key, u32 *type, void *out,
                                       u32 size, u32 *required, u32 flags) {
    (void)interface; (void)key; (void)type; (void)out; (void)size; (void)flags;
    if (required) *required = 0;
    return set_of(handle) ? inf_fail(E_PARAM) : 0;
}
int WIN(SetupDiDeleteDeviceInterfaceData, 8) SetupDiDeleteDeviceInterfaceData(uintptr_t handle, void *interface) {
    (void)interface;
    return set_of(handle) ? inf_fail(E_PARAM) : 0;
}
int WIN(SetupDiOpenDeviceInterfaceW, 16)
    SetupDiOpenDeviceInterfaceW(uintptr_t handle, const u16 *path, u32 flags, void *out) {
    (void)path; (void)flags; (void)out;
    return set_of(handle) ? inf_fail(2) : 0;
}
#endif
