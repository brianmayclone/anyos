// The interfaces of graphics cards: the names under which programs find a card whose
// Windows driver runs. Windows registers them for every such card by itself.
// Also the unified properties of cards. Included by setup_inf.c.
#ifdef _M_IX86
#pragma pack(push, 1)
#endif
typedef struct { u32 size; ClassId class; u32 flags; uintptr_t node; } InterfaceInfo;
#ifdef _M_IX86
#pragma pack(pop)
#endif
typedef struct { ClassId group; u32 number; } PropertyKey;
enum { PATH_MOST = NODE_ID + 48, PATH_AT = 4, INTERFACE_ACTIVE = 1, CR_NO_INTERFACE = 55 };
enum { PROP_NUMBER = 7, PROP_GUID = 13, PROP_FLAG = 17, PROP_TEXT = 18, PROP_LIST = 0x2012 };
#define E_NO_INTERFACE 0xe0000225u
static const struct { ClassId id; const u16 *text; } interface_classes[] = {
    {{0x1ca05180, 0xa699, 0x450a, {0x9a, 0x0c, 0xde, 0x4f, 0xbe, 0x3d, 0xdd, 0x89}}, L"{1ca05180-a699-450a-9a0c-de4fbe3ddd89}"},
    {{0x5b45201d, 0xf2f2, 0x4f3b, {0x85, 0xbb, 0x30, 0xff, 0x1f, 0x95, 0x35, 0x99}}, L"{5b45201d-f2f2-4f3b-85bb-30ff1f953599}"},
};
enum { INTERFACE_CLASSES = sizeof interface_classes / sizeof *interface_classes };

static const u16 *interface_class(const ClassId *class) {
    for (u32 i = 0; class && i < INTERFACE_CLASSES; ++i)
        if (!memcmp(class, &interface_classes[i].id, sizeof *class)) return interface_classes[i].text;
    return NULL;
}
// Without a running driver there is no key of a driver, and nobody to talk to.
static int interface_there(u32 node) {
    uintptr_t key = node_driver_key(node, 0x20019);
    if (key) RegCloseKey(key);
    return key != 0;
}
// \\?\PCI#VEN_...#...#{class}
static int interface_path(u32 node, const u16 *class, u16 *path) {
    u16 *at = wide_join(path, L"\\\\?\\");
    if (!class || !node_id(node, at)) return 0;
    for (; *at; ++at)
        if (*at == '\\') *at = '#';
    *at++ = '#';
    wide_join(at, class);
    return 1;
}
static int interface_find(const u16 *path, u32 *node, const ClassId **class) {
    u16 own[PATH_MOST];
    for (*node = NODE_FIRST; path && node_id(*node, own); ++*node)
        for (u32 i = 0; i < INTERFACE_CLASSES; ++i)
            if (interface_path(*node, interface_classes[i].text, own) && wide_equal(path, own) && interface_there(*node)) {
                *class = &interface_classes[i].id;
                return 1;
            }
    return 0;
}

