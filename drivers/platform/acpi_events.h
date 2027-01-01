/* SPDX-License-Identifier: MIT
 * Events of the firmware: buttons, lid, power adapter, battery and special
 * keys. The interrupt only queues work. Every method runs on the power worker,
 * the sole user of the namespace after discovery.
 *
 * Key codes of vendors follow the public Linux drivers thinkpad_acpi and
 * ideapad-laptop as a description of the interface. */
#include <uacpi/notify.h>
#include <uacpi/internal/event.h>

/* Shared with kernel/src/arch/x86/acpi_pm/events.rs */
enum {
    EVENT_POWER_BUTTON = 1, EVENT_SLEEP_BUTTON, EVENT_LID, EVENT_ADAPTER, EVENT_BATTERY,
    EVENT_BRIGHTNESS_UP, EVENT_BRIGHTNESS_DOWN, EVENT_MIC_MUTE, EVENT_WIRELESS, EVENT_DISPLAY,
    EVENT_SETTINGS, EVENT_BLUETOOTH, EVENT_FAVORITE, EVENT_TOUCHPAD, EVENT_CAMERA,
    EVENT_LOCK, EVENT_KEYBOARD_LIGHT, EVENT_UNKNOWN,
    EVENT_SPEEDS, /* only for the kernel */
};
extern void anyos_power_event(uacpi_u32 kind, uacpi_u32 value);
extern void anyos_connect_sci(void);
/* The query command of the controller. Zero means nothing is waiting. */
extern uacpi_u32 anyos_ec_query(void);
/* Counts a press of the power button (0) or the sleep button (1). */
extern void anyos_event_button(uacpi_u32 sleep);

#define LEVELS 32
static struct {
    uacpi_namespace_node *lid, *hotkeys, *ideapad, *panel;
    uacpi_u32 level[LEVELS];
    unsigned levels, current;
    uacpi_u32 hotkey_version;
    uacpi_u16 ec_gpe;
    uacpi_bool ec_events, running;
} event_bus;

static uacpi_u64 event_integer(uacpi_namespace_node *node, const char *method, uacpi_u64 missing)
{
    uacpi_u64 value;
    return uacpi_eval_simple_integer(node, method, &value) == UACPI_STATUS_OK ? value : missing;
}
/* A method with up to two numbers. The result is optional. */
static uacpi_status event_call(uacpi_namespace_node *node, const char *method,
                               unsigned count, uacpi_u64 a, uacpi_u64 b, uacpi_u64 *out)
{
    uacpi_object *arg[2] = {uacpi_object_create_integer(a), uacpi_object_create_integer(b)};
    uacpi_status st = UACPI_STATUS_OUT_OF_MEMORY;
    if (arg[0] && arg[1]) {
        uacpi_object_array args = {.objects = arg, .count = count};
        st = out ? uacpi_eval_integer(node, method, &args, out)
                 : uacpi_execute(node, method, &args);
    }
    for (unsigned i = 0; i < 2; ++i)
        if (arg[i]) uacpi_object_unref(arg[i]);
    return st;
}

/* ---- display brightness -------------------------------------------------- */

/* _BCL lists two defaults and then every level of the panel. */
static void panel_levels(uacpi_namespace_node *node)
{
    uacpi_object *obj;
    uacpi_object_array list;
    if (event_bus.panel || uacpi_eval_simple_package(node, "_BCL", &obj) != UACPI_STATUS_OK) return;
    if (uacpi_object_get_package(obj, &list) == UACPI_STATUS_OK && list.count > 3) {
        unsigned n = 0;
        for (uacpi_size i = 2; i < list.count && n < LEVELS; ++i) {
            uacpi_u64 v;
            if (uacpi_object_get_integer(list.objects[i], &v) != UACPI_STATUS_OK || v > 100) continue;
            unsigned at = 0;
            while (at < n && event_bus.level[at] < v) ++at;
            if (at < n && event_bus.level[at] == v) continue;
            for (unsigned k = n; k > at; --k) event_bus.level[k] = event_bus.level[k - 1];
            event_bus.level[at] = (uacpi_u32)v;
            ++n;
        }
        if (n > 1) {
            event_bus.panel = node;
            event_bus.levels = n;
        }
    }
    uacpi_object_unref(obj);
}
/* Percent now, or POWER_UNKNOWN without a panel in the firmware */
uacpi_u32 anyos_panel_level(void)
{
    if (!event_bus.panel) return POWER_UNKNOWN;
    uacpi_u64 now = event_integer(event_bus.panel, "_BQC", event_bus.level[event_bus.current]);
    for (unsigned i = 0; i < event_bus.levels; ++i)
        if (event_bus.level[i] <= now) event_bus.current = i;
    return event_bus.level[event_bus.current];
}
uacpi_u32 anyos_panel_set(uacpi_u32 percent)
{
    if (!event_bus.panel) return 0;
    unsigned best = 0;
    for (unsigned i = 0; i < event_bus.levels; ++i)
        if (event_bus.level[i] <= percent) best = i;
    if (event_call(event_bus.panel, "_BCM", 1, event_bus.level[best], 0, UACPI_NULL) != UACPI_STATUS_OK)
        return 0;
    event_bus.current = best;
    return 1;
}

