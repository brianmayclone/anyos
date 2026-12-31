/* SPDX-License-Identifier: MIT
 * Keys that Intel's interfaces for buttons report: "HID event filter" (INT33D5
 * and its successors) and "virtual buttons" (INT33D6). Many notebooks of Dell,
 * HP and others use them for brightness, volume and the radio switch.
 *
 * The public Linux drivers intel-hid and intel-vbtn served as a description of
 * the interface. The position of a convertible is not evaluated: several
 * notebooks report it wrongly, and nothing in anyOS depends on it. */

/* A key of the keyboard, pressed and released. Bit 8: with the prefix E0. */
extern void anyos_firmware_key(uacpi_u32 scancode);

enum { /* functions of the _DSM, each also a method of its own */
    HID_LOAD = 1, HID_MODE = 2, HID_ENABLE = 3, HID_KEY = 4, HID_ARRAY_ENABLE = 6,
    HID_FEATURES = 7, HID_FEATURES_2 = 9,
};
static struct {
    uacpi_namespace_node *filter, *buttons;
    uacpi_u32 functions; /* that _DSM offers */
    uacpi_bool filter_on, array, buttons_on;
} intel_keys;

/* Calls _DSM. Without `value` the package of arguments is empty. */
static uacpi_status hid_dsm(uacpi_u32 function, const uacpi_u64 *value, uacpi_object **out)
{
    /* eeec56b3-4442-408f-a792-4edd4d758054 */
    static const uacpi_u8 guid[] = {
        0xb3, 0x56, 0xec, 0xee, 0x42, 0x44, 0x8f, 0x40,
        0xa7, 0x92, 0x4e, 0xdd, 0x4d, 0x75, 0x80, 0x54
    };
    uacpi_object *number = value ? uacpi_object_create_integer(*value) : UACPI_NULL;
    uacpi_object *args[4] = {
        uacpi_object_create_buffer((uacpi_data_view){.const_bytes = guid, .length = sizeof guid}),
        uacpi_object_create_integer(1),
        uacpi_object_create_integer(function),
        uacpi_object_create_package((uacpi_object_array){.objects = &number, .count = number ? 1 : 0}),
    };
    uacpi_status st = UACPI_STATUS_OUT_OF_MEMORY;
    *out = UACPI_NULL;
    if (args[0] && args[1] && args[2] && args[3] && (number || !value))
        st = uacpi_eval(intel_keys.filter, "_DSM", &(uacpi_object_array){args, 4}, out);
    for (unsigned i = 0; i < 4; ++i)
        if (args[i]) uacpi_object_unref(args[i]);
    if (number) uacpi_object_unref(number);
    return st == UACPI_STATUS_OK && !*out ? UACPI_STATUS_NOT_FOUND : st;
}
static uacpi_bool hid_read(uacpi_u32 function, const char *method, uacpi_u64 *value)
{
    uacpi_object *obj;
    if (intel_keys.functions >> function & 1 && hid_dsm(function, UACPI_NULL, &obj) == UACPI_STATUS_OK) {
        uacpi_status st = uacpi_object_get_integer(obj, value);
        uacpi_object_unref(obj);
        if (st == UACPI_STATUS_OK) return UACPI_TRUE;
    }
    return uacpi_eval_simple_integer(intel_keys.filter, method, value) == UACPI_STATUS_OK;
}
static uacpi_bool hid_write(uacpi_u32 function, const char *method, uacpi_u64 value)
{
    uacpi_object *obj;
    if (intel_keys.functions >> function & 1 && hid_dsm(function, &value, &obj) == UACPI_STATUS_OK) {
        uacpi_object_unref(obj);
        return UACPI_TRUE;
    }
    return event_call(intel_keys.filter, method, 1, value, 0, UACPI_NULL) == UACPI_STATUS_OK;
}

