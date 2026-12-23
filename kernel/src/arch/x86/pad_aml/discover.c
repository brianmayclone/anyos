/* Evaluate the firmware namespace using uACPI's public API. */
#include <uacpi/uacpi.h>
#include <uacpi/kernel_api.h>
#include <uacpi/context.h>
#include <uacpi/namespace.h>
#include <uacpi/utilities.h>
#include <uacpi/resources.h>

extern uacpi_u8 anyos_pad_bus_supported(uacpi_u8 slot, uacpi_u8 function);
#define GPIO_WINDOWS 5
extern uacpi_bool anyos_pad_gpio_regions(const uacpi_u64 regions[GPIO_WINDOWS][2]);

struct pad_info {
    uacpi_u64 regions[GPIO_WINDOWS][2];
    uacpi_u32 hz, gsi;
    uacpi_u16 descriptor, pin;
    uacpi_u8 slot, function, address, gpio;
    uacpi_u8 controller[8];
    uacpi_u8 shared_parent;
    uacpi_u32 amd_base;
    uacpi_u8 arbitrated, active_high;
    uacpi_u8 poll; /* no usable interrupt, ask the touchpad at intervals */
};

static uacpi_bool usable(uacpi_namespace_node *node)
{
    uacpi_u32 sta;
    return anyos_node_usable(node) && uacpi_eval_sta(node, &sta) == UACPI_STATUS_OK && (sta & 11) == 11;
}

#include "../../../../../drivers/input/amd_i2c.h"

static uacpi_bool optional_zero(uacpi_namespace_node *node, const char *name)
{
    uacpi_u64 value;
    uacpi_status st = uacpi_eval_simple_integer(node, name, &value);
    return st == UACPI_STATUS_NOT_FOUND || (st == UACPI_STATUS_OK && value == 0);
}

#include "../../../../../drivers/platform/acpi_power.h"
#ifndef UACPI_REDUCED_HARDWARE
#include "../../../../../drivers/platform/acpi_events.h"
#include "../../../../../drivers/platform/acpi_sleep.h"
#endif

/* Record only devices whose _INI ran successfully. The namespace itself is
   loaded, but unrelated firmware devices may already have live OS drivers. */
struct initialization {
    uacpi_namespace_node *done[32];
    unsigned count;
    uacpi_namespace_node *gpio;
    struct pad_info gpio_resources;
};

static uacpi_bool initialize_device(struct initialization *state, uacpi_namespace_node *node)
{
    if (!node || !usable(node)) return UACPI_FALSE;
    for (unsigned i = 0; i < state->count; ++i)
        if (state->done[i] == node) return UACPI_TRUE;
    if (state->count == 32) return UACPI_FALSE;
    uacpi_status st = uacpi_execute_simple(node, "_INI");
    if (st != UACPI_STATUS_OK && st != UACPI_STATUS_NOT_FOUND) return UACPI_FALSE;
    state->done[state->count++] = node;
    return usable(node);
}

static uacpi_bool supported_bus(uacpi_namespace_node *bus, uacpi_u8 *slot, uacpi_u8 *function)
{
    static const char *ids[] = {"PNP0A08", "PNP0A03", UACPI_NULL};
    uacpi_u64 adr;
    if (!bus) return UACPI_FALSE;
    uacpi_namespace_node *bridge = uacpi_namespace_node_parent(bus);
    if (!bridge || !uacpi_device_matches_pnp_id(bridge, ids) ||
        !optional_zero(bridge, "_BBN") || !optional_zero(bridge, "_SEG") ||
        uacpi_eval_adr(bus, &adr) != UACPI_STATUS_OK || (adr & ~0x001f0007ull))
        return UACPI_FALSE;
    *slot = (uacpi_u8)(adr >> 16);
    *function = (uacpi_u8)adr;
    return anyos_pad_bus_supported(*slot, *function) != 0;
}