/* ---- ThinkPad ------------------------------------------------------------- */

/* The keys arrive as numbers from MHKP until it returns zero. */
static void thinkpad_keys(void)
{
    for (unsigned i = 0; i < 16; ++i) {
        uacpi_u64 key = event_integer(event_bus.hotkeys, "MHKP", 0);
        uacpi_u32 kind = EVENT_UNKNOWN;
        switch (key) {
        case 0: return;
        case 0x1002: kind = EVENT_LOCK; break;
        case 0x1004: kind = EVENT_SLEEP_BUTTON; break;
        case 0x1005: kind = EVENT_WIRELESS; break;
        case 0x1007: kind = EVENT_DISPLAY; break;
        case 0x1009: kind = EVENT_TOUCHPAD; break;
        case 0x1010: kind = EVENT_BRIGHTNESS_UP; break;
        case 0x1011: kind = EVENT_BRIGHTNESS_DOWN; break;
        case 0x1012: kind = EVENT_KEYBOARD_LIGHT; break;
        case 0x101b: kind = EVENT_MIC_MUTE; break;
        case 0x101d: kind = EVENT_SETTINGS; break;
        case 0x1311: kind = EVENT_FAVORITE; break;
        case 0x1314: kind = EVENT_BLUETOOTH; break;
        case 0x5001: anyos_power_event(EVENT_LID, 0); continue;
        case 0x5002: anyos_power_event(EVENT_LID, 1); continue;
        case 0x6040: anyos_power_event(EVENT_ADAPTER, 0); continue;
        default: break;
        }
        anyos_power_event(kind, (uacpi_u32)key);
    }
}
static void thinkpad_start(void)
{
    uacpi_namespace_node *node = event_bus.hotkeys;
    uacpi_u64 mask = 0, version = event_integer(node, "MHKV", 0);
    event_bus.hotkey_version = (uacpi_u32)version;
    /* Interface 2 has several groups of keys. The first are the usual ones. */
    uacpi_status st = version >> 8 >= 2 ? event_call(node, "MHKA", 1, 1, 0, &mask)
                                        : uacpi_eval_simple_integer(node, "MHKA", &mask);
    if (st != UACPI_STATUS_OK) mask = 0;
    for (unsigned key = 0; key < 32; ++key)
        if (mask >> key & 1) event_call(node, "MHKM", 2, key + 1, 1, UACPI_NULL);
    event_call(node, "MHKC", 1, 1, 0, UACPI_NULL);
}

/* ---- IdeaPad, LOQ, Legion --------------------------------------------------- */

static uacpi_bool ideapad_read(uacpi_u32 command, uacpi_u32 *value)
{
    uacpi_u64 busy, low, high;
    if (event_call(event_bus.ideapad, "VPCW", 2, 1, command, UACPI_NULL) != UACPI_STATUS_OK ||
        event_call(event_bus.ideapad, "VPCW", 2, 0, 0, UACPI_NULL) != UACPI_STATUS_OK)
        return UACPI_FALSE;
    for (unsigned i = 0; i < 100; ++i) {
        if (event_call(event_bus.ideapad, "VPCR", 1, 1, 0, &busy) != UACPI_STATUS_OK) return UACPI_FALSE;
        if (!busy) {
            if (event_call(event_bus.ideapad, "VPCR", 1, 0, 0, &low) != UACPI_STATUS_OK ||
                event_call(event_bus.ideapad, "VPCR", 1, 2, 0, &high) != UACPI_STATUS_OK)
                return UACPI_FALSE;
            *value = (uacpi_u32)(low | high << 8);
            return UACPI_TRUE;
        }
        uacpi_kernel_sleep(5);
    }
    return UACPI_FALSE;
}
static void ideapad_keys(void)
{
    uacpi_u32 bits, more = 0;
    if (!ideapad_read(0x10, &bits)) return;
    ideapad_read(0x1a, &more);
    bits |= more << 16;
    static const uacpi_u8 kinds[32] = {
        [5] = EVENT_TOUCHPAD, [6] = EVENT_DISPLAY, [7] = EVENT_CAMERA, [8] = EVENT_MIC_MUTE,
        [13] = EVENT_WIRELESS, [16] = EVENT_FAVORITE,
    };
    for (unsigned i = 0; i < 32; ++i)
        if (bits >> i & 1 && kinds[i]) anyos_power_event(kinds[i], i);
}