static void hid_filter_start(void)
{
    uacpi_object *obj;
    uacpi_data_view bits;
    uacpi_u64 value;
    intel_keys.functions = 0;
    intel_keys.filter_on = intel_keys.array = UACPI_FALSE;
    if (hid_dsm(0, UACPI_NULL, &obj) == UACPI_STATUS_OK) {
        if (uacpi_object_get_buffer(obj, &bits) == UACPI_STATUS_OK)
            for (uacpi_size i = 0; i < bits.length && i < 2; ++i)
                intel_keys.functions |= (uacpi_u32)bits.const_bytes[i] << 8 * i;
        uacpi_object_unref(obj);
    }
    /* Only the simple mode is known: a notification, then the number of the key. */
    if (!hid_read(HID_MODE, "HDMM", &value) || value) return;
    if (!hid_write(HID_ENABLE, "HDSM", 1)) return;
    intel_keys.filter_on = UACPI_TRUE;
    intel_keys.array = (hid_read(HID_FEATURES_2, "HEBC", &value) && value & 0x60000) ||
                       (hid_read(HID_FEATURES, "HEBC", &value) && value & 0x20000);
    if (intel_keys.array && uacpi_eval_simple_integer(intel_keys.filter, "BTNC", &value) == UACPI_STATUS_OK)
        hid_write(HID_ARRAY_ENABLE, "BTNE", value);
    /* Some computers without separate buttons need this for their keys, too. */
    hid_read(HID_LOAD, "BTNL", &value);
}
/* Also after sleep, when the firmware may have forgotten it. */
static void intel_keys_start(void)
{
    if (intel_keys.filter) hid_filter_start();
    if (intel_keys.buttons)
        intel_keys.buttons_on = uacpi_execute_simple(intel_keys.buttons, "VBDL") == UACPI_STATUS_OK;
}
static uacpi_bool intel_keys_device(uacpi_namespace_node *node)
{
    static const char *const filters[] = {
        "INT33D5", "INTC1051", "INTC1054", "INTC1070", "INTC1076", "INTC1077", "INTC1078",
        "INTC107B", "INTC10CB", "INTC10CC", "INTC10F1", "INTC10F2", UACPI_NULL
    };
    static const char *const buttons[] = {"INT33D6", UACPI_NULL};
    if (uacpi_device_matches_pnp_id(node, filters)) {
        if (!intel_keys.filter && usable(node)) intel_keys.filter = node;
    } else if (uacpi_device_matches_pnp_id(node, buttons)) {
        if (!intel_keys.buttons && usable(node)) intel_keys.buttons = node;
    } else {
        return UACPI_FALSE;
    }
    return UACPI_TRUE;
}

/* Separate buttons. An even number is a press, the next odd one its release. */
static void intel_button(uacpi_u64 value, uacpi_u64 power)
{
    if (value == power) anyos_power_event(EVENT_POWER_BUTTON, 0);
    else if (value == 0xc2) anyos_firmware_key(0x15b);
    else if (value == 0xc4) anyos_firmware_key(0x130);
    else if (value == 0xc6) anyos_firmware_key(0x12e);
}
/* True if the notification came from one of the two devices. */
static uacpi_bool intel_keys_notify(uacpi_namespace_node *node, uacpi_u64 value)
{
    if (node == intel_keys.buttons) {
        if (intel_keys.buttons_on) intel_button(value, 0xc0);
        return UACPI_TRUE;
    }
    if (node != intel_keys.filter) return UACPI_FALSE;
    if (!intel_keys.filter_on) return UACPI_TRUE;
    if (value != 0xc0) {
        /* The power button comes this way even without the other buttons. */
        if (intel_keys.array || value == 0xce) intel_button(value, 0xce);
        return UACPI_TRUE;
    }
    uacpi_u64 key;
    if (!hid_read(HID_KEY, "HDEM", &key)) return UACPI_TRUE;
    switch (key) {
    case 3: anyos_firmware_key(0x45); break;
    case 4: anyos_firmware_key(0x147); break;
    case 5: anyos_firmware_key(0x14f); break;
    case 6: anyos_firmware_key(0x149); break;
    case 7: anyos_firmware_key(0x151); break;
    case 8: anyos_power_event(EVENT_WIRELESS, 8); break;
    case 9: anyos_power_event(EVENT_POWER_BUTTON, 0); break;
    case 11: anyos_power_event(EVENT_SLEEP_BUTTON, 0); break;
    case 16: anyos_firmware_key(0x120); break;
    case 17: anyos_firmware_key(0x130); break;
    case 18: anyos_firmware_key(0x12e); break;
    case 19: anyos_power_event(EVENT_BRIGHTNESS_UP, 19); break;
    case 20: anyos_power_event(EVENT_BRIGHTNESS_DOWN, 20); break;
    case 0: break;
    default: anyos_power_event(EVENT_UNKNOWN, (uacpi_u32)key); break;
    }
    return UACPI_TRUE;
}
