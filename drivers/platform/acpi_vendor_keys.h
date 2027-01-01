/* SPDX-License-Identifier: MIT
 * Special keys on devices of their own: Panasonic (MAT0012 and others),
 * Toshiba and Dynabook (TOS6200 and others), Fujitsu (FUJ02E3) and the button
 * for the radio, which several vendors describe as a separate device.
 *
 * The public Linux drivers panasonic-laptop, toshiba_acpi, fujitsu-laptop,
 * wireless-hotkey, acer-wireless and asus-wireless served as a description of
 * the interfaces. Only keys are read. Lamps, fans, charging and other settings
 * stay as the firmware has them. */

static struct {
    uacpi_namespace_node *panasonic, *toshiba, *fujitsu, *radio[2];
    unsigned radios;
    uacpi_u32 fujitsu_flags;       /* keys that are reported as a flag */
    const char *toshiba_call;      /* the method for settings */
    uacpi_bool toshiba_info, toshiba_queue, toshiba_other_row;
    uacpi_bool panasonic_sleep;    /* the key for sleep reports its press */
} vendor_keys;

/* A method with `count` numbers. The caller releases the result. */
static uacpi_object *vendor_call(uacpi_namespace_node *node, const char *method,
                                 const uacpi_u32 *values, unsigned count)
{
    uacpi_object *args[6] = {UACPI_NULL}, *out = UACPI_NULL;
    uacpi_bool complete = count <= 6;
    for (unsigned i = 0; complete && i < count; ++i)
        complete = (args[i] = uacpi_object_create_integer(values[i])) != UACPI_NULL;
    if (complete && uacpi_eval(node, method, &(uacpi_object_array){args, count}, &out) != UACPI_STATUS_OK)
        out = UACPI_NULL;
    for (unsigned i = 0; i < 6; ++i)
        if (args[i]) uacpi_object_unref(args[i]);
    return out;
}
static uacpi_bool vendor_has(uacpi_namespace_node *node, const char *method)
{
    uacpi_namespace_node *found;
    return uacpi_namespace_node_find(node, method, &found) == UACPI_STATUS_OK;
}

/* ---- Panasonic --------------------------------------------------------------- */

/* Volume and mute (4 to 6) also arrive through the keyboard on some of these.
 * They are left out here, or they would count twice. */
static const struct wmi_key panasonic_row[] = {
    {1, EVENT_BRIGHTNESS_DOWN}, {2, EVENT_BRIGHTNESS_UP}, {3, EVENT_DISPLAY},
    {7, EVENT_SLEEP_BUTTON}, {10, EVENT_SLEEP_BUTTON}, {0, 0}
};
static void panasonic_key(void)
{
    uacpi_u32 value = (uacpi_u32)event_integer(vendor_keys.panasonic, "HINF", 0), key = value & 0x7f;
    uacpi_bool down = (value & 0x80) != 0;
    if (key == 7 || key == 10) {
        /* Some firmware only reports that this key was released. */
        if (down) vendor_keys.panasonic_sleep = UACPI_TRUE;
        else if (!vendor_keys.panasonic_sleep) down = UACPI_TRUE;
    }
    if (down) wmi_press(panasonic_row, key);
}

/* ---- Toshiba, Dynabook --------------------------------------------------------- */

