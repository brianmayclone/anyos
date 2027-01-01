/* SPDX-License-Identifier: MIT
 * Special keys that the firmware reports through WMI (PNP0C14). `_WDG` lists
 * the blocks of a device: a GUID with either the letters of a method or the
 * number of a notification. After a notification `_WED` returns its data.
 *
 * GUIDs, layouts and key codes follow the public Linux drivers wmi, dell-wmi,
 * hp-wmi, asus-wmi, acer-wmi, msi-wmi, huawei-wmi, ideapad-laptop,
 * lg-laptop, xiaomi-wmi and redmi-wmi as a description of the interface. Keys
 * that these computers also send through the keyboard are left out here, or
 * they would count twice. */

enum { WMI_DELL = 1, WMI_HP, WMI_ASUS, WMI_ACER, WMI_MSI, WMI_HUAWEI, WMI_LENOVO,
       WMI_LG, WMI_XIAOMI, WMI_REDMI };
enum { WMI_BLOCK_EXPENSIVE = 1, WMI_BLOCK_METHOD = 2, WMI_BLOCK_EVENT = 8 };

/* The bytes of a GUID as `_WDG` holds them */
#define WMI_GUID(a, b, c, d0, d1, d2, d3, d4, d5, d6, d7) \
    {(a) & 255, (a) >> 8 & 255, (a) >> 16 & 255, (a) >> 24 & 255, (b) & 255, (b) >> 8, \
     (c) & 255, (c) >> 8, d0, d1, d2, d3, d4, d5, d6, d7}
static const struct { uacpi_u8 guid[16], vendor; } wmi_events[] = {
    {WMI_GUID(0x9dbb5994u, 0xa997, 0x11da, 0xb0, 0x12, 0xb6, 0x22, 0xa1, 0xef, 0x54, 0x92), WMI_DELL},
    {WMI_GUID(0x95f24279u, 0x4d7b, 0x4334, 0x93, 0x87, 0xac, 0xcd, 0xc6, 0x7e, 0xf6, 0x1c), WMI_HP},
    {WMI_GUID(0x0b3cbb35u, 0xe3c2, 0x45ed, 0x91, 0xc2, 0x4c, 0x5a, 0x6d, 0x19, 0x5d, 0x1c), WMI_ASUS},
    {WMI_GUID(0x676aa15eu, 0x6a47, 0x4d9f, 0xa2, 0xcc, 0x1e, 0x6d, 0x18, 0xd1, 0x40, 0x26), WMI_ACER},
    {WMI_GUID(0xb6f3eef2u, 0x3d2f, 0x49dc, 0x9d, 0xe3, 0x85, 0xbc, 0xe1, 0x8c, 0x62, 0xf2), WMI_MSI},
    {WMI_GUID(0xabbc0f5cu, 0x8ea1, 0x11d1, 0xa0, 0x00, 0xc9, 0x06, 0x29, 0x10, 0x00, 0x00), WMI_HUAWEI},
    {WMI_GUID(0x59142400u, 0xc6a3, 0x40fa, 0xba, 0xdb, 0x8a, 0x26, 0x52, 0x83, 0x41, 0x00), WMI_HUAWEI},
    {WMI_GUID(0x8fc0de0cu, 0xb4e4, 0x43fd, 0xb0, 0xf3, 0x88, 0x71, 0x71, 0x1c, 0x12, 0x94), WMI_LENOVO},
    {WMI_GUID(0xe4fb94f9u, 0x7f2b, 0x4173, 0xad, 0x1a, 0xcd, 0x1d, 0x95, 0x08, 0x62, 0x48), WMI_LG},
    {WMI_GUID(0x37be1ac0u, 0xc3f2, 0x4b1f, 0xbf, 0xbe, 0x8f, 0xde, 0xaf, 0x28, 0x14, 0xd6), WMI_LG},
    {WMI_GUID(0x409b028du, 0xf06b, 0x4c7c, 0x8b, 0xbb, 0xee, 0x13, 0x3a, 0x6b, 0xd8, 0x7e), WMI_XIAOMI},
    {WMI_GUID(0x46c93e13u, 0xee9b, 0x4262, 0x84, 0x88, 0x56, 0x3b, 0xca, 0x75, 0x7f, 0xef), WMI_REDMI},
};
/* Blocks that a vendor's keys need besides the event */
static const uacpi_u8 wmi_dell_descriptor[16] =
    WMI_GUID(0x8d9ddcbcu, 0xa997, 0x11da, 0xb0, 0x12, 0xb6, 0x22, 0xa1, 0xef, 0x54, 0x92);