static uacpi_bool descriptor(uacpi_namespace_node *node, uacpi_u16 *out)
{
    static const uacpi_u8 guid[] = {
        0xf7, 0xf6, 0xdf, 0x3c, 0x67, 0x42, 0x55, 0x45,
        0xad, 0x05, 0xb3, 0x0a, 0x3d, 0x89, 0x38, 0xde
    };
    uacpi_object *args[4] = {
        uacpi_object_create_buffer((uacpi_data_view){.const_bytes=guid,.length=16}),
        uacpi_object_create_integer(1),
        uacpi_object_create_integer(1),
        uacpi_object_create_package((uacpi_object_array){0}),
    };
    uacpi_u64 reg;
    uacpi_bool ok = args[0] && args[1] && args[2] && args[3] &&
        uacpi_eval_integer(node, "_DSM", &(uacpi_object_array){args,4}, &reg) == UACPI_STATUS_OK &&
        reg <= 0xffff;
    for (unsigned i = 0; i < 4; ++i)
        if (args[i]) uacpi_object_unref(args[i]);
    if (ok) *out = (uacpi_u16)reg;
    return ok;
}

static uacpi_bool irq_valid(uacpi_resource_extended_irq *irq, uacpi_bool shared)
{
    return irq->direction == UACPI_CONSUMER && irq->triggering == UACPI_TRIGGERING_LEVEL &&
        irq->polarity == UACPI_POLARITY_ACTIVE_LOW &&
        (shared || irq->sharing == UACPI_EXCLUSIVE) &&
        irq->num_irqs == 1 && !irq->source.length;
}

// Require the controller's actual _HID. A compatible _CID alone cannot
// establish either the pad layout or the number of community windows.
static const char cnl_lp_id[] = "INT34BB";
static const char *gpio_ids[] = {"INTC1055", "INT34C5", "INTC1057", cnl_lp_id, UACPI_NULL};
/* Pin layouts nobody here has checked: Sunrise Point, Cannon Lake-H, Ice Lake,
   Jasper Lake, Tiger Lake-H, Alder Lake-S and Raptor Lake-S. Firmware methods
   may use their registers, but the driver leaves the pins alone and polls. */
static const char *other_gpio_ids[] = {"INT344B", "INT345D", "INT3450", "INT3455", "INT34C8",
                                       "INT34C6", "INTC1056", "INTC1085", UACPI_NULL};

static uacpi_bool other_gpio_windows(uacpi_namespace_node *node, struct pad_info *out)
{
    uacpi_resources *rs;
    unsigned count = 0;
    if (uacpi_get_current_resources(node, &rs) != UACPI_STATUS_OK) return UACPI_FALSE;
    for (uacpi_resource *r = rs->entries; r->type != UACPI_RESOURCE_TYPE_END_TAG; r = UACPI_NEXT_RESOURCE(r)) {
        if (r->type != UACPI_RESOURCE_TYPE_FIXED_MEMORY32) continue;
        if (count == GPIO_WINDOWS) {
            count = 0;
            break;
        }
        out->regions[count][0] = r->fixed_memory32.address;
        out->regions[count++][1] = r->fixed_memory32.length;
    }
    uacpi_free_resources(rs);
    return count != 0;
}