#include "acpi_intel_buttons.h"
#include "acpi_wmi_keys.h"
#include "acpi_vendor_keys.h"

/* ---- notifications and buttons --------------------------------------------- */

static uacpi_status event_notify(uacpi_handle unused, uacpi_namespace_node *node, uacpi_u64 value)
{
    static const char *power[] = {"PNP0C0C", UACPI_NULL}, *sleep[] = {"PNP0C0E", UACPI_NULL};
    (void)unused;
    if (node == event_bus.lid) {
        anyos_power_event(EVENT_LID, event_integer(node, "_LID", 1) != 0);
        return UACPI_STATUS_OK;
    }
    if (intel_keys_notify(node, value) || wmi_notify(node, value) || vendor_notify(node, value))
        return UACPI_STATUS_OK;
    if (node == event_bus.hotkeys) {
        thinkpad_keys();
        return UACPI_STATUS_OK;
    }
    if (node == event_bus.ideapad) {
        ideapad_keys();
        return UACPI_STATUS_OK;
    }
    for (unsigned i = 0; i < power_bus.adapters; ++i)
        if (node == power_bus.adapter[i]) {
            anyos_power_event(EVENT_ADAPTER, 0);
            return UACPI_STATUS_OK;
        }
    for (unsigned i = 0; i < power_bus.batteries; ++i)
        if (node == power_bus.battery[i]) {
            /* 0x81: another battery or another full capacity */
            if (value == 0x81) power_bus.info[i].samples = 0;
            anyos_power_event(EVENT_BATTERY, i);
            return UACPI_STATUS_OK;
        }
    /* 0x80 is a press. 2 comes when the button woke the computer. */
    if (value == 0x80 && uacpi_device_matches_pnp_id(node, power))
        anyos_power_event(EVENT_POWER_BUTTON, 0);
    else if (value == 0x80 && uacpi_device_matches_pnp_id(node, sleep))
        anyos_power_event(EVENT_SLEEP_BUTTON, 0);
    else if (value == 0x80 && speed_node(node))
        anyos_power_event(EVENT_SPEEDS, 0);
    else if (value == 0x86)
        anyos_power_event(EVENT_BRIGHTNESS_UP, 0x86);
    else if (value == 0x87)
        anyos_power_event(EVENT_BRIGHTNESS_DOWN, 0x87);
    return UACPI_STATUS_OK;
}
static void button_work(uacpi_handle kind)
{
    anyos_power_event((uacpi_u32)(uacpi_uintptr)kind, 0);
}
static uacpi_interrupt_ret button(uacpi_handle kind)
{
    anyos_event_button((uacpi_uintptr)kind == EVENT_SLEEP_BUTTON);
    uacpi_kernel_schedule_work(UACPI_WORK_NOTIFICATION, UACPI_NULL, button_work, kind);
    return UACPI_INTERRUPT_HANDLED;
}

/* ---- embedded controller --------------------------------------------------- */

static void ec_work(uacpi_handle unused)
{
    (void)unused;
    for (unsigned i = 0; i < 32; ++i) {
        uacpi_u32 query = anyos_ec_query();
        if (!query || query > 255) break;
        char name[5] = "_Q00";
        name[2] = "0123456789ABCDEF"[query >> 4];
        name[3] = "0123456789ABCDEF"[query & 15];
        uacpi_execute_simple(power_bus.ec, name);
    }
    uacpi_finish_handling_gpe(UACPI_NULL, event_bus.ec_gpe);
}
static uacpi_interrupt_ret ec_event(uacpi_handle unused, uacpi_namespace_node *device, uacpi_u16 index)
{
    (void)unused; (void)device; (void)index;
    uacpi_kernel_schedule_work(UACPI_WORK_GPE_EXECUTION, UACPI_NULL, ec_work, UACPI_NULL);
    return UACPI_INTERRUPT_HANDLED;
}