static const uacpi_u8 wmi_hp_bios[16] =
    WMI_GUID(0x5fb7f034u, 0x2c63, 0x45e9, 0xbe, 0x91, 0x3d, 0x44, 0xe2, 0xc7, 0x07, 0xe4);
static const uacpi_u8 wmi_asus_calls[16] =
    WMI_GUID(0x97845ed0u, 0x4e6d, 0x11de, 0x8a, 0x39, 0x08, 0x00, 0x20, 0x0c, 0x9a, 0x66);
static const uacpi_u8 wmi_huawei_key[16] =
    WMI_GUID(0x39142400u, 0xc6a3, 0x40fa, 0xba, 0xdb, 0x8a, 0x26, 0x52, 0x83, 0x41, 0x00);

struct wmi_block { uacpi_namespace_node *node; char letters[2]; uacpi_u8 flags; };
static struct {
    struct { uacpi_namespace_node *node; uacpi_u8 number, vendor; } event[12];
    unsigned events;
    struct wmi_block dell, hp, asus, huawei;
    uacpi_bool dell_several; /* events in one buffer */
} wmi_keys;

static uacpi_u32 wmi_word(const uacpi_u8 *at) { return at[0] | (uacpi_u32)at[1] << 8; }
static uacpi_u32 wmi_long(const uacpi_u8 *at) { return wmi_word(at) | wmi_word(at + 2) << 16; }
static uacpi_bool wmi_same(const uacpi_u8 *a, const uacpi_u8 *b)
{
    for (unsigned i = 0; i < 16; ++i)
        if (a[i] != b[i]) return UACPI_FALSE;
    return UACPI_TRUE;
}

/* ---- calls into the firmware ----------------------------------------------- */

static void wmi_name(char *name, char first, char second, const char *letters)
{
    name[0] = first; name[1] = second; name[2] = letters[0]; name[3] = letters[1]; name[4] = 0;
}
/* Reads a data block. An expensive one is switched on for that time. */
static uacpi_object *wmi_read(const struct wmi_block *b)
{
    char name[5];
    uacpi_object *out = UACPI_NULL;
    if (!b->node || b->flags & (WMI_BLOCK_METHOD | WMI_BLOCK_EVENT)) return UACPI_NULL;
    wmi_name(name, 'W', 'C', b->letters);
    if (b->flags & WMI_BLOCK_EXPENSIVE) event_call(b->node, name, 1, 1, 0, UACPI_NULL);
    name[1] = 'Q';
    uacpi_object *instance = uacpi_object_create_integer(0);
    if (instance) {
        if (uacpi_eval(b->node, name, &(uacpi_object_array){&instance, 1}, &out) != UACPI_STATUS_OK)
            out = UACPI_NULL;
        uacpi_object_unref(instance);
    }
    name[1] = 'C';
    if (b->flags & WMI_BLOCK_EXPENSIVE) event_call(b->node, name, 1, 0, 0, UACPI_NULL);
    return out;
}
static uacpi_object *wmi_call(const struct wmi_block *b, uacpi_u32 method, const uacpi_u8 *data, uacpi_size length)
{
    char name[5];
    uacpi_object *out = UACPI_NULL;
    if (!b->node || !(b->flags & WMI_BLOCK_METHOD)) return UACPI_NULL;
    wmi_name(name, 'W', 'M', b->letters);
    uacpi_object *args[3] = {
        uacpi_object_create_integer(0), uacpi_object_create_integer(method),
        uacpi_object_create_buffer((uacpi_data_view){.const_bytes = data, .length = length}),
    };
    if (args[0] && args[1] && args[2] &&
        uacpi_eval(b->node, name, &(uacpi_object_array){args, 3}, &out) != UACPI_STATUS_OK)
        out = UACPI_NULL;
    for (unsigned i = 0; i < 3; ++i)
        if (args[i]) uacpi_object_unref(args[i]);
    return out;
}

/* ---- keys ------------------------------------------------------------------ */