static uacpi_bool read_gpio_info(uacpi_namespace_node *node, struct pad_info *out)
{
    uacpi_id_string *id;
    uacpi_resources *rs;
    unsigned count = 0;
    uacpi_bool irq = UACPI_FALSE, ok = UACPI_FALSE;
    if (!uacpi_device_matches_pnp_id(node, gpio_ids) || !usable(node) ||
        uacpi_eval_hid(node, &id) != UACPI_STATUS_OK)
        return UACPI_FALSE;
    unsigned windows = 0;
    for (unsigned i = 0; gpio_ids[i]; ++i) {
        const char *expected = gpio_ids[i];
        unsigned n = 0;
        while (n < id->size && expected[n] && id->value[n] == expected[n]) ++n;
        if (n + 1 == id->size && !expected[n] && !id->value[n]) {
            windows = expected == cnl_lp_id ? 3 : 4;
            for (unsigned j = 0; j < n; ++j) out->controller[j] = expected[j];
            break;
        }
    }
    uacpi_free_id_string(id);
    if (!windows || uacpi_get_current_resources(node, &rs) != UACPI_STATUS_OK)
        return UACPI_FALSE;
    for (uacpi_resource *r = rs->entries; r->type != UACPI_RESOURCE_TYPE_END_TAG; r = UACPI_NEXT_RESOURCE(r)) {
        if (r->type == UACPI_RESOURCE_TYPE_FIXED_MEMORY32) {
            uacpi_resource_fixed_memory32 *m = &r->fixed_memory32;
            uacpi_u64 end = (uacpi_u64)m->address + m->length;
            if (m->address < 0xf0000000u || end > 0x100000000ull ||
                m->length < 4096 || m->length > 65536 ||
                (m->address & 4095) || (m->length & 4095) || count >= windows)
                goto done;
            for (unsigned i = 0; i < count; ++i) {
                uacpi_u64 start = out->regions[i][0];
                if (m->address < start + out->regions[i][1] && end > start)
                    goto done;
            }
            out->regions[count][0] = m->address;
            out->regions[count][1] = m->length;
            ++count;
        } else if (r->type == UACPI_RESOURCE_TYPE_EXTENDED_IRQ) {
            if (irq || !irq_valid(&r->extended_irq, UACPI_TRUE)) goto done;
            out->gsi = r->extended_irq.irqs[0];
            out->shared_parent = r->extended_irq.sharing == UACPI_SHARED;
            irq = UACPI_TRUE;
        } else goto done;
    }
    ok = count == windows && irq;
done:
    uacpi_free_resources(rs);
    return ok;
}

/* A target's _INI may need to read GPIO pad configuration through a firmware
   SystemMemory OpRegion. Resolve the unique supported controller adjacent
   to the PCI bridge and allow precisely its memory resources before the HID
   _INI. The preliminary scan does not execute any GPIO _INI. */
static void prepare_gpio(struct initialization *state, uacpi_namespace_node *bridge)
{
    if (state->gpio) return;
    uacpi_namespace_node *scopes[] = {bridge, uacpi_namespace_node_parent(bridge)};
    uacpi_namespace_node *found = UACPI_NULL;
    for (unsigned i = 0; i < 2; ++i) {
        uacpi_namespace_node *iter = UACPI_NULL;
        uacpi_status st;
        if (!scopes[i]) continue;
        while ((st = uacpi_namespace_node_next_typed(scopes[i], &iter, UACPI_OBJECT_DEVICE_BIT)) == UACPI_STATUS_OK) {
            if (!uacpi_device_matches_pnp_id(iter, gpio_ids) &&
                !uacpi_device_matches_pnp_id(iter, other_gpio_ids)) continue;
            if (!usable(iter)) continue;
            if (found) return;
            found = iter;
        }
        if (st != UACPI_STATUS_NOT_FOUND) return;
    }
    if (!found) return;
    struct pad_info info = {0};
    if (!(uacpi_device_matches_pnp_id(found, gpio_ids) ? read_gpio_info(found, &info)
                                                       : other_gpio_windows(found, &info)) ||
        !anyos_pad_gpio_regions(info.regions)) return;
    state->gpio = found;
    state->gpio_resources = info;
}

static uacpi_bool gpio_info(struct initialization *state, uacpi_namespace_node *node,
                            struct pad_info *out)
{
    /* Resources must still match the same controller and window set after
       _INI. No additional ranges are registered during discovery. */
    if (node != state->gpio || !initialize_device(state, node) ||
        !read_gpio_info(node, out))
        return UACPI_FALSE;
    for (unsigned i = 0; i < GPIO_WINDOWS; ++i)
        if (out->regions[i][0] != state->gpio_resources.regions[i][0] ||
            out->regions[i][1] != state->gpio_resources.regions[i][1])
            return UACPI_FALSE;
    for (unsigned i = 0; i < 8; ++i)
        if (out->controller[i] != state->gpio_resources.controller[i])
            return UACPI_FALSE;
    return out->gsi == state->gpio_resources.gsi &&
        out->shared_parent == state->gpio_resources.shared_parent;
}