enum {
    TOSHIBA_GET = 0xfe00, TOSHIBA_SET = 0xff00, TOSHIBA_OPEN = 0xf100, TOSHIBA_CLOSE = 0xf200,
    TOSHIBA_READ = 0xf300, TOSHIBA_QUEUE = 0x16, TOSHIBA_KEYS = 0x1e, TOSHIBA_SYSTEM = 0xc000,
    TOSHIBA_ROW = 0x522, TOSHIBA_FAILED = 0x1000, TOSHIBA_UNKNOWN = 0x8000, TOSHIBA_EMPTY = 0x8c00,
};
static const struct wmi_key toshiba_row[] = {
    {0x101, WMI_KEY | 0x120}, {0x12c, EVENT_KEYBOARD_LIGHT}, {0x13b, EVENT_LOCK},
    {0x13d, EVENT_SLEEP_BUTTON}, {0x13e, EVENT_SLEEP_BUTTON}, {0x13f, EVENT_DISPLAY},
    {0x140, EVENT_BRIGHTNESS_DOWN}, {0x141, EVENT_BRIGHTNESS_UP}, {0x142, EVENT_WIRELESS},
    {0x143, EVENT_TOUCHPAD}, {0xb05, EVENT_FAVORITE}, {0xb30, WMI_KEY | 0x124},
    {0xb31, WMI_KEY | 0x110}, {0xb32, WMI_KEY | 0x119}, {0xb33, WMI_KEY | 0x122}, {0, 0}
};
/* Keyboards whose row of function keys can be switched */
static const struct wmi_key toshiba_other_row[] = {
    {0x12c, EVENT_KEYBOARD_LIGHT}, {0x13c, EVENT_BRIGHTNESS_DOWN}, {0x13d, EVENT_BRIGHTNESS_UP},
    {0x13e, EVENT_DISPLAY}, {0x13f, EVENT_TOUCHPAD}, {0x157, WMI_KEY | 0x120}, {0x158, EVENT_WIRELESS}, {0, 0}
};
/* Six numbers there and back. The first one of the answer is the result. */
static uacpi_u32 toshiba_ask(uacpi_u32 action, uacpi_u32 what, uacpi_u32 value, unsigned word, uacpi_u32 *answer)
{
    const uacpi_u32 in[6] = {action, what, value};
    uacpi_u32 result = TOSHIBA_FAILED;
    uacpi_object_array list;
    uacpi_u64 number;
    uacpi_object *obj = vendor_keys.toshiba_call
        ? vendor_call(vendor_keys.toshiba, vendor_keys.toshiba_call, in, 6) : UACPI_NULL;
    if (!obj) return result;
    if (uacpi_object_get_package(obj, &list) == UACPI_STATUS_OK && list.count > word &&
        uacpi_object_get_integer(list.objects[0], &number) == UACPI_STATUS_OK) {
        result = (uacpi_u32)number;
        if (answer) {
            if (uacpi_object_get_integer(list.objects[word], &number) == UACPI_STATUS_OK) *answer = (uacpi_u32)number;
            else result = TOSHIBA_FAILED;
        }
    }
    uacpi_object_unref(obj);
    return result;
}
static void toshiba_key(uacpi_u32 key)
{
    /* Released keys have bit 7 and are in neither list. */
    wmi_press(vendor_keys.toshiba_other_row ? toshiba_other_row : toshiba_row, key);
}
static void toshiba_keys(void)
{
    if (vendor_keys.toshiba_info) {
        toshiba_key((uacpi_u32)event_integer(vendor_keys.toshiba, "INFO", 0));
        return;
    }
    for (unsigned i = 0, failed = 0; vendor_keys.toshiba_queue && i < 32 && failed < 3; ++i) {
        uacpi_u32 key = 0, result = toshiba_ask(TOSHIBA_GET, TOSHIBA_QUEUE, 0, 2, &key);
        if (result == TOSHIBA_EMPTY) return;
        if (!result) {
            toshiba_key(key);
            continue;
        }
        ++failed;
        /* It switches itself off now and then. */
        if (result == TOSHIBA_UNKNOWN) toshiba_ask(TOSHIBA_SET, TOSHIBA_QUEUE, 1, 0, UACPI_NULL);
    }
}
static void toshiba_start(void)
{
    uacpi_namespace_node *node = vendor_keys.toshiba;
    uacpi_u32 result, kind = 0, row;
    vendor_keys.toshiba_call = vendor_has(node, "GHCI") ? "GHCI" : vendor_has(node, "SPFC") ? "SPFC" : UACPI_NULL;
    vendor_keys.toshiba_info = vendor_keys.toshiba_queue = vendor_keys.toshiba_other_row = UACPI_FALSE;
    if (!vendor_keys.toshiba_call || uacpi_execute(node, "ENAB", UACPI_NULL) != UACPI_STATUS_OK) return;
    result = toshiba_ask(TOSHIBA_SET, TOSHIBA_KEYS, 9, 0, UACPI_NULL);
    if (result == TOSHIBA_FAILED || result == TOSHIBA_UNKNOWN) return;
    /* Which row of keys it has. Some firmware knows no opening and closing. */
    result = toshiba_ask(TOSHIBA_OPEN, 0, 0, 0, UACPI_NULL);
    if (result == 0x44 || result == 0x8100 || result == TOSHIBA_UNKNOWN) {
        uacpi_u32 found = toshiba_ask(TOSHIBA_READ, TOSHIBA_ROW, 0, 2, &row);
        toshiba_ask(TOSHIBA_CLOSE, 0, 0, 0, UACPI_NULL);
        if (toshiba_ask(TOSHIBA_GET, TOSHIBA_SYSTEM, 3, 3, &kind)) kind = 0;
        vendor_keys.toshiba_other_row = found <= 1 && kind != 0x10;
    }
    vendor_keys.toshiba_info = vendor_has(node, "INFO");
    vendor_keys.toshiba_queue =
        !vendor_keys.toshiba_info && !toshiba_ask(TOSHIBA_SET, TOSHIBA_QUEUE, 1, 0, UACPI_NULL);
}

/* ---- Fujitsu ------------------------------------------------------------------- */