#define WMI_KEY 0x1000 /* a key of the keyboard instead of an EVENT_ */
struct wmi_key { uacpi_u32 code; uacpi_u16 meaning; };
static const struct wmi_key wmi_dell_single[] = { /* events of type 0 */
    {0xe005, EVENT_BRIGHTNESS_DOWN}, {0xe006, EVENT_BRIGHTNESS_UP}, {0xe00b, EVENT_DISPLAY},
    {0xe011, EVENT_WIRELESS}, {0, 0}
};
static const struct wmi_key wmi_dell_row[] = { /* events of type 0x10 */
    {0x57, EVENT_BRIGHTNESS_DOWN}, {0x58, EVENT_BRIGHTNESS_UP}, {0x109, WMI_KEY | 0x120},
    {0x150, EVENT_MIC_MUTE}, {0x850, EVENT_FAVORITE}, {0, 0}
};
static const struct wmi_key wmi_hp[] = {
    {0x02, EVENT_BRIGHTNESS_UP}, {0x03, EVENT_BRIGHTNESS_DOWN}, {0x270, EVENT_MIC_MUTE},
    {0x216a, EVENT_SETTINGS}, {0x21a5, EVENT_FAVORITE}, {0x21a8, EVENT_FAVORITE},
    {0x21a9, EVENT_TOUCHPAD}, {0x121a9, EVENT_TOUCHPAD}, {0, 0}
};
static const struct wmi_key wmi_asus[] = {
    {0x2e, EVENT_BRIGHTNESS_DOWN}, {0x2f, EVENT_BRIGHTNESS_UP},
    {0x30, WMI_KEY | 0x130}, {0x31, WMI_KEY | 0x12e}, {0x32, WMI_KEY | 0x120},
    {0x33, EVENT_LOCK}, {0x35, EVENT_LOCK}, {0x38, EVENT_FAVORITE},
    {0x5d, EVENT_WIRELESS}, {0x5e, EVENT_WIRELESS}, {0x5f, EVENT_WIRELESS}, {0x88, EVENT_WIRELESS},
    {0x60, EVENT_TOUCHPAD}, {0x6b, EVENT_TOUCHPAD}, {0x7c, EVENT_MIC_MUTE},
    {0x7d, EVENT_BLUETOOTH}, {0x7e, EVENT_BLUETOOTH}, {0x82, EVENT_CAMERA}, {0x85, EVENT_CAMERA},
    {0x86, EVENT_FAVORITE}, {0xc4, EVENT_KEYBOARD_LIGHT}, {0xc5, EVENT_KEYBOARD_LIGHT},
    {0xc7, EVENT_KEYBOARD_LIGHT}, {0, 0}
};
static const struct wmi_key wmi_acer[] = {
    {0x01, EVENT_WIRELESS}, {0x03, EVENT_WIRELESS}, {0x04, EVENT_WIRELESS}, {0x86, EVENT_WIRELESS},
    {0x12, EVENT_BLUETOOTH}, {0x23, EVENT_FAVORITE}, {0x29, EVENT_FAVORITE}, {0x64, EVENT_DISPLAY},
    {0x82, EVENT_TOUCHPAD}, {0x85, EVENT_TOUCHPAD}, {0x87, EVENT_POWER_BUTTON}, {0, 0}
};
static const struct wmi_key wmi_msi[] = {
    {0xd0, EVENT_BRIGHTNESS_UP}, {0xd1, EVENT_BRIGHTNESS_DOWN}, {0xd2, WMI_KEY | 0x130},
    {0xd3, WMI_KEY | 0x12e}, {0xd4, WMI_KEY | 0x120}, {0, 0}
};
/* Brightness comes from the display device on nearly all of these. */
static const struct wmi_key wmi_huawei[] = {
    {0x284, WMI_KEY | 0x120}, {0x285, WMI_KEY | 0x12e}, {0x286, WMI_KEY | 0x130},
    {0x287, EVENT_MIC_MUTE}, {0x289, EVENT_WIRELESS}, {0x28a, EVENT_SETTINGS}, {0, 0}
};
static const struct wmi_key wmi_lenovo[] = {
    {0x01, EVENT_FAVORITE}, {0x44, EVENT_FAVORITE}, {0x3e, EVENT_MIC_MUTE}, {0x3f, EVENT_WIRELESS},
    {0x29, EVENT_TOUCHPAD}, {0, 0}
};
static const struct wmi_key wmi_lg[] = {
    {0x70, EVENT_SETTINGS}, {0x74, EVENT_TOUCHPAD}, {0x10000000, EVENT_KEYBOARD_LIGHT}, {0, 0}
};
static const struct wmi_key wmi_redmi[] = {
    {0x1b01, EVENT_SETTINGS}, {0x11801, EVENT_FAVORITE}, {0, 0}
};
static void wmi_press(const struct wmi_key *list, uacpi_u32 code)
{
    for (; list->meaning; ++list) {
        if (list->code != code) continue;
        if (list->meaning & WMI_KEY) {
            anyos_firmware_key(list->meaning & 0x1ff);
        } else if (!event_bus.panel || (list->meaning != EVENT_BRIGHTNESS_UP &&
                                        list->meaning != EVENT_BRIGHTNESS_DOWN)) {
            /* A display device in the firmware reports its keys by itself. */
            anyos_power_event(list->meaning, list->meaning == EVENT_POWER_BUTTON ? 0 : code);
        }
        return;
    }
}