static uacpi_iteration_decision event_device(void *unused, uacpi_namespace_node *node, uacpi_u32 depth)
{
    static const char *lids[] = {"PNP0C0D", UACPI_NULL};
    static const char *thinkpads[] = {"IBM0068", "LEN0068", "LEN0268", UACPI_NULL};
    static const char *ideapads[] = {"VPC2004", UACPI_NULL};
    (void)unused; (void)depth;
    if (uacpi_device_matches_pnp_id(node, lids)) {
        if (!event_bus.lid && usable(node)) event_bus.lid = node;
    } else if (uacpi_device_matches_pnp_id(node, thinkpads)) {
        if (!event_bus.hotkeys && usable(node)) event_bus.hotkeys = node;
    } else if (uacpi_device_matches_pnp_id(node, ideapads)) {
        if (!event_bus.ideapad && usable(node)) event_bus.ideapad = node;
    } else if (!intel_keys_device(node) && !wmi_device(node) && !vendor_device(node)) {
        panel_levels(node);
    }
    return UACPI_ITERATION_DECISION_CONTINUE;
}

/* 1 closed, 2 open, 0 without a lid */
uacpi_u32 anyos_lid_state(void)
{
    if (!event_bus.lid) return 0;
    return event_integer(event_bus.lid, "_LID", 1) ? 2 : 1;
}

/* After anyos_power_init. From now on the firmware talks to anyOS and no
 * longer handles its events by itself. */
uacpi_u32 anyos_events_start(void)
{
    if (event_bus.running || !power_bus.retained) return event_bus.running;
    uacpi_set_interrupt_model(UACPI_INTERRUPT_MODEL_IOAPIC);
    if (uacpi_enter_acpi_mode() != UACPI_STATUS_OK) return 0;
    if (uacpi_namespace_initialize() != UACPI_STATUS_OK) return 0;
    if (uacpi_namespace_for_each_child(uacpi_namespace_root(), event_device, UACPI_NULL,
            UACPI_OBJECT_DEVICE_BIT, 64, UACPI_NULL) != UACPI_STATUS_OK)
        return 0;
    if (uacpi_install_notify_handler(uacpi_namespace_root(), event_notify, UACPI_NULL) != UACPI_STATUS_OK)
        return 0;
    uacpi_u64 gpe;
    if (power_bus.ec_ready && uacpi_eval_simple_integer(power_bus.ec, "_GPE", &gpe) == UACPI_STATUS_OK &&
        gpe < 0x100) {
        event_bus.ec_gpe = (uacpi_u16)gpe;
        event_bus.ec_events =
            uacpi_install_gpe_handler(UACPI_NULL, event_bus.ec_gpe, UACPI_GPE_TRIGGERING_EDGE,
                                      ec_event, UACPI_NULL) == UACPI_STATUS_OK;
    }
    /* Not every computer has these. Notebooks often use devices instead. */
    uacpi_install_fixed_event_handler(UACPI_FIXED_EVENT_POWER_BUTTON, button,
                                      (uacpi_handle)(uacpi_uintptr)EVENT_POWER_BUTTON);
    uacpi_install_fixed_event_handler(UACPI_FIXED_EVENT_SLEEP_BUTTON, button,
                                      (uacpi_handle)(uacpi_uintptr)EVENT_SLEEP_BUTTON);
    if (event_bus.hotkeys) thinkpad_start();
    intel_keys_start();
    wmi_start();
    vendor_start();
    anyos_connect_sci();
    uacpi_finalize_gpe_initialization();
    if (event_bus.ec_events) {
        uacpi_enable_gpe(UACPI_NULL, event_bus.ec_gpe);
        /* What waited since the start would keep the line from changing. */
        ec_work(UACPI_NULL);
    }
    event_bus.running = UACPI_TRUE;
    return 1;
}
uacpi_u32 anyos_events_summary(void)
{
    return (event_bus.lid != UACPI_NULL) | (event_bus.hotkeys != UACPI_NULL) << 1 |
           (event_bus.ideapad != UACPI_NULL) << 2 | (event_bus.panel != UACPI_NULL) << 3 |
           event_bus.ec_events << 4 | intel_keys.filter_on << 5 | intel_keys.buttons_on << 6 | (wmi_keys.events != 0) << 7 |
           event_bus.levels << 8 | (uacpi_u32)vendor_found() << 16;
}
