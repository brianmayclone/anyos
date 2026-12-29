/* SPDX-License-Identifier: MIT
 * Control-method batteries. The boot worker hands the already loaded
 * namespace to a single polling thread. No AML runs in sysinfo or IRQs.
 */
#include <uacpi/opregion.h>

#define POWER_UNKNOWN ((uacpi_u32)-1)
struct power_pack {
    uacpi_u32 status, state, remaining, full, unit;
};

static struct {
    uacpi_namespace_node *battery[8], *adapter[8], *ec;
    unsigned batteries, adapters;
    uacpi_bool requested, retained, ambiguous_ec, ec_failed, ec_ready, searched;
    uacpi_u32 (*read)(uacpi_u8);
    uacpi_u32 (*write)(uacpi_u8, uacpi_u8);
    /* Unit and full capacity change rarely, but reading them can take
     * dozens of controller transactions and firmware sleeps. */
    struct { uacpi_u32 unit, full, design; unsigned samples; } info[8];
    struct { uacpi_u32 rate, voltage; } use[8];
} power_bus;
#define POWER_INFO_SAMPLES 12

void anyos_request_power(void)
{
    power_bus.requested = UACPI_TRUE;
}

static uacpi_iteration_decision power_device(void *unused, uacpi_namespace_node *node,
                                              uacpi_u32 depth)
{
    static const char *batteries[] = {"PNP0C0A", UACPI_NULL};
    static const char *adapters[] = {"ACPI0003", UACPI_NULL};
    static const char *controllers[] = {"PNP0C09", UACPI_NULL};
    (void)unused;
    (void)depth;
    if (uacpi_device_matches_pnp_id(node, batteries)) {
        if (power_bus.batteries < 8)
            power_bus.battery[power_bus.batteries++] = node;
    } else if (uacpi_device_matches_pnp_id(node, adapters)) {
        if (power_bus.adapters < 8)
            power_bus.adapter[power_bus.adapters++] = node;
    } else if (uacpi_device_matches_pnp_id(node, controllers)) {
        if (power_bus.ec) power_bus.ambiguous_ec = UACPI_TRUE;
        power_bus.ec = node;
    }
    return UACPI_ITERATION_DECISION_CONTINUE;
}

/* Only an unshared, unambiguous EC using both standard ports. */
static uacpi_bool power_ec_ports(uacpi_namespace_node *ec)
{
    uacpi_resources *resources;
    if (!usable(ec) || !optional_zero(ec, "_GLK") ||
        uacpi_get_current_resources(ec, &resources) != UACPI_STATUS_OK)
        return UACPI_FALSE;
    unsigned ports = 0;
    for (uacpi_resource *r = resources->entries; r->type != UACPI_RESOURCE_TYPE_END_TAG;
         r = UACPI_NEXT_RESOURCE(r)) {
        unsigned port;
        if (r->type == UACPI_RESOURCE_TYPE_FIXED_IO && r->fixed_io.length == 1) {
            port = r->fixed_io.address;
        } else if (r->type == UACPI_RESOURCE_TYPE_IO && r->io.minimum == r->io.maximum &&
                   r->io.length == 1) {
            port = r->io.minimum;
        } else {
            ports = 0;
            break;
        }
        if (ports >= 2 || port != (ports ? 0x66 : 0x62)) {
            ports = 0;
            break;
        }
        ++ports;
    }
    uacpi_free_resources(resources);
    return ports == 2;
}

