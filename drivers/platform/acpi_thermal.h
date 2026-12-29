/* SPDX-License-Identifier: MIT
 * Temperatures of the ACPI thermal zones. Read only: no cooling policy is set
 * and no fan is touched. Runs on the thread that owns the interpreter, see
 * acpi_power.h.
 */
#define THERMAL_ZONES 8
#define THERMAL_FAILURES 3
/* Tenths of a kelvin: above 0 up to 125 degrees Celsius. Firmware states
 * exactly 0 degrees, or less, for a zone without a sensor. */
#define THERMAL_LOWEST 2733
#define THERMAL_HIGHEST 3982

static struct {
    uacpi_namespace_node *node[THERMAL_ZONES];
    /* A zone that keeps failing is not asked again. */
    unsigned failures[THERMAL_ZONES], count;
} thermal_zones;

static uacpi_iteration_decision thermal_zone(void *unused, uacpi_namespace_node *node,
                                             uacpi_u32 depth)
{
    (void)unused;
    (void)depth;
    if (thermal_zones.count == THERMAL_ZONES) return UACPI_ITERATION_DECISION_BREAK;
    thermal_zones.node[thermal_zones.count++] = node;
    return UACPI_ITERATION_DECISION_CONTINUE;
}

/* After anyos_power_init, which connects the embedded controller. */
uacpi_u32 anyos_thermal_init(void)
{
    thermal_zones.count = 0;
    if (!power_bus.retained) return 0;
    uacpi_namespace_for_each_child(uacpi_namespace_root(), thermal_zone, UACPI_NULL,
                                   UACPI_OBJECT_THERMAL_ZONE_BIT, 64, UACPI_NULL);
    return thermal_zones.count;
}

/* Tenths of a kelvin per zone, 0 without a plausible answer. A controller that
 * missed its deadline ends the round, which says nothing about the zones. */
uacpi_u32 anyos_thermal_read(uacpi_u32 out[THERMAL_ZONES])
{
    for (unsigned i = 0; i < THERMAL_ZONES; ++i) out[i] = 0;
    if (!power_bus.retained) return 0;
    power_bus.ec_failed = UACPI_FALSE;
    for (unsigned i = 0; i < thermal_zones.count && !power_bus.ec_failed; ++i) {
        uacpi_u64 value;
        if (thermal_zones.failures[i] >= THERMAL_FAILURES) continue;
        uacpi_status st = uacpi_eval_simple_integer(thermal_zones.node[i], "_TMP", &value);
        if (power_bus.ec_failed) break;
        if (st != UACPI_STATUS_OK) {
            ++thermal_zones.failures[i];
            continue;
        }
        thermal_zones.failures[i] = 0;
        if (value >= THERMAL_LOWEST && value <= THERMAL_HIGHEST) out[i] = (uacpi_u32)value;
    }
    return thermal_zones.count;
}