static uacpi_bool resources(struct initialization *state, uacpi_namespace_node *node,
                            struct pad_info *out, uacpi_namespace_node **bus_out,
                            uacpi_namespace_node **gpio_out)
{
    uacpi_resources *rs;
    uacpi_namespace_node *bus = UACPI_NULL;
    uacpi_bool irq = UACPI_FALSE, ok = UACPI_FALSE;
    if (uacpi_get_current_resources(node, &rs) != UACPI_STATUS_OK)
        return UACPI_FALSE;
    for (uacpi_resource *r = rs->entries; r->type != UACPI_RESOURCE_TYPE_END_TAG; r = UACPI_NEXT_RESOURCE(r)) {
        if (r->type == UACPI_RESOURCE_TYPE_SERIAL_I2C_CONNECTION) {
            uacpi_resource_i2c_connection *c = &r->i2c_connection;
            if (bus || c->common.direction != UACPI_CONSUMER ||
                c->common.mode != UACPI_MODE_CONTROLLER_INITIATED ||
                c->common.sharing != UACPI_EXCLUSIVE || c->common.vendor_data_length ||
                c->addressing_mode != UACPI_I2C_7BIT ||
                c->slave_address < 8 || c->slave_address > 0x77 ||
                (c->connection_speed != 100000 && c->connection_speed != 400000) ||
                !c->common.source.string ||
                uacpi_namespace_node_resolve_from_aml_namepath(node, c->common.source.string, &bus) != UACPI_STATUS_OK)
                goto done;
            out->address = (uacpi_u8)c->slave_address;
            out->hz = c->connection_speed;
        } else if (r->type == UACPI_RESOURCE_TYPE_EXTENDED_IRQ) {
            if (irq) goto done;
            if (irq_valid(&r->extended_irq, UACPI_FALSE)) out->gsi = r->extended_irq.irqs[0];
            else out->poll = 1;
            irq = UACPI_TRUE;
        } else if (r->type == UACPI_RESOURCE_TYPE_GPIO_CONNECTION) {
            uacpi_resource_gpio_connection *g = &r->gpio_connection;
            uacpi_namespace_node *controller = UACPI_NULL;
            if (!out->amd_base) {
                struct pad_info target = *out;
                if (irq || g->type != UACPI_GPIO_CONNECTION_INTERRUPT) goto done;
                irq = UACPI_TRUE;
                if (g->source.string &&
                    uacpi_namespace_node_resolve_from_aml_namepath(node, g->source.string, &controller) != UACPI_STATUS_OK)
                    controller = UACPI_NULL;
                *gpio_out = controller;
                if (controller && g->direction == UACPI_CONSUMER &&
                    g->intr.triggering == UACPI_TRIGGERING_LEVEL &&
                    g->intr.polarity == UACPI_POLARITY_ACTIVE_LOW && g->intr.sharing == UACPI_EXCLUSIVE &&
                    g->pin_table_length == 1 && !g->vendor_data_length && gpio_info(state, controller, &target)) {
                    *out = target;
                    out->pin = g->pin_table[0];
                    out->gpio = 1;
                } else {
                    out->poll = 1;
                }
                continue;
            }
            if (irq || g->type != UACPI_GPIO_CONNECTION_INTERRUPT ||
                g->direction != UACPI_CONSUMER || g->intr.triggering != UACPI_TRIGGERING_LEVEL ||
                (g->intr.polarity != UACPI_POLARITY_ACTIVE_LOW &&
                 g->intr.polarity != UACPI_POLARITY_ACTIVE_HIGH) ||
                g->intr.sharing != UACPI_EXCLUSIVE ||
                g->pin_table_length != 1 || !g->source.string || g->vendor_data_length ||
                uacpi_namespace_node_resolve_from_aml_namepath(node, g->source.string, &controller) != UACPI_STATUS_OK ||
                !amd_gpio_info(controller, out))
                goto done;
            out->active_high = g->intr.polarity == UACPI_POLARITY_ACTIVE_HIGH;
            out->pin = g->pin_table[0];
            {
                uacpi_u64 length = out->regions[0][1];
                if (out->pin == 63 || out->pin >= 190 || (out->pin + 1u) * 4 > length ||
                    !initialize_device(state, controller) || !amd_gpio_info(controller, out) ||
                    out->regions[0][1] != length)
                    goto done;
            }
            out->gpio = 1;
            *gpio_out = controller;
            irq = UACPI_TRUE;
        } else goto done;
    }
    uacpi_u8 arbitrated = 0;
    if (!bus || !irq || !usable(bus) ||
        (out->amd_base ? (!amd_pad_bus(bus, &arbitrated) || arbitrated != out->arbitrated ||
                          amd_pad_window(bus) != out->amd_base) :
         !supported_bus(bus, &out->slot, &out->function)) ||
        bus != uacpi_namespace_node_parent(node))
        goto done;
    *bus_out = bus;
    ok = UACPI_TRUE;
done:
    uacpi_free_resources(rs);
    return ok;
}