int WIN(SetupDiEnumDeviceInterfaces, 20)
    SetupDiEnumDeviceInterfaces(uintptr_t handle, DeviceInfo *info, const ClassId *class, u32 index, InterfaceInfo *out) {
    DeviceSet *s = set_of(handle);
    if (!s || (info && !set_device(handle, info))) return 0;
    if (!class || !out || out->size != sizeof *out) return inf_fail(E_PARAM);
    if (!s->interfaces || !interface_class(class) || (s->has_class && memcmp(class, &s->class, sizeof *class))) return inf_fail(E_END);
    for (u32 i = 0; i < s->count; ++i) {
        if ((info && s->devices[i].node != info->node) || index--) continue;
        out->class = *class;
        out->flags = INTERFACE_ACTIVE;
        out->node = s->devices[i].node;
        return 1;
    }
    return inf_fail(E_END);
}
// The path, and the device if somebody asks for it
static int interface_detail(uintptr_t handle, const InterfaceInfo *interface, u16 *path, DeviceInfo *info) {
    DeviceSet *s = set_of(handle);
    if (!s) return 0;
    if (!interface || interface->size != sizeof *interface || (info && info->size != sizeof *info)) return inf_fail(E_PARAM);
    for (u32 i = 0; i < s->count; ++i)
        if (s->devices[i].node == interface->node && interface_path(interface->node, interface_class(&interface->class), path))
            return !info || info_fill(info, &s->devices[i]);
    return inf_fail(E_PARAM);
}
// Both forms start with their size, and the path follows at 4.
static int detail_room(void *out, u32 size, u32 fixed, u32 unit, u32 needed, u32 *required) {
    if (required) *required = needed;
    if (out ? *(u32 *)out != fixed || size < PATH_AT + unit : size != 0) return inf_fail(E_PARAM);
    return !out || size < needed ? inf_fail(E_SMALL) : 1;
}
int WIN(SetupDiGetDeviceInterfaceDetailW, 24)
    SetupDiGetDeviceInterfaceDetailW(uintptr_t handle, InterfaceInfo *interface, void *out, u32 size, u32 *required, DeviceInfo *info) {
    u16 path[PATH_MOST];
    if (required) *required = 0;
    if (!interface_detail(handle, interface, path, info)) return 0;
    u32 bytes = (wide_length(path) + 1) * 2;
    if (!detail_room(out, size, sizeof(void *) == 8 ? 8 : 6, 2, PATH_AT + bytes, required)) return 0;
    __builtin_memcpy((uint8_t *)out + PATH_AT, path, bytes);
    return 1;
}
int WIN(SetupDiGetDeviceInterfaceDetailA, 24)
    SetupDiGetDeviceInterfaceDetailA(uintptr_t handle, InterfaceInfo *interface, void *out, u32 size, u32 *required, DeviceInfo *info) {
    u16 path[PATH_MOST];
    if (required) *required = 0;
    if (!interface_detail(handle, interface, path, info)) return 0;
    u32 letters = wide_length(path) + 1;
    if (!detail_room(out, size, sizeof(void *) == 8 ? 8 : 5, 1, PATH_AT + letters, required)) return 0;
    for (u32 i = 0; i < letters; ++i) ((char *)out)[PATH_AT + i] = (char)path[i];
    return 1;
}
u32 WIN(CM_Get_Device_Interface_ListW, 20)
    CM_Get_Device_Interface_ListW(const ClassId *class, const u16 *id, u16 *out, u32 size, u32 flags) {
    u16 path[PATH_MOST];
    const u16 *text = interface_class(class);
    u32 used = 0;
    (void)flags;
    if (!class || !out || !size) return CR_POINTER;
    for (u32 node = NODE_FIRST; text && node_id(node, path); ++node) {
        if ((id && *id && !wide_equal(id, path)) || !interface_there(node) || !interface_path(node, text, path)) continue;
        u32 n = wide_length(path) + 1;
        if (used + n >= size) return CR_SMALL;
        __builtin_memcpy(out + used, path, n * 2);
        used += n;
    }
    out[used] = 0;
    return CR_OK;
}
u32 WIN(CM_Get_Device_Interface_List_SizeW, 16)
    CM_Get_Device_Interface_List_SizeW(u32 *size, const ClassId *class, const u16 *id, u32 flags) {
    u16 path[PATH_MOST];
    const u16 *text = interface_class(class);
    (void)flags;
    if (!size || !class) return CR_POINTER;
    *size = 1;
    for (u32 node = NODE_FIRST; text && node_id(node, path); ++node)
        if ((!id || !*id || wide_equal(id, path)) && interface_there(node) && interface_path(node, text, path))
            *size += wide_length(path) + 1;
    return CR_OK;
}

// ---- unified properties
static const ClassId of_device = {0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}};
static const ClassId of_driver = {0xa8b865dd, 0x2e3d, 0x4094, {0xad, 0x97, 0xe5, 0x93, 0xa7, 0x0c, 0x75, 0xd6}};
static const ClassId of_instance = {0x78c34fc8, 0x104a, 0x4aca, {0x9e, 0xa4, 0x52, 0x4d, 0x52, 0x99, 0x6e, 0x57}};
static const ClassId of_interface = {0x026e516e, 0xb814, 0x414b, {0x83, 0xcd, 0x85, 0x6d, 0x6f, 0xef, 0x48, 0x22}};