static uacpi_status power_ec_region(uacpi_region_op op, uacpi_handle data)
{
    if (op == UACPI_REGION_OP_ATTACH || op == UACPI_REGION_OP_DETACH)
        return UACPI_STATUS_OK;
    if ((op != UACPI_REGION_OP_READ && op != UACPI_REGION_OP_WRITE) || power_bus.ec_failed)
        return UACPI_STATUS_DENIED;
    uacpi_region_rw_data *rw = data;
    if (!rw->byte_width || rw->byte_width > 8 || rw->address > 256u - rw->byte_width)
        return UACPI_STATUS_DENIED;
    /* Firmware methods select pages with writes. Refusing them makes the
     * whole method fail or return the page left by an earlier caller. */
    if (op == UACPI_REGION_OP_WRITE) {
        for (unsigned i = 0; i < rw->byte_width; ++i) {
            if (!power_bus.write(rw->address + i, (uacpi_u8)(rw->value >> (8 * i)))) {
                power_bus.ec_failed = UACPI_TRUE;
                return UACPI_STATUS_TIMEOUT;
            }
        }
        return UACPI_STATUS_OK;
    }
    rw->value = 0;
    for (unsigned i = 0; i < rw->byte_width; ++i) {
        uacpi_u32 value = power_bus.read(rw->address + i);
        if (value > 255) {
            power_bus.ec_failed = UACPI_TRUE;
            return UACPI_STATUS_TIMEOUT;
        }
        rw->value |= (uacpi_u64)value << (8 * i);
    }
    return UACPI_STATUS_OK;
}

uacpi_u32 anyos_power_stalled(void)
{
    return power_bus.ec_failed;
}

uacpi_u32 anyos_power_init(uacpi_u32 (*read)(uacpi_u8), uacpi_u32 (*write)(uacpi_u8, uacpi_u8))
{
    if (!power_bus.retained) return 0;
    if (uacpi_namespace_for_each_child(uacpi_namespace_root(), power_device, UACPI_NULL,
            UACPI_OBJECT_DEVICE_BIT, 64, UACPI_NULL) != UACPI_STATUS_OK
#ifdef UACPI_REDUCED_HARDWARE
        || (!power_bus.batteries && !power_bus.adapters)
#endif
    ) {
        uacpi_state_reset();
        power_bus.retained = UACPI_FALSE;
        return 0;
    }
    power_bus.searched = UACPI_TRUE;
    power_bus.read = read;
    power_bus.write = write;
    if (power_bus.ec && !power_bus.ambiguous_ec && power_ec_ports(power_bus.ec) &&
        uacpi_install_address_space_handler(power_bus.ec, UACPI_ADDRESS_SPACE_EMBEDDED_CONTROLLER,
            power_ec_region, UACPI_NULL) == UACPI_STATUS_OK) {
        uacpi_reg_all_opregions(power_bus.ec, UACPI_ADDRESS_SPACE_EMBEDDED_CONTROLLER);
        power_bus.ec_ready = UACPI_TRUE;
    }
    return power_bus.batteries || power_bus.adapters;
}

static uacpi_u32 power_integer(uacpi_namespace_node *scope, uacpi_object *obj)
{
    uacpi_u64 value;
    if (uacpi_object_is_aml_namepath(obj)) {
        // Package references are relative to the battery. Read only named
        // integers, never invoke a method or follow ordinary text.
        uacpi_namespace_node *target;
        uacpi_object_type type;
        if (uacpi_object_resolve_as_aml_namepath(obj, scope, &target) != UACPI_STATUS_OK ||
            uacpi_namespace_node_type(target, &type) != UACPI_STATUS_OK ||
            type != UACPI_OBJECT_INTEGER ||
            uacpi_eval_simple_integer(target, UACPI_NULL, &value) != UACPI_STATUS_OK)
            return POWER_UNKNOWN;
    } else if (uacpi_object_get_integer(obj, &value) != UACPI_STATUS_OK) {
        return POWER_UNKNOWN;
    }
    return value < POWER_UNKNOWN ? (uacpi_u32)value : POWER_UNKNOWN;
}