struct scan {
    struct pad_info *out;
    uacpi_namespace_node *pad, *bus, *gpio;
    uacpi_bool ambiguous;
    struct initialization initialized;
};

static uacpi_iteration_decision candidate(void *user, uacpi_namespace_node *node, uacpi_u32 depth)
{
    (void)depth;
    struct scan *scan = user;
    struct pad_info info = {0};
    uacpi_namespace_node *parent = uacpi_namespace_node_parent(node);
    uacpi_namespace_node *bus, *gpio = UACPI_NULL;
    static const char *ids[] = {"PNP0C50", "ACPI0C50", UACPI_NULL};
    if (!anyos_node_usable(node) || !uacpi_device_matches_pnp_id(node, ids))
        return UACPI_ITERATION_DECISION_CONTINUE;
    uacpi_bool amd = amd_pad_bus(parent, &info.arbitrated);
    if (!amd && !supported_bus(parent, &info.slot, &info.function))
        return UACPI_ITERATION_DECISION_CONTINUE;
    /* Run _INI only on the identified PCI bridge / I2C controller / HID
       device. Do not initialize unrelated ACPI namespace objects. */
    uacpi_namespace_node *bridge = uacpi_namespace_node_parent(parent);
    if (amd) {
        if (!usable(parent) || !(info.amd_base = amd_pad_window(parent)) ||
            !initialize_device(&scan->initialized, parent) || !usable(node))
            return UACPI_ITERATION_DECISION_CONTINUE;
    } else {
        if (!initialize_device(&scan->initialized, bridge) ||
            !initialize_device(&scan->initialized, parent) || !usable(node))
            return UACPI_ITERATION_DECISION_CONTINUE;
        prepare_gpio(&scan->initialized, bridge);
    }
    if (!initialize_device(&scan->initialized, node) ||
        !uacpi_device_matches_pnp_id(node, ids) ||
        !resources(&scan->initialized, node, &info, &bus, &gpio))
        return UACPI_ITERATION_DECISION_CONTINUE;
    if (scan->pad) {
        scan->ambiguous = UACPI_TRUE;
        return UACPI_ITERATION_DECISION_BREAK;
    }
    *scan->out = info;
    scan->pad = node;
    scan->bus = bus;
    scan->gpio = gpio;
    return UACPI_ITERATION_DECISION_CONTINUE;
}

struct power_resource {
    uacpi_namespace_node *node;
    uacpi_u16 order;
};

/* Power resources stay acquired for the lifetime of this boot. Never switch
   off firmware or shared resources when the HID worker fails. */