#define FUJITSU_FLAGS (1u << 5 | 1u << 26 | 1u << 29)
static const struct wmi_key fujitsu_row[] = {
    {0x410, EVENT_FAVORITE}, {0x411, EVENT_FAVORITE}, {0x412, EVENT_FAVORITE}, {0x413, EVENT_FAVORITE},
    {0x420, EVENT_WIRELESS}, {1u << 5, EVENT_WIRELESS}, {1u << 26, EVENT_TOUCHPAD},
    {1u << 29, EVENT_MIC_MUTE}, {0, 0}
};
/* Zero also if the firmware does not know the call */
static uacpi_u32 fujitsu_ask(uacpi_u32 function, uacpi_u32 action)
{
    const uacpi_u32 in[4] = {function, action};
    uacpi_u64 value = 0;
    uacpi_object *obj = vendor_call(vendor_keys.fujitsu, "FUNC", in, 4);
    if (!obj) return 0;
    if (uacpi_object_get_integer(obj, &value) != UACPI_STATUS_OK || (uacpi_u32)value == 0x80000000u) value = 0;
    uacpi_object_unref(obj);
    return (uacpi_u32)value;
}
/* Presses wait in a queue. A release has no number. */
static void fujitsu_keys(uacpi_bool report)
{
    uacpi_u32 entry;
    for (unsigned i = 0; i < 100 && (entry = fujitsu_ask(0x1002, 1)) != 0; ++i)
        if (report) wmi_press(fujitsu_row, entry & 0x4ff);
    if (!vendor_keys.fujitsu_flags) return;
    uacpi_u32 flags = fujitsu_ask(0x1000, 1) & vendor_keys.fujitsu_flags;
    for (unsigned bit = 0; report && bit < 32; ++bit)
        if (flags >> bit & 1) wmi_press(fujitsu_row, 1u << bit);
}

/* ---- search, start and notifications --------------------------------------------- */

static uacpi_bool vendor_device(uacpi_namespace_node *node)
{
    static const char *const panasonic[] = {"MAT0012", "MAT0013", "MAT0018", "MAT0019", UACPI_NULL};
    static const char *const toshiba[] = {"TOS6200", "TOS6207", "TOS6208", "TOS1900", UACPI_NULL};
    static const char *const fujitsu[] = {"FUJ02E3", UACPI_NULL};
    static const char *const radio[] = {
        "HPQ6001", "WSTADEF", "AMDI0051", "LGEX0815", "10251229", "ATK4001", "ATK4002", UACPI_NULL
    };
    uacpi_namespace_node **to;
    if (uacpi_device_matches_pnp_id(node, panasonic)) to = &vendor_keys.panasonic;
    else if (uacpi_device_matches_pnp_id(node, toshiba)) to = &vendor_keys.toshiba;
    else if (uacpi_device_matches_pnp_id(node, fujitsu)) to = &vendor_keys.fujitsu;
    else if (uacpi_device_matches_pnp_id(node, radio)) {
        if (vendor_keys.radios < 2 && usable(node)) vendor_keys.radio[vendor_keys.radios++] = node;
        return UACPI_TRUE;
    } else return UACPI_FALSE;
    if (!*to && usable(node)) *to = node;
    return UACPI_TRUE;
}
/* Also after sleep */
static void vendor_start(void)
{
    /* With this event the methods of a Toshiba are known to be faulty. */
    for (unsigned i = 0; i < wmi_keys.events; ++i)
        if (wmi_keys.event[i].vendor == WMI_HUAWEI) vendor_keys.toshiba = UACPI_NULL;
    if (vendor_keys.toshiba) toshiba_start();
    if (vendor_keys.fujitsu) {
        vendor_keys.fujitsu_flags = fujitsu_ask(0x1000, 0) & FUJITSU_FLAGS;
        fujitsu_keys(UACPI_FALSE); /* from before the start */
    }
}
static uacpi_bool vendor_notify(uacpi_namespace_node *node, uacpi_u64 number)
{
    for (unsigned i = 0; i < vendor_keys.radios; ++i)
        if (node == vendor_keys.radio[i]) {
            static const char *const asus[] = {"ATK4001", "ATK4002", UACPI_NULL};
            if (number == (uacpi_device_matches_pnp_id(node, asus) ? 0x88u : 0x80u))
                anyos_power_event(EVENT_WIRELESS, 0);
            return UACPI_TRUE;
        }
    if (node != vendor_keys.panasonic && node != vendor_keys.toshiba && node != vendor_keys.fujitsu)
        return UACPI_FALSE;
    if (number == 0x80) {
        if (node == vendor_keys.panasonic) panasonic_key();
        else if (node == vendor_keys.toshiba) toshiba_keys();
        else fujitsu_keys(UACPI_TRUE);
    }
    return UACPI_TRUE;
}
static uacpi_bool vendor_found(void)
{
    return vendor_keys.panasonic || vendor_keys.toshiba || vendor_keys.fujitsu || vendor_keys.radios;
}