// 0, or the error of the registry: 2 without this value, 234 without room for it
static u32 property_give(const void *value, u32 bytes, void *out, u32 *size) {
    u32 room = *size;
    *size = bytes;
    if (!out || room < bytes) return 234;
    __builtin_memcpy(out, value, bytes);
    return 0;
}
static u32 device_property(u32 node, const PropertyKey *key, u32 *type, void *out, u32 *size) {
    u32 kind = 0, error = 2;
    if (!memcmp(&key->group, &of_instance, sizeof of_instance) && key->number == 256) {
        u16 id[NODE_ID];
        if (!node_id(node, id)) return 2;
        *type = PROP_TEXT;
        return property_give(id, (wide_length(id) + 1) * 2, out, size);
    }
    if (!memcmp(&key->group, &of_device, sizeof of_device)) {
        enum { CLASS_ID = 10 };
        if (key->number == CLASS_ID) {
            *type = PROP_GUID;
            return property_give(&display_class, sizeof display_class, out, size);
        }
        // They have the numbers of the older properties plus two.
        error = key->number < 2 ? 2 : node_read(node, key->number - 2, &kind, out, size);
    } else if (!memcmp(&key->group, &of_driver, sizeof of_driver)) {
        static const u16 *const names[] = {[3] = L"DriverVersion", [4] = L"DriverDesc", [5] = L"InfPath", [9] = L"ProviderName"};
        const u16 *name = key->number < sizeof names / sizeof *names ? names[key->number] : NULL;
        uintptr_t driver = name ? node_driver_key(node, 0x20019) : 0;
        if (!driver) return 2;
        error = RegQueryValueExW(driver, name, NULL, &kind, out, size);
        RegCloseKey(driver);
    }
    if (error && error != 234) return error;
    *type = kind == 4 ? PROP_NUMBER : kind == 7 ? PROP_LIST : PROP_TEXT;
    // The registry reports the size alone as a success.
    return out ? error : 234;
}
static u32 interface_property(u32 node, const ClassId *class, const PropertyKey *key, u32 *type, void *out, u32 *size) {
    if (!memcmp(&key->group, &of_interface, sizeof of_interface)) {
        enum { ENABLED = 3, CLASS_ID = 4 };
        static const uint8_t yes = 0xff;
        if (key->number == ENABLED) return *type = PROP_FLAG, property_give(&yes, 1, out, size);
        if (key->number == CLASS_ID) return *type = PROP_GUID, property_give(class, sizeof *class, out, size);
    }
    // The rest belongs to the device.
    return !memcmp(&key->group, &of_instance, sizeof of_instance) ? device_property(node, key, type, out, size) : 2;
}
static u32 property_config(u32 error) { return !error ? CR_OK : error == 234 ? CR_SMALL : CR_NO_VALUE; }
u32 WIN(CM_Get_DevNode_PropertyW, 24)
    CM_Get_DevNode_PropertyW(u32 node, const PropertyKey *key, u32 *type, void *out, u32 *size, u32 flags) {
    u16 id[NODE_ID];
    if (!key || !type || !size || (*size && !out)) return CR_POINTER;
    if (flags) return CR_FLAG;
    if (!node_id(node, id)) return CR_NODE;
    u32 error = property_config(device_property(node, key, type, *size ? out : NULL, size));
    if (error == CR_NO_VALUE) *type = *size = 0;
    return error;
}
u32 WIN(CM_Get_Device_Interface_PropertyW, 24)
    CM_Get_Device_Interface_PropertyW(const u16 *path, const PropertyKey *key, u32 *type, void *out, u32 *size, u32 flags) {
    const ClassId *class;
    u32 node;
    if (!path || !key || !type || !size || (*size && !out)) return CR_POINTER;
    if (flags) return CR_FLAG;
    if (!interface_find(path, &node, &class)) return CR_NO_INTERFACE;
    u32 error = property_config(interface_property(node, class, key, type, *size ? out : NULL, size));
    if (error == CR_NO_VALUE) *type = *size = 0;
    return error;
}
#ifndef _M_IX86
static int property_setup(u32 error, u32 size, u32 *required) {
    if (required) *required = error && error != 234 ? 0 : size;
    return !error ? 1 : inf_fail(error == 234 ? E_SMALL : 1168); // ERROR_NOT_FOUND
}
int WIN(SetupDiGetDevicePropertyW, 32)
    SetupDiGetDevicePropertyW(uintptr_t handle, DeviceInfo *info, const PropertyKey *key, u32 *type, void *out, u32 size,
                              u32 *required, u32 flags) {
    if (required) *required = 0;
    Device *d = set_device(handle, info);
    if (!d) return 0;
    if (!key || !type || flags || (size && !out)) return inf_fail(E_PARAM);
    u32 error = device_property(d->node, key, type, size ? out : NULL, &size);
    return property_setup(error, size, required);
}
int WIN(SetupDiGetDeviceInterfacePropertyW, 32)
    SetupDiGetDeviceInterfacePropertyW(uintptr_t handle, InterfaceInfo *interface, const PropertyKey *key, u32 *type, void *out,
                                       u32 size, u32 *required, u32 flags) {
    u16 path[PATH_MOST];
    if (required) *required = 0;
    if (!interface_detail(handle, interface, path, NULL)) return 0;
    if (!key || !type || flags || (size && !out)) return inf_fail(E_PARAM);
    u32 error = interface_property(interface->node, &interface->class, key, type, size ? out : NULL, &size);
    return property_setup(error, size, required);
}
int WIN(SetupDiDeleteDeviceInterfaceData, 8) SetupDiDeleteDeviceInterfaceData(uintptr_t handle, InterfaceInfo *interface) {
    u16 path[PATH_MOST];
    // The interface belongs to its device, and leaves the set with it.
    return interface_detail(handle, interface, path, NULL);
}
int WIN(SetupDiOpenDeviceInterfaceW, 16)
    SetupDiOpenDeviceInterfaceW(uintptr_t handle, const u16 *path, u32 flags, InterfaceInfo *out) {
    const ClassId *class;
    u32 node;
    (void)flags;
    DeviceSet *s = set_of(handle);
    if (!s) return 0;
    if (!path || (out && out->size != sizeof *out)) return inf_fail(E_PARAM);
    if (!interface_find(path, &node, &class)) return inf_fail(E_NO_INTERFACE);
    if (!set_add(s, node)) return inf_fail(E_MEMORY);
    s->interfaces = 1;
    if (out) {
        out->class = *class;
        out->flags = INTERFACE_ACTIVE;
        out->node = node;
    }
    return 1;
}
#endif