static uacpi_status power(uacpi_namespace_node *node)
{
    uacpi_object *obj;
    uacpi_status st = uacpi_eval_simple_package(node, "_PR0", &obj);
    if (st == UACPI_STATUS_OK) {
        uacpi_object_array list;
        struct power_resource resources[16];
        st = uacpi_object_get_package(obj, &list);
        if (st != UACPI_STATUS_OK || list.count > 16) {
            uacpi_object_unref(obj);
            return UACPI_STATUS_INVALID_ARGUMENT;
        }
        for (unsigned i = 0; i < list.count; ++i) {
            uacpi_namespace_node *target;
            uacpi_object *value;
            uacpi_power_resource_info info;
            st = uacpi_object_resolve_as_aml_namepath(list.objects[i], node, &target);
            if (st != UACPI_STATUS_OK) break;
            st = uacpi_eval(target, UACPI_NULL, UACPI_NULL, &value);
            if (st != UACPI_STATUS_OK) break;
            st = uacpi_object_get_power_resource_info(value, &info);
            uacpi_object_unref(value);
            if (st != UACPI_STATUS_OK) break;
            unsigned pos = i;
            while (pos > 0 && resources[pos-1].order > info.resource_order) {
                resources[pos] = resources[pos-1];
                --pos;
            }
            resources[pos] = (struct power_resource){target, info.resource_order};
        }
        if (st == UACPI_STATUS_OK) {
            for (unsigned i = 0; i < list.count; ++i) {
                uacpi_u64 on;
                st = uacpi_eval_simple_integer(resources[i].node, "_STA", &on);
                if (st != UACPI_STATUS_OK) break;
                if (!on) {
                    st = uacpi_execute_simple(resources[i].node, "_ON");
                    if (st != UACPI_STATUS_OK) break;
                }
            }
        }
        uacpi_object_unref(obj);
        if (st != UACPI_STATUS_OK) return st;
    } else if (st != UACPI_STATUS_NOT_FOUND) return st;
    st = uacpi_execute_simple(node, "_PS0");
    return st == UACPI_STATUS_NOT_FOUND ? UACPI_STATUS_OK : st;
}

/* Only dependencies provided by this path are available. Check the entire
   dependency package before making any device power changes. */
static uacpi_status dependencies(uacpi_namespace_node *node,
                                 uacpi_namespace_node *first,
                                 uacpi_namespace_node *second)
{
    uacpi_object *obj;
    uacpi_object_array list;
    uacpi_status st = uacpi_eval_simple_package(node, "_DEP", &obj);
    if (st == UACPI_STATUS_NOT_FOUND) return UACPI_STATUS_OK;
    if (st != UACPI_STATUS_OK) return st;
    st = uacpi_object_get_package(obj, &list);
    if (st == UACPI_STATUS_OK) {
        for (unsigned i = 0; i < list.count; ++i) {
            uacpi_namespace_node *dependency;
            st = uacpi_object_resolve_as_aml_namepath(list.objects[i], node, &dependency);
            if (st != UACPI_STATUS_OK) break;
            if (dependency != first && dependency != second) {
                st = UACPI_STATUS_UNIMPLEMENTED;
                break;
            }
        }
    }
    uacpi_object_unref(obj);
    return st;
}

#include "keyboard.h"
#include "../../../../../drivers/usb4/osc.h"
#include "../../../../../drivers/network/iwl_wifi/board.h"

/* Keep the failing phase alongside the interpreter's table/method trace. */
static uacpi_status discovery_failure(const char *phase, uacpi_status status)
{
    uacpi_kernel_log(UACPI_LOG_ERROR, phase);
    return status;
}