/* Fields start and start + 2. The field after them may be left out. */
static uacpi_bool power_pair(uacpi_namespace_node *node, const char *method,
                            unsigned minimum, unsigned start, uacpi_u32 *a, uacpi_u32 *b,
                            uacpi_u32 *between, uacpi_u32 *after)
{
    uacpi_object *obj;
    uacpi_object_array values;
    if (uacpi_eval_simple_package(node, method, &obj) != UACPI_STATUS_OK)
        return UACPI_FALSE;
    uacpi_bool valid = uacpi_object_get_package(obj, &values) == UACPI_STATUS_OK &&
                       values.count >= minimum;
    if (valid) {
        *a = power_integer(node, values.objects[start]);
        *b = power_integer(node, values.objects[start + 2]);
        *between = power_integer(node, values.objects[start + 1]);
        if (after) *after = power_integer(node, values.objects[start + 3]);
    }
    uacpi_object_unref(obj);
    return valid;
}

/* The firmware was searched to the end and names neither a battery nor an
 * adapter. */
uacpi_u32 anyos_power_none(void)
{
    return power_bus.searched && !power_bus.batteries && !power_bus.adapters;
}

/* _BIX fields 1/3 and _BIF fields 0/2 are power unit and last full
 * capacity. _BST uses the same units for its remaining capacity. */
uacpi_u32 anyos_power_read(struct power_pack packs[8], uacpi_u32 *online)
{
    power_bus.ec_failed = UACPI_FALSE;
    *online = POWER_UNKNOWN;
    unsigned offline = 0;
    for (unsigned i = 0; i < power_bus.adapters; ++i) {
        uacpi_u64 ac;
        uacpi_namespace_node *node = power_bus.adapter[i];
        if (!usable(node) || uacpi_eval_simple_integer(node, "_PSR", &ac) != UACPI_STATUS_OK)
            continue;
        if (ac == 1) *online = 1;
        if (ac == 0) ++offline;
    }
    if (offline && offline == power_bus.adapters) *online = 0;
    for (unsigned i = 0; i < power_bus.batteries; ++i) {
        uacpi_namespace_node *node = power_bus.battery[i];
        struct power_pack *p = &packs[i];
        uacpi_u64 sta;
        uacpi_status st = uacpi_eval_simple_integer(node, "_STA", &sta);
        if (st == UACPI_STATUS_NOT_FOUND) p->status = 0x1f;
        else if (st == UACPI_STATUS_OK && sta < POWER_UNKNOWN) p->status = sta;
        else {
            power_bus.info[i].samples = 0;
            continue;
        }
        if ((p->status & 17) != 17) {
            power_bus.info[i].samples = 0;
            continue;
        }
        if (!power_bus.info[i].samples) {
            uacpi_u32 unit = POWER_UNKNOWN, full = POWER_UNKNOWN, design = POWER_UNKNOWN;
            if (!power_pair(node, "_BIX", 20, 1, &unit, &full, &design, UACPI_NULL))
                power_pair(node, "_BIF", 13, 0, &unit, &full, &design, UACPI_NULL);
            power_bus.info[i].design = design;
            power_bus.info[i].unit = unit;
            power_bus.info[i].full = full;
            if (unit != POWER_UNKNOWN && full != POWER_UNKNOWN && !power_bus.ec_failed)
                power_bus.info[i].samples = POWER_INFO_SAMPLES;
        } else {
            --power_bus.info[i].samples;
        }
        p->unit = power_bus.info[i].unit;
        p->full = power_bus.info[i].full;
        power_bus.use[i].rate = power_bus.use[i].voltage = POWER_UNKNOWN;
        power_pair(node, "_BST", 4, 0, &p->state, &p->remaining,
                   &power_bus.use[i].rate, &power_bus.use[i].voltage);
    }
    return power_bus.batteries;
}

/* Rate, voltage and capacity when new, as of the last reading. */
void anyos_power_details(uacpi_u32 battery, uacpi_u32 out[3])
{
    if (battery >= power_bus.batteries) return;
    out[0] = power_bus.use[battery].rate;
    out[1] = power_bus.use[battery].voltage;
    out[2] = power_bus.info[battery].design;
}