/* 16-bit words: how many follow, the type, then the codes */
static void wmi_dell_event(const uacpi_u8 *at, uacpi_size length)
{
    uacpi_size words = length / 2;
    while (words >= 2) {
        uacpi_size used = wmi_word(at) + 1u;
        if (used < 2 || used > words) return;
        uacpi_u32 type = wmi_word(at + 2);
        if (type == 0 && used > 2) wmi_press(wmi_dell_single, wmi_word(at + 4));
        for (uacpi_size i = 2; type == 0x10 && i < used; ++i) wmi_press(wmi_dell_row, wmi_word(at + 2 * i));
        /* Old firmware leaves the rest of an earlier event behind this one. */
        if (!wmi_keys.dell_several) return;
        at += 2 * used;
        words -= used;
    }
}
static void wmi_hp_event(const uacpi_u8 *at, uacpi_size length)
{
    if (length != 8 && length != 16) return;
    uacpi_u32 event = wmi_long(at), key = wmi_long(at + length / 2);
    if (event != 4 && event != 0x1d) return;
    if (event == 4 || !key) {
        /* "SECU", read, the number of the last key, four bytes */
        uacpi_u8 ask[16 + 128] = {'S', 'E', 'C', 'U', 1, 0, 0, 0, 0x0c, 0, 0, 0, 4};
        uacpi_object *obj = wmi_call(&wmi_keys.hp, 2, ask, sizeof ask);
        uacpi_data_view answer;
        key = 0;
        if (!obj) return;
        /* A signature, the result and the data */
        if (uacpi_object_get_buffer(obj, &answer) == UACPI_STATUS_OK && answer.length >= 12 &&
            !wmi_long(answer.const_bytes + 4))
            key = wmi_long(answer.const_bytes + 8);
        uacpi_object_unref(obj);
    }
    wmi_press(wmi_hp, key);
}
static void wmi_number_event(uacpi_u8 vendor, uacpi_u64 value)
{
    if (vendor == WMI_ASUS) wmi_press(wmi_asus, (uacpi_u32)value & 0xffff);
    if (vendor == WMI_MSI) wmi_press(wmi_msi, (uacpi_u32)value);
    if (vendor == WMI_LENOVO) wmi_press(wmi_lenovo, (uacpi_u32)value);
    if (vendor == WMI_LG) wmi_press(wmi_lg, (uacpi_u32)value);
    if (vendor == WMI_HUAWEI) {
        if (value == 0x80) { /* The key itself is in a block. */
            uacpi_object *obj = wmi_read(&wmi_keys.huawei);
            if (!obj) return;
            if (uacpi_object_get_integer(obj, &value) != UACPI_STATUS_OK) value = 0;
            uacpi_object_unref(obj);
        }
        wmi_press(wmi_huawei, (uacpi_u32)value);
    }
}
/* True if the notification belongs to one of the known events. */
static uacpi_bool wmi_notify(uacpi_namespace_node *node, uacpi_u64 number)
{
    for (unsigned i = 0; i < wmi_keys.events; ++i) {
        if (wmi_keys.event[i].node != node || wmi_keys.event[i].number != number) continue;
        uacpi_object *arg = uacpi_object_create_integer(number), *obj = UACPI_NULL;
        if (!arg) return UACPI_TRUE;
        uacpi_status st = uacpi_eval(node, "_WED", &(uacpi_object_array){&arg, 1}, &obj);
        uacpi_object_unref(arg);
        uacpi_u8 vendor = wmi_keys.event[i].vendor;
        /* This event stands for a single key and may come without data. */
        if (vendor == WMI_XIAOMI) anyos_power_event(EVENT_FAVORITE, 0);
        if (st != UACPI_STATUS_OK || !obj) return UACPI_TRUE;
        uacpi_data_view data;
        uacpi_u64 value;
        if (uacpi_object_get_type(obj) == UACPI_OBJECT_INTEGER) {
            if (uacpi_object_get_integer(obj, &value) == UACPI_STATUS_OK) wmi_number_event(vendor, value);
        } else if (uacpi_object_get_buffer(obj, &data) == UACPI_STATUS_OK) {
            if (vendor == WMI_DELL) wmi_dell_event(data.const_bytes, data.length);
            if (vendor == WMI_HP) wmi_hp_event(data.const_bytes, data.length);
            if (vendor == WMI_ACER && data.length == 8 && data.const_bytes[0] == 1)
                wmi_press(wmi_acer, data.const_bytes[1]);
            if (vendor == WMI_REDMI && data.length >= 32) wmi_press(wmi_redmi, wmi_long(data.const_bytes));
        }
        uacpi_object_unref(obj);
        return UACPI_TRUE;
    }
    return UACPI_FALSE;
}