uacpi_status anyos_firmware_discover(struct pad_info *out, uacpi_bool *found,
                                     uacpi_u8 *usb4)
{
    uacpi_status st;
    const char *phase = "I2C-HID: AML device enumeration failed";
    struct scan scan = {.out = out};
    *found = UACPI_FALSE;
    keyboard_result = KBD_NONE;
    uacpi_context_set_loop_timeout(2);
    uacpi_context_set_max_call_stack_depth(32);
    st = uacpi_initialize(UACPI_FLAG_BAD_CSUM_FATAL | UACPI_FLAG_NO_ACPI_MODE |
                          UACPI_FLAG_AML_LOAD_FATAL | UACPI_FLAG_SSDT_LOAD_TOLERANT);
    if (st != UACPI_STATUS_OK) return discovery_failure("I2C-HID: AML initialization failed", st);
    st = uacpi_namespace_load();
    if (st != UACPI_STATUS_OK) return discovery_failure("I2C-HID: AML namespace load failed", st);
    uacpi_bool degraded = anyos_namespace_degraded();
    anyos_keyboard_scan();
    if (degraded) {
        uacpi_kernel_log(UACPI_LOG_WARN,
            "I2C-HID: AML degraded; rechecking input resources, other discovery skipped");
        if (usb4) *usb4 = 0;
    } else {
        if (usb4) *usb4 = usb4_osc_probe();
        quz_collect();
    }
    if (!out) goto done;
    // The interpreter is ready at NAMESPACE_LOADED. Calling the full
    // namespace initializer here would touch devices already in use.
    st = uacpi_namespace_for_each_child(uacpi_namespace_root(), candidate, UACPI_NULL,
                                        UACPI_OBJECT_DEVICE_BIT, 32, &scan);
    if (st != UACPI_STATUS_OK) goto done;
    if (scan.ambiguous) {
        st = UACPI_STATUS_ALREADY_EXISTS;
        goto done;
    }
    if (!scan.pad) goto done;
    if (scan.gpio && !out->poll) {
        phase = "I2C-HID: AML GPIO _DEP failed";
        st = dependencies(scan.gpio, UACPI_NULL, UACPI_NULL);
        if (st != UACPI_STATUS_OK) goto done;
    }
    phase = "I2C-HID: AML I2C _DEP failed";
    st = dependencies(scan.bus, scan.gpio, UACPI_NULL);
    if (st != UACPI_STATUS_OK) goto done;
    phase = "I2C-HID: AML touchpad _DEP failed";
    st = dependencies(scan.pad, scan.gpio, scan.bus);
    if (st != UACPI_STATUS_OK) goto done;
    if (scan.gpio && !out->poll) {
        phase = "I2C-HID: AML GPIO power failed";
        st = power(scan.gpio);
        if (st != UACPI_STATUS_OK) goto done;
    }
    phase = "I2C-HID: AML I2C power failed";
    st = power(scan.bus);
    if (st != UACPI_STATUS_OK) goto done;
    phase = "I2C-HID: AML touchpad power failed";
    st = power(scan.pad);
    if (st != UACPI_STATUS_OK) goto done;
    /* Some devices can only report their HID descriptor register in D0. */
    phase = "I2C-HID: AML descriptor _DSM failed";
    if (!descriptor(scan.pad, &out->descriptor)) {
        st = UACPI_STATUS_AML_INVALID_RESOURCE;
        goto done;
    }
    if (out->amd_base || degraded) {
        phase = "I2C-HID: AML resource recheck failed";
        // Dynamic _CRS methods can select a different bus or IRQ after D0.
        struct pad_info current = {.amd_base = out->amd_base, .arbitrated = out->arbitrated};
        uacpi_namespace_node *bus = UACPI_NULL, *gpio = UACPI_NULL;
        if (!usable(scan.pad) ||
            !resources(&scan.initialized, scan.pad, &current, &bus, &gpio) ||
            bus != scan.bus || gpio != scan.gpio || current.pin != out->pin ||
            current.active_high != out->active_high ||
            current.gpio != out->gpio || current.poll != out->poll || current.slot != out->slot ||
            current.function != out->function || current.shared_parent != out->shared_parent ||
            current.address != out->address ||
            current.hz != out->hz || current.gsi != out->gsi) {
            st = UACPI_STATUS_AML_INVALID_RESOURCE;
            goto done;
        }
        for (unsigned i = 0; i < GPIO_WINDOWS; ++i) {
            if (current.regions[i][0] != out->regions[i][0] ||
                current.regions[i][1] != out->regions[i][1]) {
                st = UACPI_STATUS_AML_INVALID_RESOURCE;
                goto done;
            }
        }
        for (unsigned i = 0; i < sizeof current.controller; ++i) {
            if (current.controller[i] != out->controller[i]) {
                st = UACPI_STATUS_AML_INVALID_RESOURCE;
                goto done;
            }
        }
    }
    *found = UACPI_TRUE;
done:
    /* The power worker is the sole namespace user after this handoff. */
    /* A secondary table that failed does not take the main table with it.
     * Without its methods the controller of a notebook stays unserved, and
     * with it battery, lid and possibly the keyboard. */
    if (power_bus.requested) power_bus.retained = UACPI_TRUE;
    else uacpi_state_reset();
    return st == UACPI_STATUS_OK ? st : discovery_failure(phase, st);
}