/* ---- search and start ------------------------------------------------------ */

static void wmi_remember(struct wmi_block *to, const uacpi_u8 *guid, uacpi_namespace_node *node, const uacpi_u8 *entry)
{
    if (to->node || !wmi_same(guid, entry)) return;
    *to = (struct wmi_block){node, {(char)entry[16], (char)entry[17]}, entry[19]};
}
static uacpi_bool wmi_device(uacpi_namespace_node *node)
{
    static const char *const ids[] = {"PNP0C14", UACPI_NULL};
    uacpi_object *obj;
    uacpi_data_view list;
    if (!uacpi_device_matches_pnp_id(node, ids)) return UACPI_FALSE;
    if (!usable(node) || uacpi_eval_simple(node, "_WDG", &obj) != UACPI_STATUS_OK || !obj) return UACPI_TRUE;
    if (uacpi_object_get_buffer(obj, &list) == UACPI_STATUS_OK)
        for (uacpi_size at = 0; at + 20 <= list.length; at += 20) {
            const uacpi_u8 *entry = list.const_bytes + at;
            if (!entry[18]) continue; /* no instance */
            wmi_remember(&wmi_keys.dell, wmi_dell_descriptor, node, entry);
            wmi_remember(&wmi_keys.hp, wmi_hp_bios, node, entry);
            wmi_remember(&wmi_keys.asus, wmi_asus_calls, node, entry);
            wmi_remember(&wmi_keys.huawei, wmi_huawei_key, node, entry);
            for (unsigned i = 0; entry[19] & WMI_BLOCK_EVENT && i < sizeof wmi_events / sizeof *wmi_events; ++i)
                if (wmi_same(wmi_events[i].guid, entry) && wmi_keys.events < 12) {
                    wmi_keys.event[wmi_keys.events].node = node;
                    wmi_keys.event[wmi_keys.events].number = entry[16];
                    wmi_keys.event[wmi_keys.events++].vendor = wmi_events[i].vendor;
                }
        }
    uacpi_object_unref(obj);
    return UACPI_TRUE;
}
/* Also after sleep */
static void wmi_start(void)
{
    static const char digits[] = "0123456789ABCDEF";
    for (unsigned i = 0; i < wmi_keys.events; ++i) {
        uacpi_u8 number = wmi_keys.event[i].number, vendor = wmi_keys.event[i].vendor;
        char name[5], letters[2] = {digits[number >> 4], digits[number & 15]};
        uacpi_object *obj = UACPI_NULL;
        wmi_name(name, 'W', 'E', letters);
        event_call(wmi_keys.event[i].node, name, 1, 1, 0, UACPI_NULL); /* often missing */
        if (vendor == WMI_ASUS) {
            static const uacpi_u8 none[24];
            obj = wmi_call(&wmi_keys.asus, 0x54494e49, none, sizeof none); /* "INIT" */
        } else if (vendor == WMI_DELL && (obj = wmi_read(&wmi_keys.dell))) {
            uacpi_data_view data;
            wmi_keys.dell_several = uacpi_object_get_buffer(obj, &data) == UACPI_STATUS_OK &&
                                    data.length >= 12 && wmi_long(data.const_bytes) == 0x4c4c4544 &&
                                    wmi_long(data.const_bytes + 8) != 0;
        }
        if (obj) uacpi_object_unref(obj);
    }
}
